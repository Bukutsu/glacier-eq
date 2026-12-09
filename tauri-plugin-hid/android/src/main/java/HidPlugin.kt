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
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbEndpoint
import android.hardware.usb.UsbInterface
import android.hardware.usb.UsbManager
import android.hardware.usb.UsbRequest
import android.util.Log
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.UUID

private const val TAG = "HidPlugin"
private const val MAX_QUEUED_READS = 64
private const val READ_POLL_SLICE_MS = 100L
private const val WALKPLAY_REPORT_BYTES = 64

data class HidWriteDetails(
    val transport: String,
    val interfaceId: Int,
    val endpoint: Int,
    val bytes: Int,
    val inputEndpoint: Int?,
)

private fun sameUsbDevice(left: UsbDevice, right: UsbDevice): Boolean =
    left.deviceName == right.deviceName
        && left.vendorId == right.vendorId
        && left.productId == right.productId
        && left.deviceId == right.deviceId

sealed class HidResult<out T> {
    data class Success<T>(val data: T) : HidResult<T>()
    data class Error(val message: String, val exception: Exception? = null) : HidResult<Nothing>() {
        init {
            Log.e(TAG, message, exception)
        }
    }
}

class HidDevice(
    private val usbDevice: UsbDevice,
    private val deviceConnection: UsbDeviceConnection,
    private val sessionId: Long,
    private val onDisconnected: (HidDevice) -> Unit
) {
    private var usbInEndpoint: UsbEndpoint? = null
    private var usbOutEndpoint: UsbEndpoint? = null
    private var usbInterface: UsbInterface? = null
    
    private val readQueue = LinkedBlockingQueue<ByteArray>(MAX_QUEUED_READS)
    private val operationLock = Any()
    private val connectionLock = Any()
    @Volatile
    private var isReading = false
    @Volatile
    private var closed = false
    @Volatile
    private var resourcesReleased = false
    private var readThread: Thread? = null
    @Volatile
    private var activeReadRequest: UsbRequest? = null
    @Volatile
    private var readerFailure: String? = null

    val path: String
        get() = usbDevice.deviceName

    val connectionSessionId: Long
        get() = sessionId

    val displayName: String
        get() = usbDevice.productName ?: usbDevice.deviceName

    val readFailureReason: String?
        get() = readerFailure

    fun matchesDevice(device: UsbDevice): Boolean = sameUsbDevice(usbDevice, device)
    
    // Initialize and connect to the device
    fun initialize(): HidResult<Unit> {
        try {
            var selectedInterface: UsbInterface? = null
            var firstHidInterface: UsbInterface? = null
            for (i in 0 until usbDevice.interfaceCount) {
                val intf = usbDevice.getInterface(i)
                Log.i(TAG, "Interface Index: $i, ID: ${intf.id}, Class: ${intf.interfaceClass}, Subclass: ${intf.interfaceSubclass}, Protocol: ${intf.interfaceProtocol}, Endpoints: ${intf.endpointCount}")
                if (intf.interfaceClass == UsbConstants.USB_CLASS_HID) {
                    var hasIn = false
                    var hasOut = false
                    for (j in 0 until intf.endpointCount) {
                        val ep = intf.getEndpoint(j)
                        if (ep.type == UsbConstants.USB_ENDPOINT_XFER_INT) {
                            if (ep.direction == UsbConstants.USB_DIR_IN) {
                                hasIn = true
                            } else if (ep.direction == UsbConstants.USB_DIR_OUT) {
                                hasOut = true
                            }
                        }
                    }
                    Log.i(TAG, "Interface $i is HID: hasIn=$hasIn, hasOut=$hasOut")
                    if (firstHidInterface == null) {
                        firstHidInterface = intf
                    }
                    if (hasIn && hasOut && selectedInterface == null) {
                        selectedInterface = intf
                    }
                }
            }
            if (selectedInterface == null) {
                selectedInterface = firstHidInterface
            }
            if (selectedInterface == null) {
                for (i in 0 until usbDevice.interfaceCount) {
                    val intf = usbDevice.getInterface(i)
                    var hasIn = false
                    var hasOut = false
                    for (j in 0 until intf.endpointCount) {
                        val ep = intf.getEndpoint(j)
                        if (ep.type == UsbConstants.USB_ENDPOINT_XFER_INT) {
                            if (ep.direction == UsbConstants.USB_DIR_IN) {
                                hasIn = true
                            } else if (ep.direction == UsbConstants.USB_DIR_OUT) {
                                hasOut = true
                            }
                        }
                    }
                    if (hasIn && hasOut) {
                        selectedInterface = intf
                        break
                    }
                }
            }
            if (usbDevice.interfaceCount == 0) {
                return HidResult.Error("Device has no interfaces")
            }
            val usbInterface = selectedInterface ?: usbDevice.getInterface(0)
            this.usbInterface = usbInterface
            
            // Log device details
            Log.i(TAG, "Interface Count: ${usbDevice.interfaceCount}")
            Log.i(TAG, "Using Interface ID: ${usbInterface.id}")
            Log.i(TAG, "Interface Class: ${usbInterface.interfaceClass}")
            Log.i(TAG, "Interface Subclass: ${usbInterface.interfaceSubclass}")
            Log.i(TAG, "Interface Protocol: ${usbInterface.interfaceProtocol}")
            Log.i(TAG, "Interface Endpoint Count: ${usbInterface.endpointCount}")
            
            // Find IN and OUT endpoints
            for (i in 0 until usbInterface.endpointCount) {
                val endpoint: UsbEndpoint = usbInterface.getEndpoint(i)
                Log.i(TAG, "Endpoint ID: ${endpoint.endpointNumber}, Type: ${endpoint.type}, MaxPacketSize: ${endpoint.maxPacketSize}")
                Log.i(
                    TAG,
                    "Endpoint Direction: ${if (endpoint.direction == UsbConstants.USB_DIR_IN) "IN" else "OUT"}"
                )
                if (endpoint.direction == UsbConstants.USB_DIR_IN && endpoint.type == UsbConstants.USB_ENDPOINT_XFER_INT) {
                    Log.i(TAG, "Found IN endpoint: maxPacketSize=${endpoint.maxPacketSize}")
                    usbInEndpoint = endpoint
                }
                if (endpoint.direction == UsbConstants.USB_DIR_OUT && endpoint.type == UsbConstants.USB_ENDPOINT_XFER_INT) {
                    Log.i(TAG, "Found OUT endpoint: maxPacketSize=${endpoint.maxPacketSize}")
                    usbOutEndpoint = endpoint
                }
            }
            
            // Claim interface
            val claimed = deviceConnection.claimInterface(usbInterface, true)
            if (!claimed) {
                closeConnection()
                return HidResult.Error("Failed to claim interface")
            }
            Log.i(TAG, "Interface claimed successfully")
            
            return HidResult.Success(Unit)
        } catch (e: Exception) {
            closeConnection()
            return HidResult.Error("Error initializing device: ${e.message}", e)
        }
    }

    fun startReading(): HidResult<Unit> {
        val endpoint = usbInEndpoint ?: return HidResult.Error("Cannot start reader: IN endpoint not available")
        val request = UsbRequest()
        if (!request.initialize(deviceConnection, endpoint)) {
            Log.e(TAG, "Read thread: failed to initialize UsbRequest")
            request.close()
            return HidResult.Error("Failed to initialize USB read endpoint")
        }

        val thread = Thread {
            Log.i(TAG, "Background read thread started using UsbRequest")
            val bufferSize = maxOf(endpoint.maxPacketSize, 64)
            var readFailed = false
            try {
                var failureCount = 0
                val buffer = ByteBuffer.allocateDirect(bufferSize)
                while (isReading && !closed) {
                    buffer.clear()

                    val queued = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                        request.queue(buffer)
                    } else {
                        @Suppress("DEPRECATION")
                        request.queue(buffer, bufferSize)
                    }

                    if (!queued) {
                        Log.e(TAG, "Read thread: failed to queue UsbRequest")
                        failureCount++
                        if (failureCount > 5) {
                            Log.w(TAG, "Read thread: persistent queue failure (device disconnected), stopping loop")
                            readFailed = true
                            readerFailure = "could not queue an interrupt-IN request"
                            break
                        }
                        Thread.sleep(100)
                        continue
                    }

                    // closeConnection may have cancelled the request just
                    // before this thread queued it. Recheck under the same lock
                    // and cancel the newly queued request before waiting.
                    val stopAfterQueue = synchronized(connectionLock) {
                        if (isReading && !closed) {
                            false
                        } else {
                            try {
                                request.cancel()
                            } catch (_: Exception) {}
                            true
                        }
                    }
                    if (stopAfterQueue) break

                    val completed = deviceConnection.requestWait()
                    if (!isReading || closed) break
                    if (completed == null) {
                        failureCount++
                        if (failureCount > 5) {
                            Log.w(TAG, "Read thread: repeated requestWait failure, stopping loop")
                            readFailed = true
                            readerFailure = "Android did not complete the interrupt-IN request"
                            break
                        }
                        Thread.sleep(10)
                        continue
                    }
                    if (completed !== request) {
                        Log.w(TAG, "Read thread: unexpected UsbRequest completion")
                        failureCount++
                        if (failureCount > 5) {
                            readFailed = true
                            readerFailure = "unexpected interrupt-IN completion"
                            break
                        }
                        continue
                    }
                    failureCount = 0

                    val bytesRead = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                        val size = buffer.position()
                        buffer.flip()
                        size
                    } else {
                        buffer.flip()
                        buffer.remaining()
                    }

                    if (bytesRead > 0) {
                        val data = ByteArray(bytesRead)
                        buffer.get(data)
                        Log.i(TAG, "Read thread: got data (size=$bytesRead): " + data.joinToString(", ") { String.format("%02X", it) })
                        if (!readQueue.offer(data)) {
                            readQueue.poll()
                            readQueue.offer(data)
                        }
                    }
                }
            } catch (e: InterruptedException) {
                readFailed = !closed
                if (readFailed) readerFailure = "interrupt-IN reader was interrupted"
                Log.i(TAG, "Read thread interrupted")
            } catch (e: Exception) {
                readFailed = !closed
                if (readFailed) readerFailure = "interrupt-IN reader failed: ${e.message}"
                Log.e(TAG, "Read thread exception: ${e.message}", e)
            } finally {
                try {
                    request.cancel()
                    request.close()
                } catch (_: Exception) {}
                synchronized(connectionLock) {
                    if (activeReadRequest === request) activeReadRequest = null
                }
                if (readFailed && !closed) {
                    // Release the claimed interface before notifying the
                    // frontend. The callback may immediately start a reconnect;
                    // an event that races ahead of release would leave the old
                    // device interface claimed.
                    releaseConnectionResources()
                    onDisconnected(this)
                } else {
                    val releaseFromReader = synchronized(connectionLock) {
                        closed && readThread === Thread.currentThread()
                    }
                    if (releaseFromReader) {
                        // If closeConnection was requested from the reader itself,
                        // defer resource release until this thread has finished.
                        releaseConnectionResources()
                    }
                }
                Log.i(TAG, "Background read thread stopped")
            }
        }

        synchronized(connectionLock) {
            if (closed) {
                try {
                    request.cancel()
                    request.close()
                } catch (_: Exception) {}
                return HidResult.Error("Cannot start reader: device is closed")
            }
            isReading = true
            readQueue.clear()
            activeReadRequest = request
            readThread = thread
            thread.start()
        }
        return HidResult.Success(Unit)
    }

    // Read data from the device queue (thread-safe, timed block)
    fun read(timeout: Int): HidResult<ByteArray> = synchronized(operationLock) {
        if (usbInEndpoint == null) {
            return@synchronized HidResult.Error("Cannot read: IN endpoint not available")
        }

        val deadline = if (timeout < 0) {
            Long.MAX_VALUE
        } else {
            System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeout.toLong())
        }
        try {
            while (!closed) {
                val remainingNanos = deadline - System.nanoTime()
                if (timeout >= 0 && remainingNanos <= 0) break
                val waitMs = if (timeout < 0) {
                    READ_POLL_SLICE_MS
                } else {
                    minOf(
                        READ_POLL_SLICE_MS,
                        TimeUnit.NANOSECONDS.toMillis(remainingNanos).coerceAtLeast(1L)
                    )
                }
                val data = readQueue.poll(waitMs, TimeUnit.MILLISECONDS)
                if (data != null) {
                    Log.i(TAG, "read: got data from queue (size=${data.size}): " + data.joinToString(", ") { String.format("%02X", it) })
                    return@synchronized HidResult.Success(data)
                }
            }
            when {
                readerFailure != null -> HidResult.Error("Device disconnected: ${readerFailure}")
                closed -> HidResult.Error("Device is closed")
                else -> HidResult.Success(ByteArray(0))
            }
        } catch (e: InterruptedException) {
            Thread.currentThread().interrupt()
            HidResult.Error("USB read interrupted", e)
        } catch (e: Exception) {
            HidResult.Error("Read error: ${e.message}", e)
        }
    }
    
    // Write an HID report. The report ID is kept separate because it belongs in
    // SET_REPORT's wValue, while interrupt transfers only include it when non-zero.
    fun write(reportId: Int, data: ByteArray): HidResult<HidWriteDetails> {
        if (reportId !in 0..0xFF) {
            return HidResult.Error("Report ID is out of range: $reportId")
        }

        return synchronized(operationLock) {
            synchronized(connectionLock) {
                if (closed) {
                    HidResult.Error("Cannot write: device is closed")
                } else {
                    val outEndpoint = usbOutEndpoint
                    if (usbDevice.vendorId == 0x3302 && usbDevice.productId == 0x43E8 && reportId == 0x4B) {
                        if (data.size >= WALKPLAY_REPORT_BYTES) {
                            return HidResult.Error("Black Pearl report exceeds $WALKPLAY_REPORT_BYTES bytes")
                        }
                        val payload = data.copyOf(WALKPLAY_REPORT_BYTES - 1)
                        return if (outEndpoint != null) {
                            writeInterrupt(outEndpoint, reportId, payload)
                        } else {
                            writeViaControlTransfer(reportId, payload)
                        }
                    }
                    // Many USB HID DACs only process commands sent through SET_REPORT.
                    val controlResult = writeViaControlTransfer(reportId, data)
                    if (controlResult is HidResult.Success || outEndpoint == null) {
                        controlResult
                    } else {
                        writeInterrupt(outEndpoint, reportId, data)
                    }
                }
            }
        }
    }

    private fun writeInterrupt(endpoint: UsbEndpoint, reportId: Int, data: ByteArray): HidResult<HidWriteDetails> {
        val ifaceId = usbInterface?.id ?: return HidResult.Error("Cannot write: interface is not available")
        val report = if (reportId == 0) data else byteArrayOf(reportId.toByte()) + data
        if (report.size > endpoint.maxPacketSize) {
            return HidResult.Error("Interrupt OUT report is ${report.size} bytes, endpoint maximum is ${endpoint.maxPacketSize}")
        }
        return try {
            val written = deviceConnection.bulkTransfer(endpoint, report, report.size, 1000)
            if (written == report.size) {
                HidResult.Success(HidWriteDetails("interrupt OUT", ifaceId, endpoint.address, written, usbInEndpoint?.address))
            } else {
                HidResult.Error("Interrupt OUT failed: interface=$ifaceId endpoint=${endpoint.address} result=$written expected=${report.size}")
            }
        } catch (e: Exception) {
            HidResult.Error("Interrupt OUT failed: interface=$ifaceId endpoint=${endpoint.address}: ${e.message}", e)
        }
    }

    // SET_REPORT receives the report ID for numbered reports. Unnumbered HID
    // reports omit the zero ID byte from the control-transfer payload.
    private fun writeViaControlTransfer(reportId: Int, data: ByteArray): HidResult<HidWriteDetails> {
        val ifaceId = usbInterface?.id
            ?: return HidResult.Error("Cannot write: interface is not available")
        val wValue = 0x0200 or reportId
        val controlData = if (reportId == 0) {
            data
        } else {
            byteArrayOf(reportId.toByte()) + data
        }

        Log.i(TAG, "write (controlTransfer): SET_REPORT reportId=0x${String.format("%02X", reportId)}, ifaceId=$ifaceId, dataSize=${controlData.size}")

        return try {
            val result = deviceConnection.controlTransfer(
                0x21,       // bmRequestType: host-to-device, class, interface
                0x09,       // bRequest: SET_REPORT
                wValue,     // wValue: report type (output=0x02) | report ID
                ifaceId,    // wIndex: interface number
                controlData,
                controlData.size,
                1000
            )

            Log.i(TAG, "write (controlTransfer): result=$result")
            if (result == controlData.size) {
                HidResult.Success(HidWriteDetails("SET_REPORT", ifaceId, 0, result, usbInEndpoint?.address))
            } else {
                HidResult.Error("SET_REPORT failed: interface=$ifaceId result=$result expected=${controlData.size}")
            }
        } catch (e: Exception) {
            HidResult.Error("SET_REPORT failed: ${e.message}", e)
        }
    }
    
    // Close the connection and release resources. This method is idempotent.
    fun closeConnection() {
        val thread: Thread?
        synchronized(connectionLock) {
            if (closed) return
            closed = true
            isReading = false
            try {
                activeReadRequest?.let { request ->
                    request.cancel()
                }
            } catch (_: Exception) {}
            thread = readThread
        }

        if (thread != null && thread === Thread.currentThread()) {
            Log.e(TAG, "Connection close requested from the HID reader thread")
            return
        }

        if (thread != null && thread !== Thread.currentThread()) {
            thread.interrupt()
            try {
                thread.join(1000)
            } catch (_: InterruptedException) {
                Thread.currentThread().interrupt()
            }
            if (thread.isAlive) {
                // Do not report a successful close while the interface is
                // still claimed. Closing the connection/request is the bounded
                // escape hatch for a wedged driver; the idempotent release
                // guard makes the reader's eventual finally block harmless.
                Log.w(TAG, "Reader did not exit within 1s; forcing connection release")
                releaseConnectionResources()
                return
            }
        }

        releaseConnectionResources()
    }

    private fun releaseConnectionResources() {
        val shouldRelease = synchronized(connectionLock) {
            if (resourcesReleased) {
                false
            } else {
                resourcesReleased = true
                closed = true
                readThread = null
                readQueue.clear()
                true
            }
        }
        if (!shouldRelease) return
        try {
            usbInterface?.let {
                deviceConnection.releaseInterface(it)
            }
        } catch (e: Exception) {
            Log.e(TAG, "Error releasing USB interface", e)
        } finally {
            try {
                deviceConnection.close()
            } catch (e: Exception) {
                Log.e(TAG, "Error closing USB connection", e)
            }
        }
    }
}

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

    private fun disconnectedPayload(path: String, name: String, sessionId: Long, reason: String): JSObject = JSObject().apply {
        put("path", path)
        put("name", name)
        put("session_id", sessionId)
        put("reason", reason)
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
                            val result = goAsync()
                            try {
                                ioExecutor.execute {
                                    try {
                                        detached.closeConnection()
                                        if (connectedDevices.remove(it.deviceName, detached)) {
                                            emitDisconnected(disconnectedPayload(
                                                it.deviceName,
                                                detached.displayName,
                                                detached.connectionSessionId,
                                                "USB device detached"
                                            ))
                                        }
                                    } finally {
                                        result.finish()
                                    }
                                }
                            } catch (error: java.util.concurrent.RejectedExecutionException) {
                                result.finish()
                                Log.w(TAG, "USB detach received during plugin shutdown", error)
                            }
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

                    if (expectedDevice == null || expectedPath == null || !sameUsbDevice(device, expectedDevice)) {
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
            failedDevice.connectionSessionId,
            failedDevice.readFailureReason ?: "USB interrupt-IN reader stopped"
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
        enqueueIo(invoke) { openDevice(usbDevice, path, sessionId, invoke) }
    }

    private fun openDevice(usbDevice: UsbDevice, path: String, sessionId: Long, invoke: Invoke) {
        if (destroyed) return
        val current = usbManager.deviceList[path]
        if (current == null || !sameUsbDevice(current, usbDevice)) {
            finishIo(invoke) { invoke.reject("USB device detached before it could be opened") }
            return
        }

        // Open device connection
        val connection = usbManager.openDevice(current)
        if (connection == null) {
            Log.e(TAG, "Failed to open connection to device: ${usbDevice.deviceName}")
            finishIo(invoke) { invoke.reject("Failed to open connection to device") }
            return
        }

        // Create new HidDevice
        val hidDevice = HidDevice(current, connection, sessionId) { failedDevice ->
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
                    return
                }
                if (installed) {
                    when (val reading = hidDevice.startReading()) {
                        is HidResult.Success -> finishIo(invoke) { invoke.resolve() }
                        is HidResult.Error -> {
                            connectedDevices.remove(path, hidDevice)
                            hidDevice.closeConnection()
                            finishIo(invoke) { invoke.reject("Failed to start HID reader: ${reading.message}", TAG) }
                        }
                    }
                } else {
                    hidDevice.closeConnection()
                    finishIo(invoke) { invoke.reject("HID device is already connected") }
                }
            }
            is HidResult.Error -> {
                hidDevice.closeConnection()
                finishIo(invoke) { invoke.reject("Failed to create HidDevice: ${result.message}", TAG) }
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
        if (devices.isNotEmpty()) {
            ioExecutor.execute { devices.forEach { it.closeConnection() } }
        }
        ioExecutor.shutdown()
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
                Thread({ device.closeConnection() }, "HidPlugin-Close").start()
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
                    val details = JSObject().apply {
                        put("transport", result.data.transport)
                        put("interfaceId", result.data.interfaceId)
                        put("endpoint", result.data.endpoint)
                        put("bytes", result.data.bytes)
                        put("inputEndpoint", result.data.inputEndpoint)
                    }
                    finishIo(invoke) { invoke.resolve(details) }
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
