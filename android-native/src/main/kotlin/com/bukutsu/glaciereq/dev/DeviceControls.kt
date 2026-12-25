package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import org.json.JSONObject

internal fun outcomeString(outcome: String): String {
    if (outcome == "null") return ""
    return runCatching { JSONObject("{\"v\":" + outcome + "}").optString("v") }
        .getOrElse { outcome.trim('"') }
}

private fun outcomeInt(outcome: String): Int? = outcome.trim().toIntOrNull()

@Composable
private fun PresetSlider(
    label: String, value: Float, range: ClosedFloatingPointRange<Float>, steps: Int = 0,
    valueText: (Float) -> String, enabled: Boolean, onCommit: (Float) -> Unit,
) {
    var local by remember(value) { mutableFloatStateOf(value) }
    var dragging by remember { mutableStateOf(false) }
    val shownText = valueText(if (dragging) local else value)
    Column(Modifier.padding(top = 14.dp, bottom = 4.dp)) {
        Row {
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.labelLarge)
            Text(shownText, style = MaterialTheme.typography.bodyMedium.tabular)
        }
        AppSlider(
            value = local,
            onValueChange = { local = it; dragging = true },
            onValueChangeFinished = { dragging = false; onCommit(local) },
            modifier = Modifier.semantics {
                contentDescription = label
                stateDescription = shownText
            },
            valueRange = range,
            steps = steps,
            enabled = enabled,
        )
    }
}

/**
 * Mocked Walkplay sound controls for the simulated DAC: same controls as the
 * hardware branch, but backed by local state only. No reads or writes are
 * sent anywhere; this exists so demo builds can show the full Device page.
 */
@Composable
private fun SimulatedControls(session: Connection) {
    var filterMode by remember(session.id) { mutableStateOf("FAST-LL") }
    var classAb by remember(session.id) { mutableStateOf(false) }
    var highGain by remember(session.id) { mutableStateOf(false) }
    var balance by remember(session.id) { mutableIntStateOfCompat(0) }
    var mic by remember(session.id) { mutableIntStateOfCompat(0) }
    val filterModes = listOf("FAST-LL", "FAST-PC", "Slow-LL", "Slow-PC", "NON-OS")
    val filterLabels = listOf(
        "Fast roll-off, low latency", "Fast roll-off, phase compensated",
        "Slow roll-off, low latency", "Slow roll-off, phase compensated", "Non-oversampling",
    )
    AppCard {
        ChoiceRow(
            "Reconstruction filter", filterLabels,
            filterModes.indexOf(filterMode).coerceAtLeast(0),
        ) { filterMode = filterModes[it] }
        FilterModeVisual(filterMode)
        ChoiceRow("Amplifier", listOf("Class H", "Class AB"), if (classAb) 1 else 0) {
            classAb = it == 1
        }
        ChoiceRow("Gain", listOf("Low", "High"), if (highGain) 1 else 0) {
            highGain = it == 1
        }
        PresetSlider(
            label = "Channel balance",
            value = balance.toFloat(),
            range = -10f..10f,
            steps = 19,
            valueText = { v -> when {
                v.toInt() == 0 -> "Center (0)"
                v > 0 -> "Right +" + v.toInt()
                else -> "Left +" + (-v).toInt()
            } },
            enabled = true,
        ) { balance = it.toInt() }
        PresetSlider(
            label = "Microphone sidetone",
            value = mic.toFloat(),
            range = -15f..15f,
            steps = 29,
            valueText = { v -> v.toInt().toString() + " dB" },
            enabled = true,
        ) { mic = it.toInt() }
    }
}

@Composable
internal fun DeviceControlsSection(
    usb: UsbModel, session: Connection,
    refreshSignal: Int = 0,
) {
    val dac = session.dac
    var utility by remember(session.id) { mutableStateOf<JSONObject?>(null) }
    var melodyNames by remember(session.id) { mutableStateOf(emptyMap<Int, String>()) }
    var ja11Values by remember(session.id) { mutableStateOf(emptyMap<String, Int>()) }
    var cayinValues by remember(session.id) { mutableStateOf(emptyMap<String, Int>()) }
    var dawnState by remember(session.id) { mutableStateOf<JSONObject?>(null) }

    fun refreshUtility() {
        usb.executeControl(session, JSONObject().put("command", "get_dac_utility_state")) { outcome ->
            runCatching { utility = JSONObject(outcome) }
        }
    }

    fun refreshMelodyNames() {
        for (slot in listOf(160, 161, 162)) {
            usb.executeControl(
                session,
                JSONObject().put("command", "melody_name").put("slot", slot).put("name", JSONObject.NULL),
            ) { outcome ->
                melodyNames = melodyNames + (slot to outcomeString(outcome))
            }
        }
    }

    fun refreshJa11() {
        for (control in listOf("volume", "microphone", "uac")) {
            usb.executeControl(
                session,
                JSONObject().put("command", "ja11_control").put("control", control).put("value", JSONObject.NULL),
            ) { outcome ->
                outcomeInt(outcome)?.let { ja11Values = ja11Values + (control to it) }
            }
        }
    }

    fun refreshCayin() {
        for (control in listOf("eq_mode", "volume", "output_mode", "gain", "balance", "filter", "brightness", "auto_off", "theme", "uac")) {
            usb.executeControl(
                session,
                JSONObject().put("command", "cayin_control").put("control", control).put("value", JSONObject.NULL),
            ) { outcome ->
                outcomeInt(outcome)?.let { cayinValues = cayinValues + (control to it) }
            }
        }
    }

    fun refreshDawn() {
        usb.executeControl(session, JSONObject().put("command", "dawn_pro")) { outcome ->
            dawnState = JSONObject(outcome)
        }
    }

    fun refresh() {
        when (dac.controls) {
            "walkplay" -> refreshUtility()
            "melody" -> refreshMelodyNames()
            "ja11" -> refreshJa11()
            "cayin" -> refreshCayin()
            "dawn_pro" -> refreshDawn()
            else -> Unit
        }
    }

    LaunchedEffect(session.id, session.opened) { if (session.opened && !dac.simulated) refresh() }
    LaunchedEffect(refreshSignal) { if (refreshSignal > 0 && !dac.simulated) refresh() }
    if (dac.simulated) {
        SimulatedControls(session)
        return
    }

    AppCard {
        when (dac.controls) {
            "walkplay" -> {
                val state = utility
                if (state == null) {
                    Text(appString(R.string.reading_device_settings), Modifier.padding(vertical = 16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                } else {
                    val filterModes = listOf("FAST-LL", "FAST-PC", "Slow-LL", "Slow-PC", "NON-OS")
                    val filterLabels = listOf(
                        "Fast roll-off, low latency", "Fast roll-off, phase compensated",
                        "Slow roll-off, low latency", "Slow roll-off, phase compensated", "Non-oversampling",
                    )
                    ChoiceRow("Reconstruction filter", filterLabels, filterModes.indexOf(state.optString("filter_mode")).coerceAtLeast(0)) { index ->
                        usb.executeControl(
                            session,
                            JSONObject().put("command", "set_dac_filter_mode").put("mode", filterModes[index]),
                        ) { outcome -> runCatching { utility = JSONObject(outcome) } }
                    }
                    FilterModeVisual(state.optString("filter_mode"))
                    ChoiceRow("Amplifier", listOf("Class H", "Class AB"), if (state.optBoolean("amp_mode_class_ab")) 1 else 0) { index ->
                        usb.executeControl(
                            session,
                            JSONObject().put("command", "set_dac_work_mode").put("isClassAb", index == 1),
                        ) { outcome -> runCatching { utility = JSONObject(outcome) } }
                    }
                    ChoiceRow("Gain", listOf("Low", "High"), if (state.optBoolean("high_gain_mode")) 1 else 0) { index ->
                        usb.executeControl(
                            session,
                            JSONObject().put("command", "set_dac_output_gain").put("isHighGain", index == 1),
                        ) { outcome -> runCatching { utility = JSONObject(outcome) } }
                    }
                    val balance = state.optInt("channel_balance")
                    PresetSlider(
                        label = "Channel balance",
                        value = balance.toFloat(),
                        range = -10f..10f,
                        steps = 19,
                        valueText = { v -> when {
                            v.toInt() == 0 -> "Center (0)"
                            v > 0 -> "Right +" + v.toInt()
                            else -> "Left +" + (-v).toInt()
                        } },
                        enabled = true,
                    ) { value ->
                        usb.executeControl(
                            session,
                            JSONObject().put("command", "set_dac_balance").put("balance", value.toInt()),
                        ) { outcome -> runCatching { utility = JSONObject(outcome) } }
                    }
                    val mic = state.optInt("mic_volume_db")
                    PresetSlider(
                        label = "Microphone sidetone",
                        value = mic.toFloat(),
                        range = -15f..15f,
                        steps = 29,
                        valueText = { v -> v.toInt().toString() + " dB" },
                        enabled = true,
                    ) { value ->
                        usb.executeControl(
                            session,
                            JSONObject().put("command", "set_mic_volume").put("volumeDb", value.toInt()),
                        ) { outcome -> runCatching { utility = JSONObject(outcome) } }
                    }
                }
            }
            "melody" -> MelodyControls(
                usb = usb, session = session, names = melodyNames,
                onRename = { slot, name ->
                    usb.executeControl(
                        session,
                        JSONObject().put("command", "melody_name").put("slot", slot).put("name", name),
                    ) { outcome -> melodyNames = melodyNames + (slot to outcomeString(outcome)) }
                },
            )
            "ja11" -> Ja11Controls(usb, session, ja11Values) { control, value ->
                usb.executeControl(
                    session,
                    JSONObject().put("command", "ja11_control").put("control", control).put("value", value),
                ) { outcome ->
                    val readback = outcomeInt(outcome)
                    if (readback != null) {
                        ja11Values = ja11Values + (control to readback)
                    } else {
                        // No readback means the change was not verified; the
                        // original reports it instead of showing the wish.
                        session.controlMessage =
                            "Did not verify " + control + " = " + value + ". It may not have applied."
                    }
                }
            }
            "cayin" -> CayinControls(usb, session, cayinValues) { control, value ->
                usb.executeControl(
                    session,
                    JSONObject().put("command", "cayin_control").put("control", control).put("value", value),
                ) { outcome ->
                    outcomeInt(outcome)?.let { cayinValues = cayinValues + (control to it) }
                }
            }
            "dawn_pro" -> {
                val state = dawnState
                if (state == null) {
                    Text(appString(R.string.reading_settings), Modifier.padding(vertical = 16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                } else {
                    fun set(control: String, value: Any) {
                        val command = JSONObject().put("command", "dawn_pro")
                            .put("change", JSONObject().put(control, value))
                        usb.executeControl(session, command) { dawnState = JSONObject(it) }
                    }
                    ChoiceRow(
                        "Reconstruction filter",
                        listOf("Fast, low latency", "Fast, phase compensated", "Slow, low latency",
                            "Slow, phase compensated", "Non-oversampling"),
                        state.optInt("filter"),
                    ) { set("filter", it) }
                    FilterModeVisual(listOf("FAST-LL", "FAST-PC", "Slow-LL", "Slow-PC", "NON-OS")[state.optInt("filter").coerceIn(0, 4)])
                    ChoiceRow("Gain", listOf("Low", "High"), if (state.optBoolean("high_gain")) 1 else 0) { index ->
                        set("high_gain", index == 1)
                    }
                    ChoiceRow("Indicator LED", listOf("On", "Temporarily off", "Off"), state.optInt("led")) { set("led", it) }
                    val step = state.optInt("volume_step")
                    PresetSlider(
                        label = "DAC volume",
                        value = step.toFloat(),
                        range = 0f..60f,
                        steps = 59,
                        valueText = { v -> "Step " + v.toInt() + " of 60" },
                        enabled = true,
                    ) { value -> set("volume", value.toInt()) }
                }
            }
            else -> Text(
                "This DAC has no extra sound controls. Its EQ is edited in the EQ tab.",
                Modifier.padding(vertical = 16.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun MelodyControls(
    usb: UsbModel, session: Connection, names: Map<Int, String>,
    onRename: (Int, String) -> Unit,
) {
    val presets = listOf(
        0 to "Jazz", 1 to "Pop", 2 to "Rock", 3 to "Dance", 4 to "R&B", 5 to "Classic",
        6 to "Hip-hop", 160 to "User 1", 161 to "User 2", 162 to "User 3", 240 to "EQ off",
    )
    var renameSlot by remember { mutableStateOf<Int?>(null) }
    var resetSlot by remember { mutableStateOf<Int?>(null) }
    Column(Modifier.padding(vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Heading(appString(R.string.eq_preset))
            HelpIcon("Switches playback immediately and keeps the editor unchanged. The device cannot reliably report its current preset.")
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            presets.forEach { (value, label) ->
                SecondaryButton(
                    onClick = {
                        usb.executeControl(
                            session,
                            JSONObject().put("command", "melody_control").put("value", value),
                        ) { }
                    },
                ) { Text(label) }
            }
        }
    }
    for (slot in listOf(160, 161, 162)) {
        val user = appString(R.string.sem_user_number, slot - 159)
        SettingRow(user, note = names[slot]?.takeIf { it.isNotBlank() } ?: "No name read yet") {
            var bankMenu by remember(slot) { mutableStateOf(false) }
            Box {
                AppIconButton("dots-three-vertical", appString(R.string.sem_actions_for, user), { bankMenu = true })
                AppMenu(expanded = bankMenu, onDismissRequest = { bankMenu = false }) {
                    DropdownMenuItem(
                        text = { Text(appString(R.string.rename)) },
                        onClick = { bankMenu = false; renameSlot = slot },
                    )
                    DropdownMenuItem(
                        text = { Text(appString(R.string.reset_to_flat)) },
                        onClick = { bankMenu = false; resetSlot = slot },
                    )
                }
            }
        }
    }
    renameSlot?.let { slot ->
        var name by remember(slot) { mutableStateOf(names[slot].orEmpty()) }
        val valid = name.matches(Regex("[A-Za-z0-9]{1,8}"))
        AppDialog(
            onDismissRequest = { renameSlot = null },
            title = { Text("Rename User ${slot - 159}") },
            text = {
                OutlinedTextField(
                    colors = fieldColors(),
                    value = name, onValueChange = { name = it },
                    label = { Text(appString(R.string.slot_name)) }, singleLine = true, isError = !valid,
                    supportingText = { Text(appString(R.string.s_1_8_letters_or_digits_a_z_0_9)) },
                )
            },
            confirmButton = {
                PrimaryButton(enabled = valid, onClick = {
                    onRename(slot, name)
                    renameSlot = null
                }) { Text(appString(R.string.rename)) }
            },
            dismissButton = { SecondaryButton(onClick = { renameSlot = null }) { Text(appString(R.string.cancel)) } },
        )
    }
    resetSlot?.let { slot ->
        ConfirmDialog(
            title = "Reset User ${slot - 159} to flat?",
            body = "Replace User ${slot - 159} with ${session.dac.numBands} flat bands and zero preamp? Other slots are kept.",
            confirmLabel = "Reset slot",
            onDismiss = { resetSlot = null },
            onConfirm = {
                resetSlot = null
                val flat = bandsToJson(List(session.dac.numBands) { Band(1000, 0, 100) }, 0).toString()
                usb.saveDraft(session, flat, slot)
            },
        )
    }
}

@Composable
private fun Ja11Controls(
    usb: UsbModel, session: Connection, values: Map<String, Int>,
    onSet: (String, Int) -> Unit,
) {
    var pendingVolume by remember { mutableStateOf<Int?>(null) }
    val volume = values["volume"]
    SettingSwitchRow(
        title = "Inline microphone",
        help = "May briefly disconnect the DAC while it switches.",
        checked = values["microphone"] == 1,
        enabled = values.containsKey("microphone"),
        onChange = { onSet("microphone", if (it) 1 else 0) },
    )
    SettingSwitchRow(
        title = "USB audio mode",
        help = "On means USB audio mode is enabled.",
        checked = values["uac"] == 1,
        enabled = values.containsKey("uac"),
        onChange = { onSet("uac", if (it) 1 else 0) },
    )
    if (volume != null) {
        PresetSlider(
            label = "Output volume",
            value = volume.toFloat(),
            range = 0f..60f,
            steps = 59,
            valueText = { v -> v.toInt().toString() + " out of 60" },
            enabled = true,
        ) { value ->
            val target = value.toInt()
            if (target > volume) pendingVolume = target else onSet("volume", target)
        }
    } else {
        Text(appString(R.string.output_volume_not_loaded_use_the_refresh_action_),
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    pendingVolume?.let { target ->
        ConfirmDialog(
            title = "Increase output volume?",
            body = "Increase output volume from $volume to $target/60? Lower your system volume first.",
            confirmLabel = "Increase volume",
            onDismiss = { pendingVolume = null },
            onConfirm = {
                pendingVolume = null
                onSet("volume", target)
            },
        )
    }
}

@Composable
private fun CayinControls(
    usb: UsbModel, session: Connection, values: Map<String, Int>,
    onSet: (String, Int) -> Unit,
) {
    var pendingVolume by remember { mutableStateOf<Int?>(null) }
    var pendingOutput by remember { mutableStateOf(false) }
    var pendingUac by remember { mutableStateOf<Int?>(null) }

    fun value(control: String, fallback: Int = 0) = values[control] ?: fallback

    ChoiceRow(
        "EQ mode",
        listOf("Off", "Jazz", "Pop", "Rock", "Dance", "R&B", "Classical", "Hip-hop", "Custom GEQ", "Custom PEQ"),
        value("eq_mode"), help = appString(R.string.glacier_s_eq_is_custom_peq_saving_it_selects_tha),
    ) { onSet("eq_mode", it) }

    val volume = value("volume")
    PresetSlider(
        label = "Volume",
        value = volume.toFloat(), range = 0f..100f, steps = 99,
        valueText = { v -> v.toInt().toString() }, enabled = values.containsKey("volume"),
    ) { slider ->
        val target = slider.toInt()
        if (target > volume) pendingVolume = target else onSet("volume", target)
    }

    ChoiceRow("Amp mode", listOf("STD", "HYP"), value("work_mode"),
        help = appString(R.string.the_dac_cannot_report_this_setting_so_it_shows_t),
    ) { onSet("work_mode", it) }

    ChoiceRow("Output", listOf("PO (headphones)", "LO (line out)"), value("output_mode")) { index ->
        if (index == 1) pendingOutput = true else onSet("output_mode", 0)
    }

    ChoiceRow("Gain", listOf("Low", "High"), value("gain")) { onSet("gain", it) }

    val balance = value("balance")
    PresetSlider(
        label = "Channel balance",
        value = balance.toFloat(), range = -10f..10f, steps = 19,
        valueText = { v -> when {
            v.toInt() == 0 -> "Center (0)"
            v > 0 -> "Right +" + v.toInt()
            else -> "Left +" + (-v).toInt()
        } },
        enabled = values.containsKey("balance"),
    ) { onSet("balance", it.toInt()) }

    ChoiceRow(
        "DAC filter",
        listOf("Minimum phase", "Linear apodizing fast", "Linear fast", "Linear fast low ripple",
            "Linear slow", "Minimum fast", "Minimum slow", "Minimum low dispersion"),
        value("filter"),
    ) { onSet("filter", it) }

    val brightness = value("brightness", 1)
    PresetSlider(
        label = "Screen brightness",
        value = brightness.toFloat(), range = 1f..9f, steps = 7,
        valueText = { v -> v.toInt().toString() }, enabled = values.containsKey("brightness"),
    ) { onSet("brightness", it.toInt()) }

    ChoiceRow("Screen timeout", listOf("10 s", "20 s", "30 s", "40 s", "50 s", "60 s", "Never"), value("auto_off")) {
        onSet("auto_off", it)
    }

    ChoiceRow("Screen theme", listOf("Theme 1", "Theme 2"), if (value("theme") == 2) 1 else 0) { index ->
        onSet("theme", if (index == 1) 2 else 0)
    }

    ChoiceRow("USB audio mode", listOf("UAC 1.0", "UAC 2.0"), value("uac"),
        help = appString(R.string.uac_1_0_is_for_consoles_and_older_systems_up_to_),
    ) { index ->
        if (index != value("uac")) pendingUac = index
    }

    pendingVolume?.let { target ->
        ConfirmDialog(
            title = "Increase volume?",
            body = "Increase volume from $volume to $target? Lower your system volume first.",
            confirmLabel = "Increase volume",
            onDismiss = { pendingVolume = null },
            onConfirm = { pendingVolume = null; onSet("volume", target) },
        )
    }
    if (pendingOutput) {
        ConfirmDialog(
            title = "Switch output?",
            body = "Line out plays at full level. Lower the volume or unplug your headphones before switching.",
            confirmLabel = "Switch to line out",
            onDismiss = { pendingOutput = false },
            onConfirm = { pendingOutput = false; onSet("output_mode", 1) },
        )
    }
    pendingUac?.let { target ->
        ConfirmDialog(
            title = "Switch USB audio mode?",
            body = "The DAC disconnects and reconnects in the new mode. Reconnect it in Glacier afterwards.",
            confirmLabel = "Switch mode",
            onDismiss = { pendingUac = null },
            onConfirm = { pendingUac = null; onSet("uac", target) },
        )
    }
}
