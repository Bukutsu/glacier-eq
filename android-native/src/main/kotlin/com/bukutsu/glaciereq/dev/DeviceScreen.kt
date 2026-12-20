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
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.outlined.Usb
import androidx.compose.material.icons.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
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
internal fun DeviceScreen(usb: UsbModel, bottomInset: androidx.compose.ui.unit.Dp = 0.dp, resetCounter: Int = 0, onOpenCatalog: () -> Unit = {}) {
    val session = usb.current
    val deviceScroll = rememberSaveable(saver = ScrollState.Saver) { ScrollState(0) }
    LaunchedEffect(resetCounter) { if (resetCounter > 0) deviceScroll.animateScrollTo(0) }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier.widthIn(max = 640.dp).fillMaxSize().verticalScroll(deviceScroll)
                .padding(vertical = 8.dp).padding(bottom = bottomInset),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (session == null) {
                DisconnectedDevices(usb, onOpenCatalog)
            } else {
                ConnectedDevice(usb, session)
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
private fun DisconnectedDevices(usb: UsbModel, onOpenCatalog: () -> Unit = {}) {
    var scanAttempted by remember { mutableStateOf(false) }
    var modelCount by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(Unit) {
        val result = withContext(Dispatchers.IO) {
            runCatching { AppStores.core.catalogDevices() }
        }
        result.onSuccess { modelCount = it.size }
    }
    val transparent = ListItemDefaults.colors(containerColor = Color.Transparent)
    val anyConnect = usb.devices.any { it.hardwareEq }

    Surface(
        color = MaterialTheme.colorScheme.surfaceContainer,
        shape = MaterialTheme.shapes.large,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        Column(Modifier.padding(16.dp)) {
            Row(verticalAlignment = Alignment.Top) {
                Icon(Icons.Outlined.Usb, contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 2.dp).size(24.dp))
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(appString(R.string.no_dac_connected), style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold)
                    Text(appString(R.string.plug_in_a_supported_usb_dac_glacier_scans_when_y),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (usb.notice.isNotEmpty()) {
                Text(usb.notice, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 8.dp).semantics { liveRegion = LiveRegionMode.Polite })
            }
            if (scanAttempted && usb.devices.isEmpty()) {
                Text(
                    "Close other apps using the DAC, and check USB host mode in system settings.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
            Row(
                Modifier.fillMaxWidth().padding(top = 8.dp),
                horizontalArrangement = Arrangement.End,
            ) {
                if (anyConnect) {
                    TextButton(onClick = { scanAttempted = true; usb.scan() }) { Text(appString(R.string.scan_again)) }
                } else {
                    Button(onClick = { scanAttempted = true; usb.scan() },
                        modifier = Modifier.heightIn(min = 48.dp)) { Text(appString(R.string.scan_again)) }
                }
            }
        }
    }

    if (usb.devices.isNotEmpty()) {
        SectionTitle("Found")
        usb.devices.forEach { dac ->
            ListItem(
                headlineContent = { Text(dac.name, maxLines = 1) },
                supportingContent = {
                    Text(
                        "USB ${dac.vid.toString(16).uppercase().padStart(4, '0')}:${dac.pid.toString(16).uppercase().padStart(4, '0')}" +
                            if (dac.hardwareEq) " · ${dac.numBands} EQ bands" else " · No hardware EQ",
                        maxLines = 1,
                    )
                },
                trailingContent = {
                    Button(onClick = { usb.connect(dac) },
                        modifier = Modifier.heightIn(min = 48.dp)) { Text(appString(R.string.connect)) }
                },
                colors = transparent,
            )
        }
    }

    SectionTitle("Without hardware")
    ListItem(
        headlineContent = { Text(appString(R.string.simulated_trn_black_pearl)) },
        supportingContent = { Text(appString(R.string.try_reading_editing_and_saving_no_usb_commands_a)) },
        trailingContent = {
            TextButton(onClick = { usb.connectSimulated() },
                modifier = Modifier.heightIn(min = 48.dp)) { Text(appString(R.string.try_demo)) }
        },
        colors = transparent,
    )

    ListItem(
        headlineContent = { Text(appString(R.string.supported_devices)) },
        supportingContent = {
            Text(modelCount?.let { "$it models" } ?: "Browse every supported DAC")
        },
        colors = transparent,
        modifier = Modifier.clickable { onOpenCatalog() },
    )
}

@Composable
private fun ConnectedDevice(usb: UsbModel, session: Connection) {
    val semanticsContext = LocalContext.current
    val dac = session.dac
    var resetEqConfirm by remember { mutableStateOf(false) }
    var resetEqSlot by remember { mutableIntStateOfCompat(-1) }
    var resetControlsConfirm by remember { mutableStateOf(false) }
    var factoryConfirm by remember { mutableStateOf(false) }
    var showDetails by remember { mutableStateOf(false) }
    var controlsRefresh by remember(session.id) { mutableIntStateOfCompat(0) }
    var firmware by remember(session.id) { mutableStateOf("") }
    val transparent = ListItemDefaults.colors(containerColor = Color.Transparent)

    ListItem(
        headlineContent = {
            Text(if (dac.simulated) "Simulated, no USB commands are sent" else "Connected over USB")
        },
        supportingContent = {
            Text(buildString {
                append("${dac.numBands} bands · ${(dac.sampleRate / 1000).toInt()} kHz")
                if (firmware.isNotEmpty()) append(" · firmware $firmware")
            })
        },
        trailingContent = {
            TextButton(onClick = { usb.disconnect() }, enabled = !session.writing,
                modifier = Modifier.heightIn(min = 48.dp)) { Text(appString(R.string.disconnect)) }
        },
        colors = transparent,
    )
    if (session.controlMessage.isNotEmpty()) {
        Text(session.controlMessage, style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 16.dp)
                .semantics { liveRegion = LiveRegionMode.Polite })
    }
    if (session.writing) {
        LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp))
    }

    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { SectionTitle("Sound controls") }
        if (!dac.simulated) {
            IconButton(onClick = { controlsRefresh++ }, enabled = !session.writing,
                modifier = Modifier.semantics { contentDescription = resString(semanticsContext, R.string.sem_refresh_device_settings) }) {
                Icon(Icons.Filled.Refresh, contentDescription = null)
            }
        }
    }
    Text(
        if (dac.simulated) "Simulated controls are mocked locally; nothing is sent to a DAC."
        else "Changes apply to the DAC immediately.",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 16.dp),
    )
    Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
        DeviceControlsSection(usb, session, refreshSignal = controlsRefresh) { firmware = it }
    }

    ListItem(
        headlineContent = { Text(appString(R.string.device_details)) },
        supportingContent = { Text(appString(R.string.specifications_eq_limits_usb)) },
        colors = transparent,
        modifier = Modifier.clickable(onClickLabel = appString(R.string.device_details)) { showDetails = true },
    )

    SectionTitle("Maintenance")
    ListItem(
        headlineContent = { Text(appString(R.string.reset_device_eq)) },
        supportingContent = {
            Text(appString(R.string.resets_all_eq_bands_on_the_dac_to_0_db) +
                if (dac.slots.isNotEmpty()) " in the chosen bank" else "")
        },
        colors = transparent,
        modifier = Modifier.clickable(enabled = !session.writing) { resetEqConfirm = true },
    )
    ListItem(
        headlineContent = { Text(appString(R.string.reset_device_controls)) },
        supportingContent = {
            Text(appString(R.string.resets_filter_mode_amplifier_mode_gain_and_balan) +
                if (dac.simulated) ". Unavailable for the simulated DAC." else "")
        },
        colors = transparent,
        modifier = Modifier.clickable(
            enabled = !session.writing && !dac.simulated &&
                (dac.controls == "walkplay" || dac.controls == "cayin"),
        ) { resetControlsConfirm = true },
    )
    ListItem(
        headlineContent = {
            Text(appString(R.string.factory_reset), color = MaterialTheme.colorScheme.error)
        },
        supportingContent = {
            Text(appString(R.string.restores_the_dac_to_its_factory_defaults_this_re) +
                if (dac.simulated) " Unavailable for the simulated DAC." else "")
        },
        colors = transparent,
        modifier = Modifier.clickable(enabled = !session.writing && !dac.simulated) {
            factoryConfirm = true
        },
    )

    if (showDetails) {
        DeviceDetailsSheet(dac.name, dacDetailSections(dac)) { showDetails = false }
    }
    if (resetEqConfirm) {
        AlertDialog(
            onDismissRequest = { resetEqConfirm = false },
            title = { Text(appString(R.string.reset_device_eq_2)) },
            text = {
                Column {
                    Text("Resets all EQ bands on ${dac.name} to 0 dB" +
                        if (dac.restart) ". The DAC restarts during the reset." else ".")
                    if (dac.slots.isNotEmpty()) {
                        Spacer(Modifier.height(8.dp))
                        Text(appString(R.string.bank_to_reset), fontWeight = FontWeight.Bold)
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
                ) { Text(appString(R.string.reset_eq_2)) }
            },
            dismissButton = { TextButton(onClick = { resetEqConfirm = false }) { Text(appString(R.string.cancel)) } },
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
            confirmColor = MaterialTheme.colorScheme.error,
        )
    }
}

private fun dacDetailSections(dac: Dac): List<Pair<String, List<Pair<String, String>>>> {
    val sections = mutableListOf<Pair<String, List<Pair<String, String>>>>()
    val specRows = dac.spec?.let { spec ->
        listOf(
            "chip" to "Chip", "outputs" to "Outputs", "maxPower" to "Output power",
            "decoding" to "Decoding", "snr" to "SNR", "thd" to "THD",
        ).mapNotNull { (key, label) ->
            spec.optString(key).takeIf { it.isNotBlank() }?.let { label to it }
        }
    }.orEmpty()
    sections += "Specifications" to specRows.ifEmpty { listOf("Published specifications" to "None for this model") }
    val limits = mutableListOf(
        "Hardware EQ" to if (dac.hardwareEq) "Yes" else "None",
        "EQ bands" to "${dac.numBands}",
        "Band gain" to "${Parameter.Gain.format(dac.gain.first)} to ${Parameter.Gain.format(dac.gain.last)} dB",
        "Frequency" to "${dac.frequency.first}–${dac.frequency.last} Hz",
        "Q" to "${Parameter.Quality.format(dac.quality.first)}–${Parameter.Quality.format(dac.quality.last)}",
        "DSP sample rate" to "${(dac.sampleRate / 1000).toInt()} kHz",
        "Filter types" to dac.filterTypes.joinToString { filterTypeLabel(filterTypeCode(it)) },
        "Per-band enable" to if (dac.perBand) "Yes" else "No (0 dB = disabled)",
        "RAM apply" to if (dac.supportsRamApply) "Yes" else "No",
        "Restart on save" to if (dac.restart) "Yes — reconnect after saving" else "No",
    )
    sections += "EQ limits" to limits
    sections += "USB" to if (!dac.simulated) {
        listOf(
            "USB ID" to "${dac.vid.toString(16).uppercase().padStart(4, '0')}:${dac.pid.toString(16).uppercase().padStart(4, '0')}",
            "Product" to dac.product.ifBlank { "Not reported" },
            "Manufacturer" to (dac.manufacturer ?: "Not reported"),
        )
    } else {
        listOf("Connection" to "Simulated (no USB commands are sent)")
    }
    return sections
}
