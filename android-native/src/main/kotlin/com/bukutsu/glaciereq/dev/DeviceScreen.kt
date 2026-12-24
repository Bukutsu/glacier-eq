package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.json.JSONObject

@Composable
internal fun DeviceScreen(usb: UsbModel, resetCounter: Int = 0, onOpenCatalog: () -> Unit = {}) {
    val session = usb.current
    val scroll = rememberSaveable(saver = ScrollState.Saver) { ScrollState(0) }
    LaunchedEffect(resetCounter) { if (resetCounter > 0) scroll.animateScrollTo(0) }
    ReadingColumn(Modifier.fillMaxSize().verticalScroll(scroll)) {
        if (session == null) DisconnectedDevices(usb, onOpenCatalog) else ConnectedDevice(usb, session)
    }
}

@Composable
private fun DisconnectedDevices(usb: UsbModel, onOpenCatalog: () -> Unit) {
    var scanAttempted by remember { mutableStateOf(false) }
    EmptyState(
        "usb", appString(R.string.no_dac_connected), Modifier.padding(top = 40.dp, bottom = 16.dp),
        body = appString(R.string.plug_in_a_supported_usb_dac_glacier_scans_when_y),
    ) {
        if (usb.notice.isNotEmpty()) Note(usb.notice)
        if (scanAttempted && usb.devices.isEmpty()) {
            Note("Close other apps using the DAC, and check USB host mode in system settings.")
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // Once a DAC is found, connecting to it is the next step.
            val scan = { scanAttempted = true; usb.scan() }
            if (usb.devices.any { it.hardwareEq }) {
                SecondaryButton(onClick = scan) { Text(appString(R.string.scan_again)) }
            } else {
                PrimaryButton(onClick = scan) { Text(appString(R.string.scan_again)) }
            }
            GhostButton(onClick = { usb.connectSimulated() }) { Text(appString(R.string.try_demo)) }
        }
    }
    if (usb.devices.isNotEmpty()) {
        AppCard {
            usb.devices.forEach { dac ->
                SettingRow(
                    dac.name, note = if (dac.hardwareEq) "${dac.numBands} EQ bands" else "No hardware EQ",
                ) {
                    PrimaryButton(onClick = { usb.connect(dac) }) { Text(appString(R.string.connect)) }
                }
            }
        }
    }
    AppCard { LinkRow(appString(R.string.supported_devices), onClick = onOpenCatalog) }
}

@Composable
private fun Note(text: String) {
    Text(
        text, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun ConnectedDevice(usb: UsbModel, session: Connection) {
    val dac = session.dac
    var section by rememberSaveable { mutableIntStateOf(0) }
    var resetEqConfirm by remember { mutableStateOf(false) }
    var resetEqSlot by remember { mutableIntStateOfCompat(-1) }
    var resetControlsConfirm by remember { mutableStateOf(false) }
    var factoryConfirm by remember { mutableStateOf(false) }
    var controlsRefresh by remember(session.id) { mutableIntStateOfCompat(0) }
    var firmware by remember(session.id) { mutableStateOf("") }
    LaunchedEffect(session.id, session.opened) {
        if (session.opened && !dac.simulated && (dac.controls == "walkplay" || dac.controls == "melody")) {
            usb.executeControl(session, JSONObject().put("command", "get_firmware_version")) {
                firmware = outcomeString(it)
            }
        }
    }

    Row(Modifier.heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                dac.name, Modifier.weight(1f, fill = false), style = MaterialTheme.typography.headlineLarge,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            if (dac.simulated) Badge(appString(R.string.simulation))
        }
        GhostButton(onClick = { usb.disconnect() }, enabled = !session.writing) { Text(appString(R.string.disconnect)) }
    }
    if (session.controlMessage.isNotEmpty()) Note(session.controlMessage)
    if (session.writing) LinearProgressIndicator(Modifier.fillMaxWidth())

    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) {
            PageTabs(
                listOf(R.string.tab_overview, R.string.tab_controls, R.string.tab_maintenance).map { appString(it) },
                section, { section = it },
            )
        }
        if (section == 1 && !dac.simulated) {
            AppIconButton(
                "rotate-cw", appString(R.string.sem_refresh_device_settings), { controlsRefresh++ },
                enabled = !session.writing,
            )
        }
    }
    when (section) {
        0 -> dacDetailSections(dac, firmware).forEach { (title, rows) ->
            Heading(title, Modifier.padding(start = 4.dp, top = 4.dp))
            Facts(rows)
        }
        1 -> DeviceControlsSection(usb, session, refreshSignal = controlsRefresh)
        else -> AppCard {
            SettingRow(appString(R.string.reset_device_eq), help = appString(R.string.resets_all_eq_bands_on_the_dac_to_0_db)) {
                SecondaryButton(onClick = { resetEqConfirm = true }, enabled = !session.writing) {
                    Text(appString(R.string.reset_eq_2))
                }
            }
            if (dac.controls == "walkplay" || dac.controls == "cayin") {
                SettingRow(
                    appString(R.string.reset_device_controls),
                    help = appString(R.string.resets_filter_mode_amplifier_mode_gain_and_balan),
                ) {
                    SecondaryButton(
                        onClick = { resetControlsConfirm = true }, enabled = !session.writing && !dac.simulated,
                    ) { Text(appString(R.string.reset_action)) }
                }
            }
            SettingRow(
                appString(R.string.factory_reset), help = appString(R.string.restores_the_dac_to_its_factory_defaults_this_re),
            ) {
                DangerButton(onClick = { factoryConfirm = true }, enabled = !session.writing && !dac.simulated) {
                    Text(appString(R.string.reset_action))
                }
            }
        }
    }

    if (resetEqConfirm) {
        AppDialog(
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
                PrimaryButton(
                    enabled = dac.slots.isEmpty() || resetEqSlot in dac.slots,
                    onClick = {
                        resetEqConfirm = false
                        usb.resetEq(session, resetEqSlot)
                    },
                ) { Text(appString(R.string.reset_eq_2)) }
            },
            dismissButton = { SecondaryButton(onClick = { resetEqConfirm = false }) { Text(appString(R.string.cancel)) } },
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
            danger = true,
        )
    }
}

private fun dacDetailSections(dac: Dac, firmware: String): List<Pair<String, List<Pair<String, String>>>> {
    val sections = mutableListOf<Pair<String, List<Pair<String, String>>>>()
    val specRows = dac.spec?.let { spec ->
        listOf(
            "chip" to "Chip", "outputs" to "Outputs", "maxPower" to "Output power",
            "decoding" to "Decoding", "snr" to "SNR", "thd" to "THD",
        ).mapNotNull { (key, label) ->
            spec.optString(key).takeIf { it.isNotBlank() }?.let { label to it }
        }
    }.orEmpty()
    if (specRows.isNotEmpty()) sections += "Specifications" to specRows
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
        ) + if (firmware.isEmpty()) emptyList() else listOf("Firmware" to firmware)
    } else {
        listOf("Connection" to "Simulated, no USB commands are sent")
    }
    return sections
}
