package com.bukutsu.glaciereq.dev

import android.app.Application
import android.app.PendingIntent
import android.content.*
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.*
import android.os.Build
import androidx.core.content.IntentCompat
import androidx.lifecycle.AndroidViewModel
import org.json.JSONObject
import com.bukutsu.glaciereq.dev.hid.HidDevice
import com.bukutsu.glaciereq.dev.hid.HidResult
import com.bukutsu.glaciereq.dev.hid.sameUsbDevice
import java.util.UUID
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

private fun <T> HidResult<T>.checked(): T = when (this) {
    is HidResult.Success -> data
    is HidResult.Error -> throw IllegalStateException(message, exception)
}

internal class Connection(val dac: Dac, val id: Long) {
    var status by mutableStateOf("Connecting…")
    var reading by mutableStateOf<Reading?>(null)
    var edited by mutableStateOf(emptyList<Band>())
    var writing by mutableStateOf(false)
    var controlMessage by mutableStateOf("")
    var compareHeld by mutableStateOf(false)
    /** Editor document that actually landed in DAC RAM, for auto-save. */
    var lastRamApplied: EditorSnapshot? = null
    var opened by mutableStateOf(false)
    var compareRestoreJson: String? = null
    var permissionToken: String? = null
    @Volatile var cancelled = false
    // Only the serial worker opens, uses or closes this handle.
    var hid: HidDevice? = null
    var simIo: SimulatedWalkplayIo? = null

    fun port(): ReportIo {
        val sim = simIo
        if (sim != null) {
            return object : ReportIo {
                override fun read(timeout: Int): ByteArray {
                    check(!cancelled) { "USB session ended" }
                    return sim.read(timeout)
                }
                override fun write(reportId: Int, payload: ByteArray) {
                    check(!cancelled) { "USB session ended" }
                    sim.write(reportId, payload)
                }
            }
        }
        return object : ReportIo {
            private fun active(): HidDevice {
                check(!cancelled) { "USB session ended" }
                return checkNotNull(hid)
            }
            override fun read(timeout: Int) = active().read(timeout).checked()
            override fun write(reportId: Int, payload: ByteArray) = active().write(reportId, payload).checked()
        }
    }
}

internal data class ConnectionNotice(
    val seq: Long,
    val connected: Boolean,
    val name: String,
    val isError: Boolean = false,
)

internal class UsbModel @JvmOverloads constructor(
    private val app: Application,
    private val worker: ExecutorService = Executors.newSingleThreadExecutor(),
) : AndroidViewModel(app) {
    private val manager = app.getSystemService(UsbManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val core by lazy { AppStores.core }
    private val permissionAction = "${app.packageName}.USB_PERMISSION"
    private var nextId = 0L
    private var cleared = false
    var devices by mutableStateOf(emptyList<Dac>())
        private set
    var notice by mutableStateOf("")
        private set
    var connectionNotice by mutableStateOf<ConnectionNotice?>(null)
        private set
    private var noticeSeq = 0L
    var current by mutableStateOf<Connection?>(null)
        private set

    private fun emitConnectionNotice(connected: Boolean, name: String, isError: Boolean = false) {
        connectionNotice = ConnectionNotice(++noticeSeq, connected, name, isError)
    }

    fun consumeConnectionNotice(seq: Long) {
        if (connectionNotice?.seq == seq) connectionNotice = null
    }

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val session = current
            when (intent.action) {
                permissionAction -> {
                    val token = session?.permissionToken ?: return
                    if (intent.getStringExtra("token") != token) return
                    session.permissionToken = null
                    AppStores.log("info", "usb", "Permission callback for ${session.dac.name}")
                    open(session, requested = true)
                }
                UsbManager.ACTION_USB_DEVICE_DETACHED -> {
                    val usb = IntentCompat.getParcelableExtra(intent, UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
                    if (session != null && usb != null && sameUsbDevice(session.dac.usb ?: return, usb)) {
                        disconnect(session.lostMessage())
                    } else scan()
                }
                UsbManager.ACTION_USB_DEVICE_ATTACHED -> scan()
            }
        }
    }

    init {
        AppStores.init(app)
        val filter = IntentFilter().apply {
            addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
            addAction(permissionAction)
        }
        if (Build.VERSION.SDK_INT >= 33) {
            app.registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("UnspecifiedRegisterReceiverFlag")
            app.registerReceiver(receiver, filter)
        }
    }

    fun scan() {
        if (cleared) return
        if (manager == null) {
            notice = "This phone doesn’t support USB host mode."
            return
        }
        worker.execute {
            val found = runCatching {
                manager.deviceList.values.mapNotNull { core.identify(it) }
            }
            main.post {
                if (!cleared) {
                    devices = found.getOrElse {
                        AppStores.log("error", "usb", "Scan failed: ${it.message}")
                        notice = "USB scan failed: ${it.message}"
                        emptyList()
                    }
                    if (devices.isNotEmpty()) {
                        AppStores.log("info", "usb", "Found ${devices.size} supported DAC(s)")
                    }
                }
            }
        }
    }

    fun connect(dac: Dac) {
        if (current != null || dac.simulated || cleared) return
        notice = ""
        val session = Connection(dac, ++nextId)
        current = session
        AppStores.log("info", "usb", "Connecting to ${dac.name}")
        open(session, requested = false)
    }

    fun connectSimulated(seedDemo: Boolean = true) {
        if (current != null || cleared) return
        notice = ""
        worker.execute {
            val dac = core.identifySimulated()
            val session = Connection(dac, ++nextId)
            session.simIo = SimulatedWalkplayIo()
            main.post {
                if (!cleared) {
                    current = session
                    AppStores.log("info", "usb", "Connected simulated ${dac.name}")
                    emitConnectionNotice(connected = true, name = dac.name)
                }
            }
            if (AppStores.settingsOrNull()?.autoRead == false) {
                main.post { if (current === session) session.status = "Connected (simulated). Tap Read EQ." }
                return@execute
            }
            try {
                // Seed the simulated DAC with the demo curve (RAM apply, no
                // flash commit) so the demo graph and controls show a shaped
                // response instead of a flat line. Best effort only.
                if (seedDemo) runCatching {
                    core.transact(dac, session.port(), bandsToJson(demoBands, -25).toString(), -1, skipVerification = true)
                }
                val reading = core.transact(dac, session.port(), null, -1)
                main.post {
                    if (current === session) {
                        session.edited = reading.bands
                        session.reading = reading
                        session.status = ""
                    }
                }
            } catch (e: Exception) {
                main.post {
                    if (current === session) disconnect("Simulated DAC read failed: ${e.message}")
                }
            }
        }
    }

    private fun Connection.lostMessage() = when {
        writing && dac.restart -> "DAC restarted or disconnected. Reconnect and read the EQ to check the save."
        writing -> "Disconnected during write. Reconnect to check the EQ."
        else -> "USB device disconnected."
    }

    private fun run(session: Connection, operation: () -> Unit) {
        worker.execute {
            if (session.cancelled) return@execute
            try {
                operation()
            } catch (e: Exception) {
                AppStores.log("error", "usb", "${session.dac.name}: ${e.message}")
                main.post {
                    if (current === session) {
                        val hint = if (session.writing) " Reconnect and read the EQ before retrying." else ""
                        disconnect("${e.message}$hint")
                    }
                }
            }
        }
    }

    /**
     * Create the transport and claim its interface, retrying once with a
     * fresh connection when the first claim fails (transient right after a
     * permission grant or a previous app releasing the device).
     */
    private fun logDescriptors(attached: UsbDevice) {
        for (i in 0 until attached.interfaceCount) {
            val intf = attached.getInterface(i)
            val eps = (0 until intf.endpointCount).joinToString(", ") { j ->
                val ep = intf.getEndpoint(j)
                "0x${ep.address.toString(16)}/t${ep.type}/m${ep.maxPacketSize}"
            }
            AppStores.log(
                "info", "usb",
                "iface $i id=${intf.id} class=${intf.interfaceClass} sub=${intf.interfaceSubclass} proto=${intf.interfaceProtocol} eps=[$eps]",
            )
        }
    }

    private fun openHid(session: Connection, attached: UsbDevice, connection: android.hardware.usb.UsbDeviceConnection): HidDevice {
        logDescriptors(attached)
        var hid = HidDevice(attached, connection, session.id) {
            main.post { if (current === session) disconnect(session.lostMessage()) }
        }
        session.hid = hid
        var result = hid.initialize()
        if (result is HidResult.Error && result.message.contains("claim")) {
            AppStores.log("info", "usb", "Claim failed once for ${session.dac.name}; reopening")
            hid.closeConnection()
            Thread.sleep(400)
            val connection2 = checkNotNull(
                checkNotNull(manager) { "USB host mode unavailable" }.openDevice(attached),
            ) { "Cannot open USB device" }
            hid = HidDevice(attached, connection2, session.id) {
                main.post { if (current === session) disconnect(session.lostMessage()) }
            }
            session.hid = hid
            result = hid.initialize()
        }
        result.checked()
        AppStores.log("info", "usb", "Claimed ${hid.claimedInterfaceInfo}")
        return hid
    }

    private fun open(session: Connection, requested: Boolean) = run(session) {
        val manager = checkNotNull(manager) { "USB host mode unavailable" }
        val usb = session.dac.usb ?: error("Simulated device has no USB connection")
        val attached = manager.deviceList[usb.deviceName]
        check(attached != null && sameUsbDevice(usb, attached)) { "Device unplugged" }
        if (!manager.hasPermission(attached)) {
            check(!requested) { "USB permission denied. Tap the device to retry." }
            val token = UUID.randomUUID().toString()
            // Immutable callback: trust only a fresh UsbManager permission check, never broadcast extras.
            val intent = Intent(permissionAction).setPackage(app.packageName).putExtra("token", token)
            // Match the original plugin: on Android 12+ the USB permission
            // PendingIntent must be mutable so the system can deliver the
            // result reliably (some OEM builds mishandle immutable ones).
            // The token extra still identifies our request; the grant itself
            // is always re-checked via hasPermission below.
            val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
            } else {
                PendingIntent.FLAG_UPDATE_CURRENT
            }
            val callback = PendingIntent.getBroadcast(app, token.hashCode(), intent, flags)
            main.post {
                if (current === session) {
                    session.permissionToken = token
                    session.status = "Waiting for USB permission…"
                    run(session) { manager.requestPermission(attached, callback) }
                } else callback.cancel()
            }
            return@run
        }
        check(attached.productName.orEmpty() == session.dac.product) { "USB device changed. Scan again." }
        if (session.cancelled) return@run
        val connection = checkNotNull(manager.openDevice(attached)) { "Cannot open USB device" }
        if (session.cancelled) return@run
        val hid = openHid(session, attached, connection)
        hid.startReading().checked()
        session.opened = true
        // Let the device settle after claim (the original app had a JS
        // round-trip here); an immediate first write can stall on some DACs.
        Thread.sleep(250)
        // A device without a hardware EQ (for example a controls-only
        // Dawn Pro) still connects: its volume, filters and tone controls
        // are the point, and reading an EQ from it would fail.
        if (!session.dac.hardwareEq) {
            main.post {
                if (current === session) {
                    session.status = "Connected. This device has no hardware EQ."
                    emitConnectionNotice(connected = true, name = session.dac.name)
                }
            }
            return@run
        }
        if (AppStores.settingsOrNull()?.autoRead == false) {
            main.post {
                if (current === session) {
                    session.status = "Connected. Tap Read EQ to load its settings."
                    emitConnectionNotice(connected = true, name = session.dac.name)
                }
            }
            return@run
        }
        main.post { if (current === session) session.status = "Reading EQ…" }
        val reading = try {
            core.transact(session.dac, session.port(), null, -1)
        } catch (e: Exception) {
            AppStores.log("info", "usb", "First read failed (${e.message}); retrying once")
            Thread.sleep(300)
            core.transact(session.dac, session.port(), null, -1)
        }
        main.post {
            if (current === session) {
                session.edited = reading.bands
                session.reading = reading
                session.status = ""
                emitConnectionNotice(connected = true, name = session.dac.name)
            }
        }
    }

    fun reread(session: Connection) {
        if (current !== session || session.writing) return
        session.status = "Reading EQ…"
        run(session) {
            val reading = core.transact(session.dac, session.port(), null, -1)
            main.post {
                if (current === session) {
                    session.edited = reading.bands
                    session.reading = reading
                    session.status = ""
                }
            }
        }
    }

    /**
     * An edited EQ can have a different band count than the snapshot it came
     * from (added or removed bands, a profile or AutoEQ import, a restored
     * draft). The device only accepts its own count, so pad with disabled
     * bands and drop anything past it instead of failing the write.
     */
    private fun fitToDevice(edited: List<Band>, device: List<Band>): List<Band> =
        List(device.size) { index ->
            edited.getOrNull(index) ?: device[index].copy(tenthsDb = 0, enabled = false)
        }

    fun save(
        session: Connection, reading: Reading, edited: List<Band>, preampTenths: Int, slot: Int,
        onDone: (Boolean) -> Unit = {},
    ) {
        if (current !== session || session.reading !== reading || session.writing) return
        if (session.compareHeld) {
            session.controlMessage = "Release the compare hold before writing."
            return
        }
        val skipVerification = AppStores.settingsOrNull()?.verifyWrites == false
        session.writing = true
        session.status = if (skipVerification) "Writing EQ…" else "Writing and verifying EQ…"
        run(session) {
            val verified = core.transact(
                session.dac, session.port(), reading.encode(fitToDevice(edited, reading.bands), preampTenths), slot, skipVerification,
            )
            main.post {
                if (current !== session) return@post
                onDone(true)
                if (verified.restarts || (session.dac.restart && !skipVerification)) {
                    reconnectAfterRestart(session.dac, "Saved and verified on the DAC. " +
                        "The DAC restarted; its EQ was read back.")
                } else {
                    session.edited = verified.bands
                    session.reading = verified
                    session.status = if (skipVerification) {
                        "Saved to DAC (not verified)."
                    } else {
                        "Saved and verified on the DAC."
                    }
                    session.writing = false
                }
            }
        }
    }

    /** Save a complete EQ document (for example a stored profile) to the DAC. */
    fun saveDraft(session: Connection, draftJson: String, slot: Int) {
        if (current !== session || session.writing || session.reading == null) return
        if (session.compareHeld) {
            session.controlMessage = "Release the compare hold before writing."
            return
        }
        val skipVerification = AppStores.settingsOrNull()?.verifyWrites == false
        session.writing = true
        session.status = if (skipVerification) "Writing EQ…" else "Writing and verifying EQ…"
        run(session) {
            val verified = core.transact(session.dac, session.port(), draftJson, slot, skipVerification)
            main.post {
                if (current !== session) return@post
                if (verified.restarts || (session.dac.restart && !skipVerification)) {
                    reconnectAfterRestart(session.dac, "Saved to the DAC. The DAC restarted; its EQ was read back.")
                } else {
                    session.edited = verified.bands
                    session.reading = verified
                    session.status = if (skipVerification) "Saved to DAC (not verified)." else "Saved and verified on the DAC."
                    session.writing = false
                }
            }
        }
    }

    /** Write EQ to RAM only, without saving to flash. */
    fun applyTemporary(session: Connection, eqJson: String, onDone: (Reading) -> Unit) {
        if (current !== session || session.writing) return
        session.controlMessage = "Applying EQ to DAC RAM…"
        worker.execute {
            try {
                val command = JSONObject().put("command", "apply_eq_state").put("peq", JSONObject(eqJson))
                val outcome = core.execute(session.dac, session.port(), command)
                val reading = Reading(JSONObject(outcome))
                main.post {
                    if (current === session) {
                        session.controlMessage = "EQ applied to DAC RAM until restart."
                        onDone(reading)
                    }
                }
            } catch (e: Exception) {
                controlFailed(session, e)
            }
        }
    }

    /** Hold-to-compare: play the EQ with every filter off (preamp kept). */
    fun startCompare(session: Connection, playingJson: String) {
        if (current !== session || session.cancelled || session.compareHeld || session.writing) return
        val bypassed = runCatching {
            val (bands, preamp) = bandsFromJson(JSONObject(playingJson))
            bandsToJson(bands.map { it.copy(enabled = false) }, preamp).toString()
        }.getOrElse { playingJson }
        session.compareHeld = true
        session.compareRestoreJson = playingJson
        worker.execute {
            try {
                val command = JSONObject().put("command", "live_apply_eq_state")
                    .put("peq", JSONObject(bypassed)).put("melody_slot", JSONObject.NULL)
                core.execute(session.dac, session.port(), command)
            } catch (e: Exception) {
                AppStores.log("error", "usb", "Compare apply failed: ${e.message}")
            }
        }
    }

    /** End hold-to-compare: put back the EQ that was playing before the hold. */
    fun endCompare(session: Connection) {
        if (current !== session || !session.compareHeld) return
        session.compareHeld = false
        val restore = session.compareRestoreJson ?: return
        session.compareRestoreJson = null
        worker.execute {
            try {
                val command = JSONObject().put("command", "live_apply_eq_state")
                    .put("peq", JSONObject(restore)).put("melody_slot", JSONObject.NULL)
                core.execute(session.dac, session.port(), command)
            } catch (e: Exception) {
                AppStores.log("error", "usb", "Compare restore failed: ${e.message}")
            }
        }
    }

    fun liveApply(session: Connection, eqJson: String, applied: EditorSnapshot? = null) {
        if (current !== session || session.writing || session.cancelled || session.compareHeld) return
        worker.execute {
            try {
                val command = JSONObject().put("command", "live_apply_eq_state")
                    .put("peq", JSONObject(eqJson))
                    .put("melody_slot", JSONObject.NULL)
                core.execute(session.dac, session.port(), command)
                main.post { if (current === session) session.lastRamApplied = applied }
            } catch (e: Exception) {
                AppStores.log("error", "usb", "Live apply failed: ${e.message}")
                main.post {
                    if (current === session) session.controlMessage = "Live apply failed: ${e.message}"
                }
            }
        }
    }

    private fun controlFailed(session: Connection, e: Exception) {
        if (session.cancelled) return
        AppStores.log("error", "usb", "${session.dac.name} control: ${e.message}")
        main.post {
            if (current === session) session.controlMessage = e.message ?: "Device control failed"
        }
    }

    /** Run a typed glacier-core command; outcome handling stays in the caller. */
    fun executeControl(
        session: Connection, command: JSONObject, onOutcome: (String) -> Unit,
    ) {
        if (current !== session || session.cancelled) return
        if (session.hid == null && session.simIo == null) return
        worker.execute {
            try {
                val outcome = core.execute(session.dac, session.port(), command)
                main.post { if (current === session) onOutcome(outcome) }
            } catch (e: Exception) {
                controlFailed(session, e)
            }
        }
    }

    fun dawnControl(
        session: Connection, command: JSONObject, onOutcome: (JSONObject) -> Unit,
    ) {
        if (current !== session || session.cancelled) return
        if (session.hid == null && session.simIo == null) return
        worker.execute {
            try {
                val outcome = core.dawnCommand(session.dac, session.port(), command)
                main.post { if (current === session) onOutcome(outcome) }
            } catch (e: Exception) {
                controlFailed(session, e)
            }
        }
    }

    fun resetEq(session: Connection, slot: Int) {
        if (current !== session || session.writing) return
        session.controlMessage = "Resetting device EQ…"
        val command = JSONObject().put("command", "reset_device_eq")
        if (session.dac.controls == "melody") {
            command.put("melody_slot", slot)
            command.put("fiio_slot", JSONObject.NULL)
        } else {
            command.put("melody_slot", JSONObject.NULL)
            if (slot >= 0) command.put("fiio_slot", slot) else command.put("fiio_slot", JSONObject.NULL)
        }
        executeControl(session, command) { outcome ->
            if (outcome == "true" || session.dac.restart) {
                reconnectAfterRestart(session.dac, "Device EQ reset to flat and read back.")
            } else {
                session.controlMessage = "Device EQ reset to flat."
                reread(session)
            }
        }
    }

    fun resetControls(session: Connection, onDone: () -> Unit) {
        if (current !== session || session.writing) return
        session.controlMessage = "Resetting device controls…"
        val command = if (session.dac.controls == "cayin") {
            JSONObject().put("command", "cayin_reset").put("factory", false)
        } else {
            JSONObject().put("command", "reset_device_controls")
        }
        executeControl(session, command) {
            session.controlMessage = "Device controls reset to defaults."
            onDone()
        }
    }

    fun factoryReset(session: Connection) {
        if (current !== session || session.writing) return
        session.controlMessage = "Restoring factory defaults…"
        val command = if (session.dac.controls == "cayin") {
            JSONObject().put("command", "cayin_reset").put("factory", true)
        } else {
            JSONObject().put("command", "execute_factory_reset")
        }
        executeControl(session, command) {
            disconnect("Factory defaults restored. Reconnect the DAC to read its EQ.")
        }
    }

    fun setUserBank(session: Connection, slot: Int) {
        if (current !== session || session.writing) return
        session.controlMessage = "Selecting EQ bank $slot…"
        executeControl(session, JSONObject().put("command", "set_user_eq_bank").put("slot", slot)) {
            session.controlMessage = "Reading bank $slot…"
            reread(session)
        }
    }

    /**
     * Reopen the DAC after a save/reset that restarted it, retrying while it
     * re-enumerates, then read its EQ back. Runs inline on the serial worker
     * (reusing open() would deadlock: its run block queues behind this task).
     * Falls back to manual reconnect instructions if it never comes back.
     */
    private fun reconnectAfterRestart(dac: Dac, successStatus: String) {
        val old = current
        old?.cancelled = true
        if (old != null && current === old) current = null
        notice = ""
        worker.execute {
            runCatching { old?.hid?.closeConnection() }
            var restored = false
            var lastError = "device did not reappear"
            repeat(10) { attempt ->
                if (cleared || restored) return@repeat
                Thread.sleep(if (attempt == 0) 1000 else 1500)
                var hid: HidDevice? = null
                try {
                    val manager = checkNotNull(manager) { "USB host mode unavailable" }
                    val expected = dac.usb ?: error("Simulated device has no USB connection")
                    val attached = manager.deviceList[expected.deviceName]
                        ?: error("Device has not reappeared yet")
                    check(sameUsbDevice(expected, attached)) { "USB device changed. Scan again." }
                    check(manager.hasPermission(attached)) {
                        "USB permission lost. Reconnect from the Device tab."
                    }
                    check(attached.productName.orEmpty() == dac.product) {
                        "USB device changed. Scan again."
                    }
                    val session = Connection(dac, ++nextId)
                    main.post {
                        if (!cleared) {
                            current = session
                            session.status = "Reconnecting…"
                        }
                    }
                    val connection = checkNotNull(manager.openDevice(attached)) {
                        "Cannot open USB device"
                    }
                    hid = openHid(session, attached, connection)
                    hid.startReading().checked()
                    session.opened = true
                    val reading = core.transact(dac, session.port(), null, -1)
                    main.post {
                        if (!cleared && current === session) {
                            session.edited = reading.bands
                            session.reading = reading
                            session.status = successStatus
                        }
                    }
                    AppStores.log("info", "usb", "Reconnected ${dac.name} after restart")
                    restored = true
                } catch (e: Exception) {
                    lastError = e.message ?: "reconnect failed"
                    runCatching { hid?.closeConnection() }
                    main.post { if (current?.dac === dac) current = null }
                }
            }
            if (!restored && !cleared) {
                main.post {
                    notice = "The DAC restarted but did not reconnect ($lastError). " +
                        "Reconnect it from the Device tab."
                    scan()
                }
            }
        }
    }

    fun disconnect(message: String = "") {
        val session = current ?: return
        session.cancelled = true
        current = null
        notice = message
        emitConnectionNotice(connected = false, name = session.dac.name, isError = message.isNotEmpty())
        AppStores.log("info", "usb", "Disconnected ${session.dac.name}: $message")
        worker.execute { session.hid?.closeConnection() }
        scan()
    }

    override fun onCleared() {
        cleared = true
        app.unregisterReceiver(receiver)
        disconnect()
        worker.shutdown()
    }
}
