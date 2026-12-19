package uk.redfern.tauri.plugin.hid

import android.annotation.SuppressLint
import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.util.Log
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.UUID

private const val TAG = "HidPlugin"

@InvokeArg
class OpenArgs {
    var path: String? = null
    var sessionId: Long = 0
}

@InvokeArg
class CloseArgs {
    var path: String? = null
    var sessionId: Long? = null
}

@InvokeArg
class ReadArgs {
    var path: String? = null
    var timeout: Int = 0
}

@InvokeArg
class OpenOnAttachArgs {
    var enabled: Boolean = false
}

@InvokeArg
class WriteArgs {
    var path: String? = null
    var reportId: Int = 0
    var data: ByteArray? = null
}

@TauriPlugin
class HidPlugin(private val activity: Activity): Plugin(activity) {
    companion object {
        private const val ACTION_USB_PERMISSION = "uk.redfern.tauri.plugin.hid.USB_PERMISSION"
        private const val EXTRA_PERMISSION_TOKEN = "uk.redfern.tauri.plugin.hid.PERMISSION_TOKEN"
    }
    
    private val usbManager = activity.getSystemService(Context.USB_SERVICE) as UsbManager
    private val connectedDevices = ConcurrentHashMap<String, HidDevice>()
    private val ioExecutor: ExecutorService = Executors.newCachedThreadPool { runnable ->
        Thread(runnable, "HidPlugin-IO").apply { isDaemon = true }
    }
    private val pendingIoInvokes = mutableSetOf<Invoke>()
    @Volatile
    private var destroyed = false
    private var permissionReceiver: BroadcastReceiver? = null
    private var usbDetachReceiver: BroadcastReceiver? = null
    
    // Permission handling state
    private var pendingDevicePath: String? = null
    private var pendingSessionId: Long = 0
    private var pendingUsbDevice: UsbDevice? = null
    private var pendingInvoke: Invoke? = null
    private var pendingPermissionToken: String? = null

    init {
        registerUsbPermissionReceiver()
        registerUsbDetachReceiver()
    }

    override fun onNewIntent(intent: Intent) {
        if (destroyed || intent.action != UsbManager.ACTION_USB_DEVICE_ATTACHED) return
        val attached = (if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra(UsbManager.EXTRA_DEVICE) as? UsbDevice
        }) ?: return
        // Treat the intent only as a hint. The device must still be present and
        // Android must already have granted access through its launch dialog.
        val current = usbManager.deviceList[attached.deviceName] ?: return
        if (!sameUsbDevice(current, attached) || !usbManager.hasPermission(current)) return
        triggerObject("device-attached", JSObject().apply { put("path", current.deviceName) })
    }

    private fun enqueueIo(invoke: Invoke, operation: () -> Unit): Boolean {
        synchronized(this) {
            if (destroyed) {
                invoke.reject("HID plugin is no longer active")
                return false
            }
            pendingIoInvokes.add(invoke)
        }
        return try {
            ioExecutor.execute {
                try {
                    operation()
                } catch (e: Exception) {
                    finishIo(invoke) { invoke.reject("HID I/O failed: ${e.message}") }
                }
            }
            true
        } catch (e: Exception) {
            finishIo(invoke) { invoke.reject("Failed to schedule HID I/O: ${e.message}") }
            false
        }
    }

    private fun finishIo(invoke: Invoke, response: () -> Unit) {
        synchronized(this) {
            if (destroyed || !pendingIoInvokes.remove(invoke)) return
            response()
        }
    }

    private fun disconnectedPayload(path: String, name: String, sessionId: Long): JSObject = JSObject().apply {
        put("path", path)
        put("name", name)
        put("session_id", sessionId)
    }

    private fun emitDisconnected(payload: JSObject) {
        // Plugin listener registration/removal runs on the UI command thread;
        // serialize reader/detach notifications onto that same thread.
        activity.runOnUiThread {
            if (!destroyed) {
                triggerObject("device-disconnected", payload)
                triggerObject("deviceDisconnected", payload)
            }
        }
    }

    private fun registerUsbDetachReceiver() {
        usbDetachReceiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (UsbManager.ACTION_USB_DEVICE_DETACHED == intent.action) {
                    val device: UsbDevice? = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
                        intent.getParcelableExtra(UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
                    } else {
                        @Suppress("DEPRECATION")
                        intent.getParcelableExtra(UsbManager.EXTRA_DEVICE) as? UsbDevice
                    }
                    device?.let {
                        val detached = connectedDevices[it.deviceName]
                            ?.takeIf { current -> current.matchesDevice(it) }
                            ?.also { current -> connectedDevices.remove(it.deviceName, current) }
                        val pending = synchronized(this@HidPlugin) {
                            if (pendingUsbDevice?.let { pending -> sameUsbDevice(pending, it) } == true) {
                                val waitingInvoke = pendingInvoke
                                pendingInvoke = null
                                pendingUsbDevice = null
                                pendingDevicePath = null
                                pendingSessionId = 0
                                pendingPermissionToken = null
                                waitingInvoke
                            } else {
                                null
                            }
                        }
                        pending?.reject("USB device detached before permission was granted")

                        Log.i(TAG, "Device detached: ${it.deviceName}")
                        if (detached != null) {
                            detached.closeConnection()
                            val payload = disconnectedPayload(
                                it.deviceName,
                                it.productName ?: it.deviceName,
                                detached.connectionSessionId
                            )
                            emitDisconnected(payload)
                        }
                    }
                }
            }
        }

        val filter = IntentFilter(UsbManager.ACTION_USB_DEVICE_DETACHED)
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            activity.registerReceiver(usbDetachReceiver, filter, Context.RECEIVER_EXPORTED)
        } else {
            activity.registerReceiver(usbDetachReceiver, filter)
        }
    }

    @SuppressLint("UnspecifiedRegisterReceiverFlag")
    private fun registerUsbPermissionReceiver() {
        permissionReceiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (ACTION_USB_PERMISSION == intent.action) {
                    val device = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
                        intent.getParcelableExtra(UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
                    } else {
                        @Suppress("DEPRECATION")
                        intent.getParcelableExtra(UsbManager.EXTRA_DEVICE) as? UsbDevice
                    }
                    val granted = intent.getBooleanExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false)
                    val pending = synchronized(this@HidPlugin) {
                        if (intent.getStringExtra(EXTRA_PERMISSION_TOKEN) != pendingPermissionToken) {
                            null
                        } else {
                            val value = Pair(
                                Triple(pendingInvoke, pendingDevicePath, pendingUsbDevice),
                                pendingSessionId
                            )
                            pendingInvoke = null
                            pendingUsbDevice = null
                            pendingDevicePath = null
                            pendingSessionId = 0
                            pendingPermissionToken = null
                            value
                        }
                    }
                    if (pending == null) {
                        Log.w(TAG, "Ignoring USB permission broadcast with an invalid token")
                        return
                    }
                    val pendingRequest = pending.first
                    val invoke = pendingRequest.first
                    val expectedPath = pendingRequest.second
                    val expectedDevice = pendingRequest.third
                    val expectedSessionId = pending.second

                    if (invoke == null) {
                        Log.w(TAG, "USB permission broadcast but no pending invoke")
                        return
                    }

                    if (!granted || device == null) {
                        Log.i(TAG, "USB permission DENIED for ${device?.deviceName ?: "unknown device"}")
                        invoke.reject("Permission denied for USB device")
                        return
                    }

                    if (expectedDevice == null || expectedPath == null || device.deviceName != expectedDevice.deviceName) {
                        Log.w(
                            TAG,
                            "USB permission for unexpected device ${device.deviceName} " +
                            "(expected=${expectedDevice?.deviceName})"
                        )
                        invoke.reject("USB permission for unexpected device")
                        return
                    }

                    createAndConnectDevice(expectedDevice, expectedPath, expectedSessionId, invoke)
                }
            }
        }
        
        val filter = IntentFilter(ACTION_USB_PERMISSION)
        
        // Register with RECEIVER_EXPORTED flag on Android 13+ (TIRAMISU)
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            activity.registerReceiver(permissionReceiver, filter, Context.RECEIVER_EXPORTED)
        } else {
            activity.registerReceiver(permissionReceiver, filter)
        }
    }
    
    private fun handleDeviceFailure(path: String, failedDevice: HidDevice) {
        if (!connectedDevices.remove(path, failedDevice)) {
            failedDevice.closeConnection()
            return
        }
        Log.w(TAG, "HID reader stopped unexpectedly: $path")
        failedDevice.closeConnection()
        val payload = disconnectedPayload(
            failedDevice.path,
            failedDevice.displayName,
            failedDevice.connectionSessionId
        )
        emitDisconnected(payload)
    }

    private fun requestPermission(device: UsbDevice, token: String) {
        val intent = Intent(ACTION_USB_PERMISSION).apply {
            setPackage(activity.packageName)
            putExtra(EXTRA_PERMISSION_TOKEN, token)
        }

        val flags =
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) {
                PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
            } else {
                PendingIntent.FLAG_UPDATE_CURRENT
            }

        val permissionIntent = PendingIntent.getBroadcast(
            activity,
            token.hashCode(),
            intent,
            flags
        )

        try {
            val canRequest = synchronized(this) {
                if (destroyed || pendingPermissionToken != token) {
                    false
                } else {
                    usbManager.requestPermission(device, permissionIntent)
                    true
                }
            }
            if (canRequest) {
                Log.i(TAG, "Permission requested for device: ${device.deviceName}")
            }
        } catch (e: Exception) {
            val waiting = synchronized(this) {
                if (pendingPermissionToken == token) {
                    val waitingInvoke = pendingInvoke
                    pendingInvoke = null
                    pendingUsbDevice = null
                    pendingDevicePath = null
                    pendingPermissionToken = null
                    waitingInvoke
                } else {
                    null
                }
            }
            waiting?.reject("Failed to request USB permission: ${e.message}")
        }
    }
    
    private fun createAndConnectDevice(
        usbDevice: UsbDevice,
        path: String,
        sessionId: Long,
        invoke: Invoke
    ) {
        if (destroyed) {
            invoke.reject("HID plugin is no longer active")
            return
        }

        // Open device connection
        val connection = usbManager.openDevice(usbDevice)
        if (connection == null) {
            Log.e(TAG, "Failed to open connection to device: ${usbDevice.deviceName}")
            invoke.reject("Failed to open connection to device")
            return
        }

        // Create new HidDevice
        val hidDevice = HidDevice(usbDevice, connection, sessionId) { failedDevice ->
            handleDeviceFailure(path, failedDevice)
        }

        when (val result = hidDevice.initialize()) {
            is HidResult.Success -> {
                Log.i(TAG, "HidDevice created successfully")
                val installed = synchronized(this) {
                    if (destroyed) null
                    else connectedDevices.putIfAbsent(path, hidDevice) == null
                }
                if (installed == null) {
                    hidDevice.closeConnection()
                    invoke.reject("HID plugin is no longer active")
                    return
                }
                if (installed) {
                    when (val reading = hidDevice.startReading()) {
                        is HidResult.Success -> invoke.resolve()
                        is HidResult.Error -> {
                            connectedDevices.remove(path, hidDevice)
                            hidDevice.closeConnection()
                            invoke.reject("Failed to start HID reader: ${reading.message}", TAG)
                        }
                    }
                } else {
                    hidDevice.closeConnection()
                    invoke.reject("HID device is already connected")
                }
            }
            is HidResult.Error -> {
                hidDevice.closeConnection()
                invoke.reject("Failed to create HidDevice: ${result.message}", TAG)
            }
        }
    }

    @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
    override fun onDestroy() {
        cleanup()
        super.onDestroy()
    }

    fun cleanup() {
        val (pending, pendingIo) = synchronized(this) {
            if (destroyed) return
            destroyed = true
            val waitingInvoke = pendingInvoke
            pendingInvoke = null
            pendingUsbDevice = null
            pendingDevicePath = null
            pendingSessionId = 0
            pendingPermissionToken = null
            val waitingIo = pendingIoInvokes.toList()
            pendingIoInvokes.clear()
            waitingInvoke to waitingIo
        }
        pending?.reject("USB permission request cancelled")
        pendingIo.forEach { it.reject("HID plugin destroyed") }
        ioExecutor.shutdownNow()

        permissionReceiver?.let {
            try {
                activity.unregisterReceiver(it)
            } catch (e: Exception) {
                Log.w(TAG, "Failed to unregister USB permission receiver", e)
            }
            permissionReceiver = null
        }
        usbDetachReceiver?.let {
            try {
                activity.unregisterReceiver(it)
            } catch (e: Exception) {
                Log.w(TAG, "Failed to unregister USB detach receiver", e)
            }
            usbDetachReceiver = null
        }

        val devices = connectedDevices.values.toList()
        connectedDevices.clear()
        devices.forEach { it.closeConnection() }
    }

    // The host manifest declares this alias, disabled, holding the
    // USB_DEVICE_ATTACHED filter. Enabling it is the opt-in for Android's
    // "open Glacier EQ?" prompt on plug-in; the package manager stores it.
    private fun attachLauncher() =
        ComponentName(activity.packageName, "${activity.packageName}.UsbAttachLauncher")

    @Command
    fun getOpenOnAttach(invoke: Invoke) {
        try {
            val state = activity.packageManager.getComponentEnabledSetting(attachLauncher())
            invoke.resolve(JSObject().apply {
                put("enabled", state == PackageManager.COMPONENT_ENABLED_STATE_ENABLED)
            })
        } catch (e: IllegalArgumentException) {
            invoke.reject("USB attach launcher is not declared in the app manifest")
        }
    }

    @Command
    fun setOpenOnAttach(invoke: Invoke) {
        val args = invoke.parseArgs(OpenOnAttachArgs::class.java)
        val state = if (args.enabled) PackageManager.COMPONENT_ENABLED_STATE_ENABLED
            else PackageManager.COMPONENT_ENABLED_STATE_DISABLED
        try {
            activity.packageManager.setComponentEnabledSetting(
                attachLauncher(), state, PackageManager.DONT_KILL_APP
            )
            invoke.resolve()
        } catch (e: IllegalArgumentException) {
            invoke.reject("USB attach launcher is not declared in the app manifest")
        }
    }

    @Command
    fun enumerate(invoke: Invoke) {
        val ret = JSObject()
        val devices = JSArray()

        val deviceList = usbManager.deviceList

        for (dev in deviceList.values) {
            val device = JSObject()
            device.put("releaseNumber", 0)
            device.put("path", dev.deviceName)
            device.put("vendorId", dev.vendorId)
            device.put("productId", dev.productId)
            device.put("manufacturerString", dev.manufacturerName)
            device.put("productString", dev.productName)
            devices.put(device)
        }

        ret.put("devices", devices)
        invoke.resolve(ret)
    }

    @Command
    fun open(invoke: Invoke) {
        if (destroyed) {
            invoke.reject("HID plugin is no longer active")
            return
        }
        val args = invoke.parseArgs(OpenArgs::class.java)
        if (args.path == null) {
            invoke.reject("Path is required")
            return
        }
        val path = args.path!!

        val deviceList = usbManager.deviceList

        if (deviceList.containsKey(path)) {
            val device = deviceList[path]
            if (device != null) {
                Log.i(TAG, "Device found: ${device.deviceName}")
                
                // Check if we already have this device open
                val existingDevice = connectedDevices[path]
                if (existingDevice != null) {
                    invoke.reject("Device already open")
                    return
                }
                
                // Check for permission
                if (usbManager.hasPermission(device)) {
                    // We have permission, create and connect
                    createAndConnectDevice(device, path, args.sessionId, invoke)
                } else {
                    // No permission, request it first
                    val token = UUID.randomUUID().toString()
                    val accepted = synchronized(this) {
                        if (destroyed) {
                            false
                        } else {
                            pendingInvoke?.reject("Cancelled by subsequent connection request")
                            pendingDevicePath = path
                            pendingSessionId = args.sessionId
                            pendingUsbDevice = device
                            pendingInvoke = invoke
                            pendingPermissionToken = token
                            true
                        }
                    }
                    if (!accepted) {
                        invoke.reject("HID plugin is no longer active")
                        return
                    }
                    requestPermission(device, token)
                }
                return
            } else {
                invoke.reject("Device not found")
            }
        } else {
            invoke.reject("Path not found in device list")
        }
    }
    
    @Command
    fun close(invoke: Invoke) {
        val args = invoke.parseArgs(CloseArgs::class.java)
        if (args.path == null) {
            invoke.reject("Path is required")
            return
        }
        
        val path = args.path!!
        val expectedSessionId = args.sessionId
        val device = if (expectedSessionId != null) {
            val current = connectedDevices[path]
            if (current == null) {
                null
            } else if (current.connectionSessionId != expectedSessionId) {
                invoke.reject("Device session changed")
                return
            } else if (connectedDevices.remove(path, current)) {
                current
            } else {
                invoke.reject("Device session changed")
                return
            }
        } else {
            connectedDevices.remove(path)
        }
        if (device != null) {
            if (!enqueueIo(invoke) {
                    device.closeConnection()
                    finishIo(invoke) {
                        Log.i(TAG, "Device closed: $path")
                        invoke.resolve()
                    }
                }) {
                device.closeConnection()
            }
        } else {
            invoke.resolve()
        }
    }
    
    @Command
    fun read(invoke: Invoke) {
        val args = invoke.parseArgs(ReadArgs::class.java)
        if (args.path == null) {
            invoke.reject("Path is required")
            return
        }
        
        val path = args.path!!
        val device = connectedDevices[path]
        if (device == null) {
            invoke.reject("Device not open")
            return
        }
        
        enqueueIo(invoke) {
            when (val result = device.read(args.timeout)) {
                is HidResult.Success -> {
                    val ret = JSObject()
                    ret.put("data", JSArray(result.data))
                    finishIo(invoke) { invoke.resolve(ret) }
                }
                is HidResult.Error -> {
                    finishIo(invoke) {
                        invoke.reject("Failed to read from device: ${result.message}")
                    }
                }
            }
        }
    }
    
    @Command
    fun write(invoke: Invoke) {
        val args = invoke.parseArgs(WriteArgs::class.java)
        if (args.path == null || args.data == null) {
            invoke.reject("Path and data are required")
            return
        }
        
        val path = args.path!!
        val device = connectedDevices[path]
        if (device == null) {
            invoke.reject("Device not open")
            return
        }
        
        enqueueIo(invoke) {
            when (val result = device.write(args.reportId, args.data!!)) {
                is HidResult.Success -> {
                    finishIo(invoke) { invoke.resolve() }
                }
                is HidResult.Error -> {
                    finishIo(invoke) {
                        invoke.reject("Failed to write to device: ${result.message}")
                    }
                }
            }
        }
    }
}
