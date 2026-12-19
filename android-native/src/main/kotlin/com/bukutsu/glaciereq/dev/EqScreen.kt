package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Save
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

@Composable
internal fun EqScreen(
    usb: UsbModel, editor: EditorModel, onOpenProfiles: () -> Unit,
) {
    val settings = AppStores.settingsOrNull()
    val session = usb.current
    val dac = session?.dac
    val clipboard = LocalClipboardManager.current
    val scope = rememberCoroutineScope()
    var saveConfirm by remember { mutableStateOf(false) }
    var resetConfirm by remember { mutableStateOf(false) }
    var importDialog by remember { mutableStateOf(false) }
    var curvesDialog by remember { mutableStateOf(false) }
    var bandMenu by remember { mutableStateOf(false) }
    val exportFile = rememberExportLauncher()
    var importKind by remember { mutableStateOf(CurveKind.MEASUREMENT) }
    val importFile = rememberImportLauncher { text ->
        scope.launch(Dispatchers.IO) {
            val curve = runCatching {
                val points = AppStores.core.parseCurvePoints(text)
                Curve("Imported curve", importKind, points)
            }
            withContext(Dispatchers.Main) {
                curve.onSuccess {
                    editor.addCurve(it)
                    editor.updateMessage("Added ${it.name} (${it.points.size} points).")
                }.onFailure { editor.updateMessage("Could not import curve: ${it.message}") }
            }
        }
    }

    LaunchedEffect(session?.reading) {
        val reading = session?.reading ?: return@LaunchedEffect
        if (editor.bands != reading.bands || editor.preampTenths != reading.preampTenths) {
            editor.loadReading(reading)
        }
    }
    LaunchedEffect(editor.bands, editor.preampTenths, settings?.liveApply, session?.id) {
        val s = session ?: return@LaunchedEffect
        if (settings?.liveApply != true || !s.dac.supportsRamApply || s.reading == null) return@LaunchedEffect
        delay(700)
        val reading = s.reading ?: return@LaunchedEffect
        val json = if (editor.bands.size == reading.bands.size) {
            reading.encode(editor.bands, editor.preampTenths)
        } else {
            bandsToJson(editor.bands, editor.preampTenths).toString()
        }
        usb.liveApply(s, json)
    }

    val selected = editor.selected.coerceIn(0, editor.bands.lastIndex)
    val band = editor.bands[selected]
    val maxBands = dac?.numBands ?: 10
    val unsavedToDac = session?.reading?.let { reading ->
        editor.bands != reading.bands || editor.preampTenths != reading.preampTenths
    } ?: false

    fun addBand() {
        if (editor.bands.size >= maxBands) return
        val nextHz = (editor.bands.lastOrNull()?.hz?.times(2) ?: 100)
            .coerceIn(dac?.frequency ?: (20..20000))
        editor.addBand(Band(nextHz, 0, 100))
    }

    @Composable
    fun GraphOnly() {
        Column(Modifier.padding(horizontal = 16.dp)) {
            if (settings?.showGraph != false) {
                ResponseGraph(
                    bands = editor.bands,
                    preampTenths = editor.preampTenths,
                    bypassed = editor.bypassed,
                    graphMode = settings?.graphMode ?: "shape",
                    curves = editor.curves,
                    dac = dac,
                    selected = selected,
                    onSelectBand = { editor.select(it) },
                    snapFrequency = settings?.snapIso != false,
                    onBeginBandDrag = { editor.beginTransientEdit() },
                    onBandDragLive = { index, live -> editor.editBandLive(index, live) },
                    onEndBandDrag = { editor.endTransientEdit() },
                    onBypassChange = { editor.updateBypassed(it) },
                )
            } else {
                TextButton(onClick = { settings?.updateShowGraph(true) }) { Text("Show graph") }
            }
            session?.reading?.warnings?.forEach { warning ->
                Text(warning, color = MaterialTheme.colorScheme.error)
            }
        }
    }

    @Composable
    fun PreampSection() {
        val preampRange = dac?.preamp ?: (-160..60)
        val integerPreamp = dac?.integerPreamp == true
        var preampSlider by remember(editor.preampTenths, preampRange) {
            mutableFloatStateOf(
                (editor.preampTenths - preampRange.first).toFloat() / (preampRange.last - preampRange.first),
            )
        }
        var editing by remember { mutableStateOf(false) }
        Column {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Preamp", style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(12.dp))
                Text(
                    "${Parameter.Gain.format(editor.preampTenths)} dB",
                    style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.clickable(role = Role.Button, onClickLabel = "Enter exact value") {
                        editing = true
                    }.semantics { contentDescription = "Preamp value" },
                )
            }
            Slider(
                value = preampSlider,
                onValueChange = { preampSlider = it },
                onValueChangeFinished = {
                    val ticks = (preampRange.first +
                        preampSlider * (preampRange.last - preampRange.first)).toInt()
                    editor.setPreamp(
                        if (integerPreamp) (ticks / 10) * 10 else ticks.coerceIn(preampRange),
                    )
                },
                valueRange = 0f..1f,
                modifier = Modifier.fillMaxWidth().semantics {
                    contentDescription = "Preamp slider"
                    stateDescription = "${Parameter.Gain.format(editor.preampTenths)} dB"
                },
            )
        }
        if (editing) {
            var input by remember {
                val text = Parameter.Gain.format(editor.preampTenths)
                mutableStateOf(TextFieldValue(text, TextRange(0, text.length)))
            }
            val parsed = Parameter.Gain.parse(input.text, preampRange)
                ?.takeIf { !integerPreamp || it % 10 == 0 }
            AlertDialog(
                onDismissRequest = { editing = false },
                title = { Text("Edit preamp") },
                text = {
                    OutlinedTextField(
                        value = input,
                        onValueChange = { input = it },
                        label = { Text("Preamp") },
                        suffix = { Text("dB") },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
                        singleLine = true,
                        isError = parsed == null,
                        supportingText = {
                            Text(
                                "${Parameter.Gain.format(preampRange.first)} to " +
                                    "${Parameter.Gain.format(preampRange.last)} dB, " +
                                    if (integerPreamp) "1 dB steps" else "0.1 dB steps",
                            )
                        },
                    )
                },
                confirmButton = {
                    TextButton(enabled = parsed != null, onClick = {
                        parsed?.let { editor.setPreamp(it) }
                        editing = false
                    }) { Text("Apply") }
                },
                dismissButton = { TextButton(onClick = { editing = false }) { Text("Cancel") } },
            )
        }
    }

    @Composable
    fun BandStrip() {
        Row(Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) {
                BandPicker(editor.bands, selected) { editor.select(it) }
            }
            Spacer(Modifier.width(8.dp))
            FilledIconButton(
                onClick = { addBand() },
                enabled = editor.bands.size < maxBands,
                modifier = Modifier.size(48.dp).semantics { contentDescription = "Add band" },
            ) {
                Icon(Icons.Filled.Add, contentDescription = null)
            }
        }
    }

    @Composable
    fun BandHeader() {
            Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "Band ${selected + 1} · ${band.hz} Hz · ${filterTypeLabel(band.type)}",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    modifier = Modifier.weight(1f),
                )
                Switch(
                    checked = band.enabled,
                    onCheckedChange = { editor.editBand(selected, band.copy(enabled = it)) },
                    enabled = dac == null || dac.perBand,
                    modifier = Modifier.semantics { contentDescription = "Enable band ${selected + 1}" },
                )
                Box {
                    IconButton(onClick = { bandMenu = true },
                        modifier = Modifier.semantics { contentDescription = "Band actions" }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = null)
                    }
                    DropdownMenu(expanded = bandMenu, onDismissRequest = { bandMenu = false }) {
                        DropdownMenuItem(
                            text = { Text("Undo") },
                            enabled = editor.canUndo,
                            onClick = { bandMenu = false; editor.undo() },
                        )
                        DropdownMenuItem(
                            text = { Text("Redo") },
                            enabled = editor.canRedo,
                            onClick = { bandMenu = false; editor.redo() },
                        )
                        HorizontalDivider()
                        DropdownMenuItem(
                            text = { Text("Reset band") },
                            onClick = { bandMenu = false; editor.resetBand(selected) },
                        )
                        DropdownMenuItem(
                            text = { Text("Remove band") },
                            enabled = editor.bands.size > 1,
                            onClick = { bandMenu = false; editor.removeBand(selected) },
                        )
                        if (session != null) {
                            DropdownMenuItem(
                                text = { Text("Read EQ from DAC") },
                                enabled = !session.writing,
                                onClick = { bandMenu = false; usb.reread(session) },
                            )
                            DropdownMenuItem(
                                text = { Text("Disconnect") },
                                enabled = !session.writing,
                                onClick = { bandMenu = false; usb.disconnect() },
                            )
                        }
                        HorizontalDivider()
                        DropdownMenuItem(
                            text = { Text("Import EQ…") },
                            onClick = { bandMenu = false; importDialog = true },
                        )
                        DropdownMenuItem(
                            text = { Text("Copy EQ text") },
                            onClick = {
                                bandMenu = false
                                clipboard.setText(AnnotatedString(editor.toJson()))
                                editor.updateMessage("EQ text copied to the clipboard.")
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Save EQ file") },
                            onClick = { bandMenu = false; exportFile(editor.toJson()) },
                        )
                        DropdownMenuItem(
                            text = { Text("Curves & overlays") },
                            onClick = { bandMenu = false; curvesDialog = true },
                        )
                        DropdownMenuItem(
                            text = { Text("Reset EQ…") },
                            onClick = { bandMenu = false; resetConfirm = true },
                        )
                    }
                }
            }
    }

    @Composable
    fun Inspector(modifier: Modifier = Modifier) {
        val typeCodes = remember(dac) {
            if (dac == null) filterTypeLabels.map { it.first }
            else dac.filterTypes.map { filterTypeCode(it) }
                .filter { code -> filterTypeLabels.any { it.first == code } }
                .ifEmpty { filterTypeLabels.map { it.first } }
        }
        Column(
            modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            editor.pendingDraft?.let { draft ->
                Surface(shape = MaterialTheme.shapes.medium,
                    color = MaterialTheme.colorScheme.surfaceContainer,
                    modifier = Modifier.fillMaxWidth()) {
                    Row(
                        Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(
                            Icons.Filled.History,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(20.dp),
                        )
                        Spacer(Modifier.width(10.dp))
                        Column(Modifier.weight(1f)) {
                            Text("Unfinished EQ from last session",
                                style = MaterialTheme.typography.titleSmall)
                            Text(
                                "${draft.bands.size} bands · preamp ${Parameter.Gain.format(draft.preampTenths)} dB",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        TextButton(onClick = { editor.restorePendingDraft() }) { Text("Restore") }
                        IconButton(
                            onClick = { editor.discardPendingDraft() },
                            modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                .semantics { contentDescription = "Discard draft" },
                        ) {
                            Icon(Icons.Filled.Close, contentDescription = null)
                        }
                    }
                }
            }
            PreampSection()
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Type", style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(12.dp))
                var typeMenu by remember { mutableStateOf(false) }
                Box {
                    OutlinedButton(
                        onClick = { typeMenu = true },
                        modifier = Modifier.semantics { contentDescription = "Filter type" },
                    ) {
                        Text(filterTypeLabel(band.type))
                        Icon(Icons.Filled.ArrowDropDown, contentDescription = null)
                    }
                    DropdownMenu(expanded = typeMenu, onDismissRequest = { typeMenu = false }) {
                        typeCodes.forEach { code ->
                            DropdownMenuItem(
                                text = { Text(filterTypeLabel(code)) },
                                onClick = {
                                    typeMenu = false
                                    editor.editBand(selected, band.copy(type = code))
                                },
                            )
                        }
                    }
                }
            }
            BandControls(band, dac, snapFrequency = settings?.snapIso != false) {
                editor.editBand(selected, it)
            }
            if (dac != null && !dac.perBand) {
                Text("This DAC has no per-band enable; a disabled band is sent with 0 dB gain.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (settings?.liveApply == true && dac != null) {
                Text(
                    if (dac.supportsRamApply) "Live apply is on: edits are auditioned in DAC RAM. Save stores them in flash."
                    else "Live apply is on, but this DAC does not support RAM apply.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            OutlinedButton(onClick = { curvesDialog = true },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                Text("Curves & overlays (${editor.curves.size})")
            }
            Text("Drag a band point on the graph to move it. Tap a value to type an exact number.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(96.dp))
        }
    }

    val config = LocalConfiguration.current
    val wideWindow = config.screenWidthDp >= 700 && config.screenHeightDp >= 500
    Box(Modifier.fillMaxSize()) {
            if (wideWindow) {
                Row(Modifier.fillMaxSize()) {
                    Column(Modifier.weight(1.15f).verticalScroll(rememberScrollState())) {
                        GraphOnly()
                        BandStrip()
                    }
                    VerticalDivider()
                    Column(Modifier.weight(1f)) {
                        BandHeader()
                        Inspector(Modifier.weight(1f))
                    }
                }
            } else {
                Column(Modifier.fillMaxSize()) {
                    GraphOnly()
                    BandStrip()
                    BandHeader()
                    Inspector(Modifier.weight(1f))
                }
            }

            if (session != null) {
                val saveEnabled = unsavedToDac && !session.writing
                ExtendedFloatingActionButton(
                    onClick = { if (saveEnabled) saveConfirm = true },
                    icon = {
                        if (session.writing) {
                            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(Icons.Filled.Save, contentDescription = null)
                        }
                    },
                    text = { Text(if (session.writing) "Saving…" else "Save to DAC") },
                    containerColor = if (saveEnabled) MaterialTheme.colorScheme.primaryContainer
                        else MaterialTheme.colorScheme.surfaceContainer,
                    contentColor = if (saveEnabled) MaterialTheme.colorScheme.onPrimaryContainer
                        else MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 16.dp)
                        .then(if (saveEnabled) Modifier else Modifier.semantics { disabled() })
                        .semantics { contentDescription = "Save to DAC" },
                )
            } else {
                ExtendedFloatingActionButton(
                    onClick = onOpenProfiles,
                    icon = { Icon(Icons.Filled.Save, contentDescription = null) },
                    text = { Text("Save profile") },
                    modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 16.dp)
                        .semantics { contentDescription = "Save profile" },
                )
            }
    }

    if (saveConfirm && session != null) {
        SaveToDacDialog(
            dac = session.dac,
            verify = settings?.verifyWrites != false,
            onDismiss = { saveConfirm = false },
            onConfirm = { slot ->
                saveConfirm = false
                val reading = session.reading
                if (reading != null) {
                    usb.save(session, reading, editor.bands, editor.preampTenths, slot)
                    editor.markSaved(editor.profileName)
                }
            },
        )
    }
    if (resetConfirm) {
        val flatBands = (dac?.let { List(it.numBands) { i -> Band(isoFrequencies.getOrElse(i * 3) { 1000 }, 0, 100) } }
            ?: editor.bands.map { it.copy(tenthsDb = 0, enabled = true) })
        ConfirmDialog(
            title = "Reset EQ to flat?",
            body = "Every band goes to 0 dB and the preamp to 0 dB. Undo can bring the current EQ back.",
            confirmLabel = "Reset EQ",
            onDismiss = { resetConfirm = false },
            onConfirm = {
                resetConfirm = false
                editor.resetAll(flatBands)
                editor.updateMessage("EQ reset to flat in the editor.")
            },
        )
    }
    if (importDialog) {
        ImportEqDialog(
            onDismiss = { importDialog = false },
            onImport = { text ->
                importDialog = false
                scope.launch(Dispatchers.IO) {
                    val parsed = runCatching { AppStores.core.parseAutoEqText(text) }
                    withContext(Dispatchers.Main) {
                        parsed.onSuccess { (reading, name, warnings) ->
                            editor.load(reading.bands, reading.preampTenths, name?.takeIf { it.isNotBlank() })
                            editor.updateMessage(
                                "Imported EQ${name?.let { " (${it})" } ?: ""}" +
                                    if (warnings.isNotEmpty()) " — " + warnings.joinToString(" ") else "",
                            )
                        }.onFailure { editor.updateMessage("Could not import EQ: ${it.message}") }
                    }
                }
            },
        )
    }
    if (curvesDialog) {
        AlertDialog(
            onDismissRequest = { curvesDialog = false },
            title = { Text("Graph curves") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    if (editor.curves.isEmpty()) {
                        Text("No curves loaded. Import a measurement or target to see it on the graph.",
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    editor.curves.forEachIndexed { index, curve ->
                        Row(verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth()) {
                            Column(Modifier.weight(1f)) {
                                Text(curve.name)
                                Text(
                                    "${if (curve.kind == CurveKind.MEASUREMENT) "Measurement" else "Target"} · ${curve.points.size} points",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Switch(
                                checked = curve.visible,
                                onCheckedChange = { editor.setCurveVisible(index, it) },
                                modifier = Modifier.semantics { contentDescription = "Show ${curve.name}" },
                            )
                            IconButton(onClick = { editor.removeCurve(index) }) {
                                Icon(Icons.Filled.Delete, contentDescription = "Delete ${curve.name}")
                            }
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = { importKind = CurveKind.MEASUREMENT; importFile() }) {
                            Text("Add measurement file")
                        }
                        OutlinedButton(onClick = { importKind = CurveKind.TARGET; importFile() }) {
                            Text("Add target file")
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { curvesDialog = false }) { Text("Close") } },
        )
    }
}

@Composable
internal fun SaveToDacDialog(
    dac: Dac, verify: Boolean, onDismiss: () -> Unit, onConfirm: (Int) -> Unit,
) {
    var slot by remember { mutableStateOf(-1) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Overwrite EQ on ${dac.name}?") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Text(
                    when {
                        dac.restart -> "Glacier will verify RAM before saving. The DAC then restarts; reconnect to check the saved EQ."
                        verify -> "Glacier will save all bands and read them back to verify the write."
                        else -> "Verification is off in Settings, so Glacier will not read the EQ back after saving."
                    },
                )
                if (dac.slots.isNotEmpty()) {
                    Spacer(Modifier.height(8.dp))
                    Text("Choose the bank to overwrite.", fontWeight = FontWeight.Bold)
                    dac.slots.forEach { id ->
                        val label = if (dac.controls == "melody") when (id) {
                            160 -> "User 1"; 161 -> "User 2"; 162 -> "User 3"; else -> "Bank $id"
                        } else "Bank $id"
                        TextButton(onClick = { slot = id }) {
                            Text(if (slot == id) "$label selected" else label)
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = dac.slots.isEmpty() || slot in dac.slots, onClick = { onConfirm(slot) }) {
                Text("Save")
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
private fun ImportEqDialog(onDismiss: () -> Unit, onImport: (String) -> Unit) {
    var text by androidx.compose.runtime.saveable.rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Import EQ") },
        text = {
            Column {
                Text("Paste AutoEQ-style EQ text. Importing replaces the editor EQ; Undo brings it back.")
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    value = text, onValueChange = { text = it },
                    label = { Text("EQ text") }, minLines = 4, maxLines = 8,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(enabled = text.isNotBlank(), onClick = { onImport(text) }) { Text("Import") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
