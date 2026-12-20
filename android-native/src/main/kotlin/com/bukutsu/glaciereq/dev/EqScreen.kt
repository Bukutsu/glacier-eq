package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.activity.compose.BackHandler
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.ui.window.Dialog
import androidx.compose.material.icons.filled.Edit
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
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
@OptIn(ExperimentalMaterial3Api::class)
internal fun EqScreen(
    usb: UsbModel, editor: EditorModel, bottomInset: androidx.compose.ui.unit.Dp = 0.dp,
    resetCounter: Int = 0,
    onOpenTuningSearch: () -> Unit = {},
    onAutoSave: () -> Unit = {},
) {
    val settings = AppStores.settingsOrNull()
    val context = LocalContext.current
    val inspectorScroll = rememberSaveable(saver = ScrollState.Saver) { ScrollState(0) }
    var draftDialogDismissed by rememberSaveable { mutableStateOf(false) }
    val wideWindow = isWideWindow(LocalConfiguration.current)
    LaunchedEffect(resetCounter) { if (resetCounter > 0) inspectorScroll.animateScrollTo(0) }
    val session = usb.current
    val dac = session?.dac
    val typeCodes = remember(dac) {
        if (dac == null) filterTypeLabels.map { it.first }
        else dac.filterTypes.map { filterTypeCode(it) }
            .filter { code -> filterTypeLabels.any { it.first == code } }
            .ifEmpty { filterTypeLabels.map { it.first } }
    }
    var dockTypeMenu by remember { mutableStateOf(false) }
    val clipboard = LocalClipboardManager.current
    val scope = rememberCoroutineScope()
    var resetConfirm by remember { mutableStateOf(false) }
    var importDialog by remember { mutableStateOf(false) }
    var curvesDialog by remember { mutableStateOf(false) }
    var incomingReading by remember { mutableStateOf<Reading?>(null) }
    var compareHeld by remember { mutableStateOf(false) }
    var bandMenu by remember { mutableStateOf(false) }
    val exportFile = rememberExportLauncher()
    var importKind by remember { mutableStateOf(CurveKind.MEASUREMENT) }
    val importFile = rememberImportLauncher { text, _ ->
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
        if (editor.lastEqReading !== reading) {
            // A device EQ must never silently replace unsaved edits.
            if (editor.dirty) incomingReading = reading else {
                editor.lastEqReading = reading
                editor.loadReading(reading)
            }
        }
    }
    LaunchedEffect(editor.bands, editor.preampTenths, settings?.liveApply, session?.id) {
        val s = session ?: return@LaunchedEffect
        if (settings?.liveApply != true || !s.dac.supportsRamApply || s.reading == null) return@LaunchedEffect
        // 100ms debounce like the original: a burst of edits becomes one write.
        delay(100)
        // The device may be busy with a save/read; retry instead of dropping
        // the edit, mirroring the original live applier.
        var attempts = 0
        while (s.writing && attempts < 12) {
            delay(250)
            attempts++
        }
        if (s.writing) return@LaunchedEffect
        val reading = s.reading ?: return@LaunchedEffect
        val json = if (editor.bands.size == reading.bands.size) {
            reading.encode(editor.bands, editor.preampTenths)
        } else {
            bandsToJson(editor.bands, editor.preampTenths).toString()
        }
        usb.liveApply(s, json, EditorSnapshot(editor.bands, editor.preampTenths))
    }

    // Auto-save: once edits stop for 3s, persist the playing EQ to flash
    // (the original live applier's autoSave; Melody banks excluded because
    // they need an explicit slot choice).
    LaunchedEffect(
        editor.bands, editor.preampTenths, settings?.liveApply, settings?.autoSave,
        session?.id, session?.reading, compareHeld,
    ) {
        val s = session ?: return@LaunchedEffect
        if (settings?.liveApply != true || settings?.autoSave != true) return@LaunchedEffect
        if (!s.dac.supportsRamApply || s.dac.controls == "melody" || s.writing || compareHeld) {
            return@LaunchedEffect
        }
        val reading = s.reading ?: return@LaunchedEffect
        if (editor.bands == reading.bands && editor.preampTenths == reading.preampTenths) {
            return@LaunchedEffect
        }
        delay(3000)
        val s2 = session ?: return@LaunchedEffect
        val r2 = s2.reading ?: return@LaunchedEffect
        if (s2.writing || compareHeld) return@LaunchedEffect
        if (editor.bands == r2.bands && editor.preampTenths == r2.preampTenths) return@LaunchedEffect
        // Only persist what actually reached the DAC's RAM: a failed live
        // preview must never be followed by a flash write.
        val applied = s2.lastRamApplied ?: return@LaunchedEffect
        if (editor.bands != applied.bands || editor.preampTenths != applied.preampTenths) {
            return@LaunchedEffect
        }
        onAutoSave()
    }

    LaunchedEffect(dac) {
        editor.preampLimits = dac?.preamp ?: (-160..60)
        editor.integerPreamp = dac?.integerPreamp == true
    }

    val selected = editor.selected.coerceIn(0, editor.bands.lastIndex)
    val band = editor.bands[selected]
    val maxBands = dac?.numBands ?: 10

    /** Re-enables the first disabled band like the original, else appends. */
    fun addBand() {
        val index = editor.bands.indexOfFirst { !it.enabled }
        if (index >= 0) {
            val band = editor.bands[index]
            // An untuned band gets the device's spread starting frequency;
            // a band with real settings keeps them.
            val hz = if (band.tenthsDb == 0) {
                defaultBandFreq(index, maxBands).coerceIn(dac?.frequency ?: (20..20000))
            } else {
                band.hz
            }
            editor.editBand(index, band.copy(enabled = true, hz = hz))
            editor.select(index)
            return
        }
        if (editor.bands.size >= maxBands) return
        val nextHz = defaultBandFreq(editor.bands.size, maxBands)
            .coerceIn(dac?.frequency ?: (20..20000))
        editor.addBand(Band(nextHz, 0, 100))
    }

    @Composable
    fun PreampSection(modifier: Modifier = Modifier) {
        val preampRange = dac?.preamp ?: (-160..60)
        val integerPreamp = dac?.integerPreamp == true
        var preampSlider by remember(editor.preampTenths, preampRange) {
            mutableFloatStateOf(
                (editor.preampTenths - preampRange.first).toFloat() / (preampRange.last - preampRange.first),
            )
        }
        var editing by remember { mutableStateOf(false) }
        var preampDragging by remember { mutableStateOf(false) }
        val autoPreamp = AppStores.settingsOrNull()?.autoPreamp == true
        var sliderExpanded by rememberSaveable { mutableStateOf(false) }
        Column(modifier) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(appString(R.string.preamp), style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(10.dp))
                Text(
                    (if (preampDragging) Parameter.Gain.format((preampRange.first + preampSlider * (preampRange.last - preampRange.first)).toInt()) else Parameter.Gain.format(editor.preampTenths)) + " dB",
                    style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.minimumInteractiveComponentSize()
                        .clickable(role = Role.Button, onClickLabel = appString(R.string.sem_enter_exact_value)) { editing = true }
                        .semantics { contentDescription = resString(context, R.string.sem_preamp_value) }
                        .padding(horizontal = 8.dp),
                )
                Icon(Icons.Filled.Edit, contentDescription = null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.weight(1f))
                Text(appString(R.string.auto_preamp), style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(4.dp))
                Switch(
                    checked = autoPreamp,
                    onCheckedChange = { on ->
                        AppStores.settingsOrNull()?.updateAutoPreamp(on)
                        if (on) editor.applyAutoPreamp()
                    },
                    modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_auto_preamp) },
                )
                IconButton(onClick = { sliderExpanded = !sliderExpanded },
                    modifier = Modifier.semantics {
                        contentDescription = if (sliderExpanded) resString(context, R.string.sem_hide_preamp_slider) else resString(context, R.string.sem_show_preamp_slider)
                    }) {
                    Icon(if (sliderExpanded) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore,
                        contentDescription = null)
                }
            }
            if (sliderExpanded) {
                Slider(
                    value = preampSlider,
                    onValueChange = { if (!preampDragging) { preampDragging = true; editor.beginTransientEdit() }; preampSlider = it; editor.editPreampLive((preampRange.first + it * (preampRange.last - preampRange.first)).toInt()) },
                    onValueChangeFinished = {
                        preampDragging = false
                        val ticks = (preampRange.first +
                            preampSlider * (preampRange.last - preampRange.first)).toInt()
                        editor.editPreampLive(if (integerPreamp) kotlin.math.round(ticks / 10.0).toInt() * 10 else ticks.coerceIn(preampRange))
                        editor.endTransientEdit()
                    },
                    valueRange = 0f..1f,
                    enabled = !autoPreamp,
                    modifier = Modifier.fillMaxWidth().semantics {
                        contentDescription = resString(context, R.string.sem_preamp_slider)
                        stateDescription = (if (preampDragging) Parameter.Gain.format((preampRange.first + preampSlider * (preampRange.last - preampRange.first)).toInt()) else Parameter.Gain.format(editor.preampTenths)) + " dB"
                    },
                )
                if (autoPreamp) {
                    Text(appString(R.string.auto_preamp_caption), style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 4.dp))
                }
            }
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
                title = { Text(appString(R.string.edit_preamp)) },
                text = {
                    OutlinedTextField(
                        value = input,
                        onValueChange = { input = it },
                        label = { Text(appString(R.string.preamp)) },
                        suffix = { Text(appString(R.string.db)) },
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
                        parsed?.let {
                            if (autoPreamp) AppStores.settingsOrNull()?.updateAutoPreamp(false)
                            editor.setPreamp(it)
                        }
                        editing = false
                    }) { Text(appString(R.string.apply)) }
                },
                dismissButton = { TextButton(onClick = { editing = false }) { Text(appString(R.string.cancel)) } },
            )
        }
    }

    @Composable
    fun DraftBanner() {
            if (editor.pendingDraft != null) editor.pendingDraft?.let { draft ->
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
                            Text(appString(R.string.unfinished_eq_from_last_session),
                                style = MaterialTheme.typography.titleSmall)
                            Text(
                                "${draft.bands.size} bands · preamp ${Parameter.Gain.format(draft.preampTenths)} dB",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        TextButton(onClick = { editor.restorePendingDraft() }) { Text(appString(R.string.restore)) }
                        TextButton(onClick = { editor.discardPendingDraft() }) { Text(appString(R.string.discard)) }
                    }
                }
            }
    }

    @Composable
    fun GraphOnly(modifier: Modifier = Modifier) {
        Column(modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            // Wide layout renders the banner full-width above the panes.
            if (!wideWindow) DraftBanner()
            if (settings?.showGraph != false) {
                // Wide panes are short in landscape; a weight-only graph would
                // squash to ~100dp and crush the axis labels into the curve.
                Box(Modifier.weight(1f).heightIn(min = if (wideWindow) 190.dp else 0.dp)) {
                ResponseGraph(
                    bands = editor.bands,
                    preampTenths = editor.preampTenths,
                    bypassed = compareHeld,
                    useCurveColors = true,
                    graphMode = settings?.graphMode ?: "shape",
                    curves = editor.curves,
                    dac = dac,
                    selected = selected,
                    canvasModifier = Modifier.fillMaxSize(),
                    onSelectBand = { editor.select(it) },
                    snapFrequency = settings?.snapIso != false,
                    onBeginBandDrag = { editor.beginTransientEdit() },
                    onBandDragLive = { index, live -> editor.editBandLive(index, live) },
                    onEndBandDrag = { editor.endTransientEdit() },
                )
                val visibleOverlays = editor.curves.count { it.visible }
                if (editor.curves.isNotEmpty()) {
                    AssistChip(
                        onClick = { curvesDialog = true },
                        label = { Text(if (visibleOverlays == 0) "Overlays" else "${visibleOverlays} overlays") },
                        modifier = Modifier.align(Alignment.TopEnd).padding(8.dp)
                            .semantics { contentDescription = resString(context, R.string.sem_curves_overlays) },
                    )
                }
                }
            } else {
                TextButton(onClick = { settings?.updateShowGraph(true) }) { Text(appString(R.string.show_graph)) }
            }
            // Capability notes from a read (rounded preamp, truncated bands)
            // are informational, not errors: keep them in the diagnostics log
            // instead of a permanent red block under the graph.
            val readingWarnings = session?.reading?.warnings.orEmpty()
            LaunchedEffect(session?.reading) {
                readingWarnings.forEach { AppStores.log("info", "usb", it) }
            }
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
            FilledTonalIconButton(
                onClick = { addBand() },
                enabled = editor.bands.size < maxBands,
                modifier = Modifier.size(48.dp).semantics { contentDescription = resString(context, R.string.sem_add_band) },
            ) {
                Icon(Icons.Filled.Add, contentDescription = null)
            }
        }
    }

    /**
     * Whole-EQ A/B: bypasses every filter on the DAC while held. It lives
     * above the band strip, not in the per-band inspector, so it does not
     * read as a per-band setting.
     */
    @Composable
    fun CompareHoldButton() {
        val connected = session ?: return
                if (session != null) {
                    val livePlaying = settings?.liveApply == true
                    val canCompare = dac?.supportsRamApply == true && !session.writing &&
                        (livePlaying || session.reading != null)
                    val heldState by rememberUpdatedState(compareHeld)
                    DisposableEffect(session.id) {
                        onDispose {
                            if (heldState) {
                                compareHeld = false
                                usb.endCompare(session)
                            }
                        }
                    }
                    OutlinedButton(
                        onClick = {},
                        enabled = canCompare || compareHeld,
                        modifier = Modifier.fillMaxWidth()
                            .semantics { contentDescription = resString(context, R.string.sem_hold_to_compare) }
                            .pointerInput(session.id, canCompare) {
                                // Manual press tracking: consume the gesture until
                                // release so sheet scrolling cannot cancel the hold
                                // and strand the DAC bypassed.
                                awaitPointerEventScope {
                                    while (true) {
                                        val down = awaitPointerEvent(PointerEventPass.Initial)
                                            .changes.firstOrNull { it.pressed && !it.previousPressed } ?: continue
                                        down.consume()
                                        val playing = if (livePlaying) {
                                            editor.toJson()
                                        } else {
                                            session.reading?.encode(session.reading!!.bands, session.reading!!.preampTenths)
                                        }
                                        if (canCompare && !compareHeld && playing != null) {
                                            compareHeld = true
                                            usb.startCompare(session, playing)
                                            try {
                                                while (true) {
                                                    val change = awaitPointerEvent(PointerEventPass.Initial)
                                                        .changes.firstOrNull { it.id == down.id }
                                                    if (change == null || (!change.pressed && change.previousPressed)) {
                                                        change?.consume()
                                                        break
                                                    }
                                                    change.consume()
                                                }
                                            } finally {
                                                compareHeld = false
                                                usb.endCompare(session)
                                            }
                                        } else {
                                            while (true) {
                                                val up = awaitPointerEvent(PointerEventPass.Initial)
                                                    .changes.firstOrNull { it.id == down.id }
                                                if (up == null || (!up.pressed && up.previousPressed)) break
                                            }
                                        }
                                    }
                                }
                            },
                        colors = if (compareHeld) ButtonDefaults.outlinedButtonColors(
                            containerColor = MaterialTheme.colorScheme.primaryContainer,
                        ) else ButtonDefaults.outlinedButtonColors(),
                    ) {
                        Text(if (compareHeld) "Comparing — filters off" else "Hold to compare")
                    }
                    if (dac != null && !dac.supportsRamApply) {
                        Text(appString(R.string.compare_needs_a_dac_with_ram_apply),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
    }

    @Composable
    fun Inspector(modifier: Modifier = Modifier, scrollable: Boolean = true, scrollState: ScrollState = rememberScrollState(), expanded: Boolean = true, onToggleSheet: (() -> Unit)? = null) {
        Column(
            modifier.then(if (scrollable) Modifier.verticalScroll(scrollState) else Modifier)
                .padding(horizontal = 16.dp, vertical = 8.dp).padding(bottom = bottomInset),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (expanded) {
                PreampSection(Modifier.fillMaxWidth())
                Text("Band ${selected + 1}", style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(appString(R.string.type), style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Spacer(Modifier.width(12.dp))
                    var typeMenu by remember { mutableStateOf(false) }
                    Box(Modifier.weight(1f, fill = false)) {
                        OutlinedButton(
                            onClick = { typeMenu = true },
                            modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_filter_type) },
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
                    Spacer(Modifier.weight(1f))
                    // Only offered where a band can actually be switched off:
                    // offline, or on a DAC with per-band enable. Elsewhere a
                    // disabled band is just sent at 0 dB, so hide the toggle.
                    if (dac == null || dac.perBand) {
                        Switch(
                            checked = band.enabled,
                            onCheckedChange = { editor.editBand(selected, band.copy(enabled = it)) },
                            modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_enable_band, selected + 1) },
                        )
                    }
                    if (onToggleSheet != null) {
                        IconButton(
                            onClick = onToggleSheet,
                            modifier = Modifier.semantics {
                                contentDescription = if (expanded) resString(context, R.string.sem_collapse_band_controls) else resString(context, R.string.sem_expand_band_controls)
                            },
                        ) {
                            Icon(if (expanded) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore, contentDescription = null)
                        }
                    }
                    Box {
                        IconButton(onClick = { bandMenu = true },
                            modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_band_actions) }) {
                            Icon(Icons.Filled.MoreVert, contentDescription = null)
                        }
                        DropdownMenu(expanded = bandMenu, onDismissRequest = { bandMenu = false }) {
                            DropdownMenuItem(
                                text = { Text(appString(R.string.reset_band)) },
                                onClick = { bandMenu = false; editor.resetBand(selected) },
                            )
                            DropdownMenuItem(
                                text = { Text(appString(R.string.remove_band)) },
                                enabled = editor.bands.size > 1,
                                onClick = { bandMenu = false; editor.removeBand(selected) },
                            )
                        }
                    }
                }
            } else {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "Band " + (selected + 1) + " · " + band.hz + " Hz · " + filterTypeLabel(band.type) + " · Q " + Parameter.Quality.format(band.hundredthsQ),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f),
                    )
                    if (onToggleSheet != null) {
                        IconButton(
                            onClick = onToggleSheet,
                            modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_expand_band_controls) },
                        ) {
                            Icon(Icons.Filled.ExpandMore, contentDescription = null)
                        }
                    }
                }
            }
            BandControls(
                band, dac, snapFrequency = settings?.snapIso != false, gainOnly = !expanded,
                onChange = { editor.editBand(selected, it) },
                onBeginEdit = { editor.beginTransientEdit() },
                onLiveEdit = { editor.editBandLive(selected, it) },
                onEndEdit = { editor.endTransientEdit() },
            )
            if (dac != null && !dac.perBand) {
                Text(appString(R.string.this_dac_has_no_per_band_enable_a_disabled_band_),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Spacer(Modifier.height(24.dp))
        }
    }

    Box(Modifier.fillMaxSize()) {
        if (wideWindow) {
            Column(Modifier.fillMaxSize()) {
                Box(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) { DraftBanner() }
                Row(Modifier.weight(1f)) {
                Column(Modifier.weight(1.15f)) {
                    GraphOnly(Modifier.weight(1f))
                    CompareHoldButton()
                    BandStrip()
                }
                VerticalDivider()
                Column(Modifier.weight(1f)) {
                    Inspector(Modifier.weight(1f), scrollState = inspectorScroll)
                }
                }
            }
        } else {
            val sheetState = rememberBottomSheetScaffoldState()
            val sheetScope = rememberCoroutineScope()
            BackHandler(enabled = sheetState.bottomSheetState.currentValue == SheetValue.Expanded) {
                sheetScope.launch { sheetState.bottomSheetState.partialExpand() }
            }
            BottomSheetScaffold(
                scaffoldState = sheetState,
                sheetPeekHeight = 300.dp,
                sheetContent = {
                    Column(Modifier.padding(bottom = 8.dp)) {
                        CompareHoldButton()
                        BandStrip()
                        Inspector(
                            expanded = sheetState.bottomSheetState.currentValue == SheetValue.Expanded,
                            onToggleSheet = {
                                sheetScope.launch {
                                    if (sheetState.bottomSheetState.currentValue == SheetValue.Expanded) {
                                        sheetState.bottomSheetState.partialExpand()
                                    } else {
                                        sheetState.bottomSheetState.expand()
                                    }
                                }
                            },
                            scrollState = inspectorScroll,
                        )
                    }
                },
            ) { scaffoldPadding ->
                Column(Modifier.fillMaxSize().padding(scaffoldPadding)) {
                    GraphOnly(Modifier.weight(1f))
                }
            }
        }
    }

    if (editor.pendingDraft != null && !editor.dirty && !draftDialogDismissed) {
        val draft = editor.pendingDraft!!
        Dialog(onDismissRequest = { draftDialogDismissed = true }) {
            Surface(shape = MaterialTheme.shapes.extraLarge) {
                Column(Modifier.padding(24.dp)) {
                    Text(appString(R.string.unfinished_eq_from_last_session), style = MaterialTheme.typography.headlineSmall)
                    Spacer(Modifier.height(12.dp))
                    Text("${draft.bands.size} bands · preamp ${Parameter.Gain.format(draft.preampTenths)} dB. Restore it, discard it, or decide later — it stays saved until you choose.")
                    Spacer(Modifier.height(20.dp))
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                        TextButton(onClick = { draftDialogDismissed = true }) { Text(appString(R.string.later)) }
                        TextButton(onClick = { editor.discardPendingDraft() }) { Text(appString(R.string.discard)) }
                        TextButton(onClick = { editor.restorePendingDraft() }) { Text(appString(R.string.restore)) }
                    }
                }
            }
        }
    }

    if (resetConfirm) {
        val flatBands = flatBands(dac?.numBands ?: editor.bands.size)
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
    incomingReading?.let { reading ->
        ConfirmDialog(
            title = "Use the DAC's EQ?",
            body = "The DAC sent a new EQ while you have unsaved edits. Using it replaces them; keeping them leaves the editor as it is.",
            confirmLabel = "Use DAC EQ",
            onDismiss = {
                incomingReading = null
                editor.lastEqReading = reading
            },
            onConfirm = {
                incomingReading = null
                editor.lastEqReading = reading
                editor.loadReading(reading)
            },
        )
    }
    if (curvesDialog) {
        AlertDialog(
            onDismissRequest = { curvesDialog = false },
            title = { Text(appString(R.string.graph_curves)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    if (editor.curves.isEmpty()) {
                        Text(appString(R.string.no_curves_loaded_import_a_measurement_or_target_),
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
                                modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_show_curve, curve.name) },
                            )
                            IconButton(onClick = { editor.removeCurve(index) }) {
                                Icon(Icons.Filled.Delete, contentDescription = resString(context, R.string.sem_delete_curve, curve.name))
                            }
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    // Measurements come from the search screen, which also owns
                    // the online database download (as in the original modal).
                    OutlinedButton(
                        onClick = { curvesDialog = false; onOpenTuningSearch() },
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) {
                        Text(appString(R.string.add_measurement_file))
                    }
                    Spacer(Modifier.height(8.dp))
                    OutlinedButton(
                        onClick = { importKind = CurveKind.TARGET; importFile() },
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) {
                        Text(appString(R.string.add_target_file))
                    }
                }
            },
            confirmButton = { TextButton(onClick = { curvesDialog = false }) { Text(appString(R.string.close)) } },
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
                    Text(appString(R.string.choose_the_bank_to_overwrite), fontWeight = FontWeight.Bold)
                    dac.slots.forEach { id ->
                        val label = if (dac.controls == "melody") when (id) {
                            160 -> "User 1"; 161 -> "User 2"; 162 -> "User 3"; else -> "Bank $id"
                        } else "Bank $id"
                        Row(
                            Modifier.fillMaxWidth()
                                .selectable(selected = slot == id, role = Role.RadioButton) { slot = id }
                                .padding(vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(selected = slot == id, onClick = null)
                            Text(label)
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = dac.slots.isEmpty() || slot in dac.slots, onClick = { onConfirm(slot) }) {
                Text(appString(R.string.save))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}

@Composable
private fun ImportEqDialog(onDismiss: () -> Unit, onImport: (String) -> Unit) {
    var text by androidx.compose.runtime.saveable.rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(appString(R.string.import_eq)) },
        text = {
            Column {
                Text(appString(R.string.paste_autoeq_style_eq_text_importing_replaces_th))
                Spacer(Modifier.height(8.dp))
                OutlinedTextField(
                    value = text, onValueChange = { text = it },
                    label = { Text(appString(R.string.eq_text)) }, minLines = 4, maxLines = 8,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(enabled = text.isNotBlank(), onClick = { onImport(text) }) { Text(appString(R.string.import_action)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}
