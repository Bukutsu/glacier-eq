package com.bukutsu.glaciereq.dev

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

@Composable
internal fun DeviceScreen(usb: UsbModel, bottomInset: androidx.compose.ui.unit.Dp = 0.dp, resetCounter: Int = 0) {
    val session = usb.current
    val deviceScroll = rememberSaveable(saver = ScrollState.Saver) { ScrollState(0) }
    LaunchedEffect(resetCounter) { if (resetCounter > 0) deviceScroll.animateScrollTo(0) }
    Column(
        Modifier.widthIn(max = 640.dp).fillMaxWidth().verticalScroll(deviceScroll)
            .padding(horizontal = 16.dp, vertical = 8.dp).padding(bottom = bottomInset),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (session == null) {
            DisconnectedDevices(usb)
        } else {
            ConnectedDevice(usb, session)
        }
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun DisconnectedDevices(usb: UsbModel) {
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var catalog by remember { mutableStateOf(emptyList<CatalogDevice>()) }
    var catalogError by remember { mutableStateOf("") }
    var catalogDetail by remember { mutableStateOf<CatalogDevice?>(null) }
    var showCatalog by rememberSaveable { mutableStateOf(false) }
    var scanAttempted by remember { mutableStateOf(false) }
    BackHandler(enabled = showCatalog) { showCatalog = false }

    LaunchedEffect(Unit) {
        val result = withContext(Dispatchers.IO) {
            runCatching { AppStores.core.catalogDevices() }
        }
        result.onSuccess { catalog = it }
            .onFailure { catalogError = "Could not load the device list: ${it.message}" }
    }

    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text("No DAC connected", style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold)
            Text("Connect and power on a supported USB DAC, then scan.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Button(onClick = { scanAttempted = true; usb.scan() }, modifier = Modifier.heightIn(min = 48.dp)) {
            Text("Scan USB devices")
        }
    }
    if (usb.notice.isNotEmpty()) {
        Text(usb.notice, Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }

    if (scanAttempted && usb.devices.isEmpty()) {
        Text(
            "Close other apps using the DAC, and check USB host mode in system settings.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    usb.devices.forEach { dac ->
        Row(
            Modifier.fillMaxWidth().padding(vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(dac.name, style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold, maxLines = 1)
                Text(
                    "USB ${dac.vid.toString(16).uppercase().padStart(4, '0')}:${dac.pid.toString(16).uppercase().padStart(4, '0')}" +
                        if (dac.hardwareEq) " · ${dac.numBands} EQ bands" else " · no hardware EQ",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (dac.hardwareEq) {
                Button(onClick = { usb.connect(dac) }, modifier = Modifier.heightIn(min = 48.dp)) {
                    Text("Connect")
                }
            }
        }
        HorizontalDivider()
    }

    Row(
        Modifier.fillMaxWidth().padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("Simulated TRN Black Pearl", style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold)
            Text("Try read, edit and save without hardware. No USB commands are sent.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        OutlinedButton(onClick = { usb.connectSimulated() }, modifier = Modifier.heightIn(min = 48.dp)) {
            Text("Try demo")
        }
    }
    HorizontalDivider(Modifier.padding(bottom = 8.dp))

    if (showCatalog) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { showCatalog = false },
                modifier = Modifier.semantics { contentDescription = "Back" }) {
                Icon(Icons.Filled.ArrowBack, contentDescription = null)
            }
            Text("Supported devices", style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold)
        }
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            label = { Text("Search devices") },
            placeholder = { Text("Model, family, chip, or USB ID") },
            leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Search devices" },
        )
        if (catalogError.isNotEmpty()) Text(catalogError, color = MaterialTheme.colorScheme.error)
        val shown = catalog.filter { device ->
            query.isBlank() ||
                device.name.contains(query, ignoreCase = true) ||
                device.family.contains(query, ignoreCase = true) ||
                device.spec?.optString("chip")?.contains(query, ignoreCase = true) == true ||
                "${device.vid.toString(16)}:${device.pid?.toString(16) ?: ""}".contains(query.replace(":", ""), ignoreCase = true)
        }
        Text("${shown.size} of ${catalog.size} models", style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        shown.take(120).forEach { device ->
            val eqText = if (device.hardwareEq) "${device.numBands} EQ bands" else "Sound controls only"
            val pidText = device.pid?.let { it.toString(16).uppercase().padStart(4, '0') } ?: "(any PID)"
            Column {
                Row(
                    Modifier.fillMaxWidth().clickable { catalogDetail = device }
                        .semantics { contentDescription = "Details for ${device.name}" }
                        .padding(vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(device.name, style = MaterialTheme.typography.titleSmall, maxLines = 1)
                        Text(
                            "${device.vid.toString(16).uppercase().padStart(4, '0')}:$pidText · $eqText · ${device.status.ifBlank { "Registered" }}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                        )
                    }
                    Icon(
                        Icons.Filled.KeyboardArrowRight,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                HorizontalDivider()
            }
        }
    } else {
        Row(
            Modifier.fillMaxWidth().clickable { showCatalog = true }
                .semantics { contentDescription = "Open supported devices" }
                .padding(vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("Supported devices", style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold)
                Text(
                    "${catalog.size} models · EQ support and sound controls listed separately",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Icon(
                Icons.Filled.KeyboardArrowRight,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        HorizontalDivider()
    }

    catalogDetail?.let { device ->
        AlertDialog(
            onDismissRequest = { catalogDetail = null },
            title = { Text(device.name) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    InfoRow("USB ID", "${device.vid.toString(16).uppercase().padStart(4, '0')}:${device.pid?.toString(16)?.uppercase()?.padStart(4, '0') ?: "(any PID)"}")
                    InfoRow("Family", device.family.ifBlank { "—" })
                    InfoRow("Test status", device.status.ifBlank { "Registered" })
                    InfoRow("Hardware EQ", if (device.hardwareEq) "${device.numBands} bands" else "None")
                    InfoRow("Sound controls", device.controls ?: "None")
                    device.spec?.let { spec ->
                        spec.optString("chip").takeIf { it.isNotBlank() }?.let { InfoRow("Chip", it) }
                        spec.optString("outputs").takeIf { it.isNotBlank() }?.let { InfoRow("Outputs", it) }
                        spec.optString("maxPower").takeIf { it.isNotBlank() }?.let { InfoRow("Output power", it) }
                        spec.optString("decoding").takeIf { it.isNotBlank() }?.let { InfoRow("Decoding", it) }
                    }
                    if (device.usbProductNames.isNotEmpty()) {
                        Text("USB name match: ${device.usbProductNames.joinToString()}")
                    }
                }
            },
            confirmButton = { TextButton(onClick = { catalogDetail = null }) { Text("Close") } },
        )
    }
}

@Composable
private fun ConnectedDevice(usb: UsbModel, session: Connection) {
    val dac = session.dac
    var section by rememberSaveable(session.id) { mutableStateOf("Overview") }
    var resetEqConfirm by remember { mutableStateOf(false) }
    var resetEqSlot by remember { mutableIntStateOfCompat(-1) }
    var resetControlsConfirm by remember { mutableStateOf(false) }
    var factoryConfirm by remember { mutableStateOf(false) }

    Row(
        Modifier.fillMaxWidth().padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "${dac.numBands} bands · ${(dac.sampleRate / 1000).toInt()} kHz",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f),
        )
        TextButton(onClick = { usb.disconnect() }, enabled = !session.writing,
            modifier = Modifier.heightIn(min = 48.dp)) { Text("Disconnect") }
    }
    SecondaryTabRow(selectedTabIndex = listOf("Overview", "Controls", "Maintenance").indexOf(section)) {
        Tab(selected = section == "Overview", onClick = { section = "Overview" }, text = { Text("Overview") })
        Tab(selected = section == "Controls", onClick = { section = "Controls" }, text = { Text("Controls") })
        Tab(selected = section == "Maintenance", onClick = { section = "Maintenance" }, text = { Text("Maintenance") })
    }
    if (session.controlMessage.isNotEmpty()) {
        Text(session.controlMessage, Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }

    when (section) {
        "Overview" -> {
            SectionTitle("Specifications")
            val spec = dac.spec
            if (spec != null) {
                listOf("chip" to "Chip", "outputs" to "Outputs", "maxPower" to "Output power",
                    "decoding" to "Decoding", "snr" to "SNR", "thd" to "THD")
                    .forEach { (key, label) ->
                        spec.optString(key).takeIf { it.isNotBlank() }?.let { InfoRow(label, it) }
                    }
            } else {
                Text("No published specifications for this model.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            SectionTitle("EQ limits")
            InfoRow("Hardware EQ", if (dac.hardwareEq) "Yes" else "None")
            InfoRow("EQ bands", "${dac.numBands}")
            InfoRow("Band gain", "${Parameter.Gain.format(dac.gain.first)} to ${Parameter.Gain.format(dac.gain.last)} dB")
            InfoRow("Frequency", "${dac.frequency.first}–${dac.frequency.last} Hz")
            InfoRow("Q", "${Parameter.Quality.format(dac.quality.first)}–${Parameter.Quality.format(dac.quality.last)}")
            InfoRow("DSP sample rate", "${(dac.sampleRate / 1000).toInt()} kHz")
            InfoRow("Filter types", dac.filterTypes.joinToString { filterTypeLabel(filterTypeCode(it)) })
            InfoRow("Per-band enable", if (dac.perBand) "Yes" else "No (0 dB = disabled)")
            InfoRow("RAM apply", if (dac.supportsRamApply) "Yes" else "No")
            InfoRow("Restart on save", if (dac.restart) "Yes — reconnect after saving" else "No")
            if (!dac.simulated) {
                SectionTitle("USB")
                InfoRow("USB ID", "${dac.vid.toString(16).uppercase().padStart(4, '0')}:${dac.pid.toString(16).uppercase().padStart(4, '0')}")
                InfoRow("Product", dac.product.ifBlank { "Not reported" })
                InfoRow("Manufacturer", dac.manufacturer ?: "Not reported")
            } else {
                Text("Simulated device: specifications come from the Black Pearl registry entry.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        "Controls" -> {
            SectionTitle("Sound controls")
            if (dac.simulated) {
                Text("Simulation supports EQ read/write only. Sound controls need a real DAC.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            } else {
                DeviceControlsSection(usb, session)
            }
        }
        "Maintenance" -> {
            SectionTitle("Reset & maintenance")
            Row(
                Modifier.fillMaxWidth().padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Reset device EQ", style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold)
                    Text("Resets all EQ bands on the DAC to 0 dB" +
                        if (dac.slots.isNotEmpty()) " in the chosen bank" else "",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                OutlinedButton(onClick = { resetEqConfirm = true }, enabled = !session.writing,
                    modifier = Modifier.heightIn(min = 48.dp)) { Text("Reset EQ") }
            }
            HorizontalDivider()
            Row(
                Modifier.fillMaxWidth().padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Reset device controls", style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold)
                    Text("Resets filter mode, amplifier mode, gain and balance to defaults" +
                        if (dac.simulated) ". Unavailable for the simulated DAC." else "",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                OutlinedButton(
                    onClick = { resetControlsConfirm = true },
                    enabled = !session.writing && !dac.simulated && (dac.controls == "walkplay" || dac.controls == "cayin"),
                    modifier = Modifier.heightIn(min = 48.dp),
                ) { Text("Reset controls") }
            }
            HorizontalDivider()
            Row(
                Modifier.fillMaxWidth().padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Factory reset", style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold)
                    Text("Restores the DAC to its factory defaults. This replaces the saved EQ." +
                        if (dac.simulated) " Unavailable for the simulated DAC." else "",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                OutlinedButton(
                    onClick = { factoryConfirm = true },
                    enabled = !session.writing && !dac.simulated,
                    colors = ButtonDefaults.outlinedButtonColors(
                        contentColor = MaterialTheme.colorScheme.error,
                    ),
                    modifier = Modifier.heightIn(min = 48.dp),
                ) { Text("Factory reset") }
            }
            HorizontalDivider()
            Row(
                Modifier.fillMaxWidth().padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Disconnect DAC", style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold)
                    Text("End this session. Your saved EQ stays on the DAC.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                OutlinedButton(onClick = { usb.disconnect() }, enabled = !session.writing,
                    modifier = Modifier.heightIn(min = 48.dp)) { Text("Disconnect") }
            }
        }
    }

    if (resetEqConfirm) {
        AlertDialog(
            onDismissRequest = { resetEqConfirm = false },
            title = { Text("Reset device EQ?") },
            text = {
                Column {
                    Text("Resets all EQ bands on ${dac.name} to 0 dB" +
                        if (dac.restart) ". The DAC restarts during the reset." else ".")
                    if (dac.slots.isNotEmpty()) {
                        Spacer(Modifier.height(8.dp))
                        Text("Bank to reset:", fontWeight = FontWeight.Bold)
                        dac.slots.forEach { id ->
                            val label = if (dac.controls == "melody") when (id) {
                                160 -> "User 1"; 161 -> "User 2"; 162 -> "User 3"; else -> "Bank $id"
                            } else "Bank $id"
                            Row(
                                Modifier.fillMaxWidth()
                                    .selectable(selected = resetEqSlot == id, role = Role.RadioButton) {
                                        resetEqSlot = id
                                    }
                                    .padding(vertical = 4.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                RadioButton(selected = resetEqSlot == id, onClick = null)
                                Text(label)
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = dac.slots.isEmpty() || resetEqSlot in dac.slots,
                    onClick = {
                        resetEqConfirm = false
                        usb.resetEq(session, resetEqSlot)
                    },
                ) { Text("Reset EQ") }
            },
            dismissButton = { TextButton(onClick = { resetEqConfirm = false }) { Text("Cancel") } },
        )
    }
    if (resetControlsConfirm) {
        ConfirmDialog(
            title = "Reset hardware controls?",
            body = "Reset filter mode, amplifier mode, gain, balance, and microphone volume to defaults?",
            confirmLabel = "Reset controls",
            onDismiss = { resetControlsConfirm = false },
            onConfirm = {
                resetControlsConfirm = false
                usb.resetControls(session) { }
            },
        )
    }
    if (factoryConfirm) {
        ConfirmDialog(
            title = "Factory reset DAC?",
            body = "Restore the DAC's EQ and hardware controls to defaults?",
            confirmLabel = "Factory reset",
            onDismiss = { factoryConfirm = false },
            onConfirm = {
                factoryConfirm = false
                usb.factoryReset(session)
            },
        )
    }
}
