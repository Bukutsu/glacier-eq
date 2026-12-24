package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val GRAPH_MIN_HEIGHT = 220.dp

/** The EQ tab: response graph, band editor and preamp, laid out as on the desktop. */
@Composable
internal fun EqScreen(
    usb: UsbModel, editor: EditorModel, resetCounter: Int = 0,
    onOpenTuningSearch: () -> Unit = {}, onAutoSave: () -> Unit = {},
) {
    val settings = AppStores.settingsOrNull()
    val scroll = rememberSaveable(saver = ScrollState.Saver) { ScrollState(0) }
    LaunchedEffect(resetCounter) { if (resetCounter > 0) scroll.animateScrollTo(0) }
    val session = usb.current
    val dac = session?.dac
    var curvesOpen by remember { mutableStateOf(false) }
    var incomingReading by remember { mutableStateOf<Reading?>(null) }
    var compareHeld by remember { mutableStateOf(false) }

    LaunchedEffect(session?.reading) {
        val reading = session?.reading ?: return@LaunchedEffect
        if (editor.lastEqReading !== reading) {
            // Reading back what was just written changes nothing to look at.
            if (session.dac.holds(reading, editor.bands, editor.preampTenths)) {
                editor.lastEqReading = reading
                return@LaunchedEffect
            }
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
        if (s.dac.holds(reading, editor.bands, editor.preampTenths)) {
            return@LaunchedEffect
        }
        delay(3000)
        val s2 = session ?: return@LaunchedEffect
        val r2 = s2.reading ?: return@LaunchedEffect
        if (s2.writing || compareHeld) return@LaunchedEffect
        if (s2.dac.holds(r2, editor.bands, editor.preampTenths)) return@LaunchedEffect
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

    // Capability notes from a read (rounded preamp, truncated bands) are
    // informational, not errors: keep them in the diagnostics log.
    LaunchedEffect(session?.reading) {
        session?.reading?.warnings.orEmpty().forEach { AppStores.log("info", "usb", it) }
    }

    @Composable
    fun Graph(modifier: Modifier) {
        Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                GraphLegend(editor.curves, Modifier.weight(1f).padding(end = 8.dp))
                if (session != null && dac?.supportsRamApply == true) {
                    CompareButton(usb, session, editor, settings?.liveApply == true, compareHeld) { compareHeld = it }
                }
                GhostButton(onClick = { curvesOpen = true }) { IconLabel("layers", appString(R.string.curves)) }
            }
            ResponseGraph(
                bands = editor.bands,
                preampTenths = editor.preampTenths,
                bypassed = compareHeld,
                graphMode = settings?.graphMode ?: "shape",
                curves = editor.curves,
                dac = dac,
                selected = editor.selected,
                modifier = Modifier.fillMaxSize(),
                drag = BandDrag(
                    snapFrequency = settings?.snapIso != false,
                    onSelect = editor::select,
                    onBegin = editor::beginTransientEdit,
                    onMove = editor::editBandLive,
                    onEnd = editor::endTransientEdit,
                ),
            )
        }
    }

    val showGraph = settings?.showGraph != false
    if (isWideWindow(LocalConfiguration.current)) {
        Row(Modifier.fillMaxSize()) {
            Column(Modifier.weight(1f).fillMaxHeight().padding(start = 20.dp, end = 20.dp, bottom = 12.dp)) {
                DraftBanner(editor)
                if (showGraph) Graph(Modifier.weight(1f))
            }
            EqInspector(editor, dac, wide = true, Modifier.width(INSPECTOR_WIDTH).fillMaxHeight())
        }
    } else {
        // The graph takes what the inspector leaves, so phones show both
        // without scrolling; short windows scroll.
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val page = maxHeight
            var rest by remember { mutableStateOf(440.dp) }
            val density = LocalDensity.current
            Column(Modifier.verticalScroll(scroll).padding(horizontal = 16.dp).padding(bottom = 12.dp)) {
                if (showGraph) Graph(Modifier.height((page - rest - 24.dp).coerceAtLeast(GRAPH_MIN_HEIGHT)))
                Column(
                    Modifier.padding(top = 12.dp).onSizeChanged { rest = with(density) { it.height.toDp() } },
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    DraftBanner(editor)
                    EqInspector(editor, dac, wide = false, Modifier.fillMaxWidth())
                }
            }
        }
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
    if (curvesOpen) {
        CurvesSheet(
            editor, onDismiss = { curvesOpen = false },
            onAddMeasurement = { curvesOpen = false; onOpenTuningSearch() },
        )
    }
}

/** An EQ left over from last time, until it is restored or discarded. */
@Composable
private fun DraftBanner(editor: EditorModel) {
    val draft = editor.pendingDraft ?: return
    Row(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium).background(LocalGlacierColors.current.card)
            .padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Heading(appString(R.string.unfinished_eq_from_last_session))
            Text(
                bandSummary(draft.bands, draft.preampTenths), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        SecondaryButton(onClick = { editor.restorePendingDraft() }) { Text(appString(R.string.restore)) }
        AppIconButton("x", appString(R.string.discard), { editor.discardPendingDraft() })
    }
}

@Composable
internal fun bandSummary(bands: List<Band>, preampTenths: Int): String =
    appString(R.string.band_summary, bands.count { it.enabled }, Parameter.Gain.format(preampTenths) + " dB")

/** Whole-EQ A/B: bypasses every filter on the DAC while held. */
@Composable
private fun CompareButton(
    usb: UsbModel, session: Connection, editor: EditorModel, livePlaying: Boolean, held: Boolean,
    onHeld: (Boolean) -> Unit,
) {
    val context = LocalContext.current
    val canCompare = !session.writing && (livePlaying || session.reading != null)
    val heldState by rememberUpdatedState(held)
    DisposableEffect(session.id) {
        onDispose {
            if (heldState) {
                onHeld(false)
                usb.endCompare(session)
            }
        }
    }
    Box(
        Modifier.height(CONTROL_HEIGHT).widthIn(min = TOUCH_HEIGHT).alpha(if (canCompare || held) 1f else 0.4f)
            .clip(MaterialTheme.shapes.small)
            .background(if (held) LocalGlacierColors.current.selected else Color.Transparent)
            .semantics { contentDescription = resString(context, R.string.compare_hint) }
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
                            session.reading?.let { it.encode(it.bands, it.preampTenths) }
                        }
                        if (canCompare && !heldState && playing != null) {
                            onHeld(true)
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
                                onHeld(false)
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
            }
            .padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(appString(if (held) R.string.compare_held else R.string.compare), style = MaterialTheme.typography.labelLarge)
    }
}

/** The bands, the selected band's values, and the preamp. */
@Composable
private fun EqInspector(editor: EditorModel, dac: Dac?, wide: Boolean, modifier: Modifier) {
    val settings = AppStores.settingsOrNull()
    val maxBands = dac?.numBands ?: 10
    val enabled = editor.bands.indices.filter { editor.bands[it].enabled }
    val selected = editor.selected.coerceIn(0, editor.bands.lastIndex)
    val band = editor.bands[selected]
    val canAdd = enabled.size < editor.bands.size || editor.bands.size < maxBands

    Inspector(wide, modifier.then(if (wide) Modifier.verticalScroll(rememberScrollState()) else Modifier)) {
        Column(Modifier.padding(start = 16.dp, end = 4.dp, top = 6.dp)) {
            Row(Modifier.height(TOUCH_HEIGHT), verticalAlignment = Alignment.CenterVertically) {
                Heading(appString(R.string.filter_bands))
                Spacer(Modifier.width(8.dp))
                Text(
                    "${enabled.size}/${maxOf(maxBands, editor.bands.size)}",
                    style = MaterialTheme.typography.bodySmall.tabular,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.weight(1f))
                if (enabled.isNotEmpty() && canAdd) {
                    AppIconButton("plus", appString(R.string.sem_add_band), { editor.addNextBand(maxBands, dac?.frequency) })
                }
            }
        }
        if (enabled.isEmpty()) {
            EmptyState("sliders-horizontal", appString(R.string.bands_empty)) {
                SecondaryButton(onClick = { editor.addNextBand(maxBands, dac?.frequency) }) {
                    IconLabel("plus", appString(R.string.add_band))
                }
            }
        } else if (wide) {
            Column(Modifier.padding(horizontal = 8.dp).padding(bottom = 8.dp)) {
                enabled.forEach { index ->
                    BandListRow(index, editor.bands[index], index == selected) { editor.select(index) }
                }
            }
        } else {
            BandChips(editor.bands, enabled, selected, editor::select)
        }

        if (band.enabled) {
            InspectorDivider()
            Column(Modifier.padding(horizontal = 16.dp, vertical = 6.dp)) {
                Row(Modifier.height(TOUCH_HEIGHT), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(8.dp).background(LocalGlacierColors.current.band(selected), CircleShape))
                    Spacer(Modifier.width(8.dp))
                    Heading(appString(R.string.band_number, selected + 1), Modifier.weight(1f))
                    AppIconButton(
                        "trash", appString(R.string.remove_band), { editor.disableBand(selected) },
                        Modifier.offset(x = 12.dp),
                    )
                }
                val types = filterTypesFor(dac)
                Row(Modifier.height(TOUCH_HEIGHT), verticalAlignment = Alignment.CenterVertically) {
                    ParameterLabel(appString(R.string.filter))
                    SelectField(
                        label = appString(R.string.sem_filter_type) + ", " + filterTypeLabel(band.type),
                        options = types.map(::filterTypeLabel),
                        selectedIndex = types.indexOf(band.type),
                        onSelect = { editor.editBand(selected, band.copy(type = types[it])) },
                        modifier = Modifier.weight(1f),
                    )
                }
                BandControls(
                    band, dac, snapFrequency = settings?.snapIso != false,
                    onChange = { editor.editBand(selected, it) },
                    onBeginEdit = editor::beginTransientEdit,
                    onLiveEdit = { editor.editBandLive(selected, it) },
                    onEndEdit = editor::endTransientEdit,
                )
            }
        }

        val preamp = dac?.preamp ?: (-160..60)
        if (preamp.first != preamp.last) {
            InspectorDivider()
            PreampRow(editor, preamp, integer = dac?.integerPreamp == true)
        }
    }
}

@Composable
internal fun InspectorDivider() {
    HorizontalDivider(color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.08f))
}

private fun filterTypesFor(dac: Dac?): List<String> {
    val all = filterTypeLabels.map { it.first }
    val supported = dac?.filterTypes?.map(::filterTypeCode).orEmpty()
    return all.filter { it in supported }.ifEmpty { all }
}

/** All bands with their values, one per line, for windows with room beside the graph. */
@Composable
private fun BandListRow(index: Int, band: Band, active: Boolean, onSelect: () -> Unit) {
    val description = bandDescription(index, band)
    val color = if (active) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant
    val style = MaterialTheme.typography.bodySmall.tabular
    Row(
        Modifier.fillMaxWidth().height(38.dp).clip(MaterialTheme.shapes.small)
            .background(if (active) LocalGlacierColors.current.selected else Color.Transparent)
            .selectable(active, role = Role.RadioButton, onClick = onSelect)
            .semantics { contentDescription = description }
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("${index + 1}", Modifier.width(24.dp), style = style, fontWeight = FontWeight.SemiBold, color = LocalGlacierColors.current.band(index))
        Text(filterTypeLabel(band.type), Modifier.weight(1f), style = style, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text("${band.hz} Hz", Modifier.width(74.dp), style = style, color = color, textAlign = TextAlign.End)
        Text(signedGain(band) + " dB", Modifier.width(74.dp), style = style, color = color, textAlign = TextAlign.End)
        Text("Q " + Parameter.Quality.format(band.hundredthsQ), Modifier.width(58.dp), style = style, color = color, textAlign = TextAlign.End)
    }
}

private fun signedGain(band: Band): String =
    (if (band.tenthsDb > 0) "+" else "") + Parameter.Gain.format(band.tenthsDb)

@Composable
private fun bandDescription(index: Int, band: Band): String =
    appString(R.string.sem_band_desc, index + 1, band.hz, Parameter.Gain.format(band.tenthsDb))

/** All bands side by side, for windows without room for a list. */
@Composable
private fun BandChips(bands: List<Band>, shown: List<Int>, selected: Int, onSelect: (Int) -> Unit) {
    val state = rememberLazyListState()
    LaunchedEffect(selected, shown.size) {
        val position = shown.indexOf(selected)
        val visible = state.layoutInfo.visibleItemsInfo
        // The chips at the edges may be cut off, so bring those in too.
        if (position >= 0 && visible.none { it.index == position && it.offset >= 0 && it.offset + it.size <= state.layoutInfo.viewportEndOffset }) {
            state.animateScrollToItem(position)
        }
    }
    LazyRow(
        state = state, contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp), modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
    ) {
        items(shown, key = { it }) { index ->
            val active = index == selected
            val description = bandDescription(index, bands[index])
            Column(
                Modifier.height(48.dp).widthIn(min = 52.dp).clip(MaterialTheme.shapes.small)
                    .background(if (active) LocalGlacierColors.current.selected else Color.Transparent)
                    .selectable(active, role = Role.RadioButton) { onSelect(index) }
                    .semantics { contentDescription = description }
                    .padding(horizontal = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
            ) {
                Text(
                    "${index + 1}", style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold,
                    color = LocalGlacierColors.current.band(index),
                )
                Text(
                    shortFrequency(bands[index].hz), style = MaterialTheme.typography.labelMedium.tabular,
                    color = if (active) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

/** The gain before all bands, with the switch that keeps it at the clip-free level. */
@Composable
private fun PreampRow(editor: EditorModel, limits: IntRange, integer: Boolean) {
    val context = LocalContext.current
    val auto = AppStores.settingsOrNull()?.autoPreamp == true
    val label = appString(R.string.preamp)
    fun rounded(tenths: Int): Int =
        (if (integer) kotlin.math.round(tenths / 10.0).toInt() * 10 else tenths).coerceIn(limits)
    Row(Modifier.padding(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        ParameterRow(
            Parameter.Gain, editor.preampTenths.coerceIn(limits), limits, label = label, sliderEnabled = !auto,
            onChange = {}, onDragStart = editor::beginTransientEdit, onDragEnd = editor::endTransientEdit,
            onDragLive = { editor.editPreampLive(rounded(it)) }, modifier = Modifier.weight(1f),
            valueDialog = { dismiss ->
                ValueDialog(Parameter.Gain, editor.preampTenths, limits, dismiss, label, if (integer) 10 else 1) { raw ->
                    // Typing a preamp takes over from the automatic one.
                    if (auto) AppStores.settingsOrNull()?.updateAutoPreamp(false)
                    val applied = rounded(raw)
                    editor.setPreamp(applied)
                    if (applied != raw) {
                        val wholeDb = (applied / 10).toString().replaceFirst("-", "−")
                        editor.updateMessage(resString(context, R.string.preamp_rounded_whole_db, wholeDb))
                    }
                    dismiss()
                }
            },
        )
        Spacer(Modifier.width(4.dp))
        Box(
            Modifier.height(CONTROL_HEIGHT).widthIn(min = 48.dp).clip(MaterialTheme.shapes.small)
                .background(if (auto) LocalGlacierColors.current.selected else Color.Transparent)
                .toggleable(auto, role = Role.Switch) {
                    AppStores.settingsOrNull()?.updateAutoPreamp(it)
                    if (it) editor.applyAutoPreamp()
                }
                .semantics { contentDescription = resString(context, R.string.sem_auto_preamp) }
                .padding(horizontal = 10.dp),
            contentAlignment = Alignment.Center,
        ) { Text(appString(R.string.auto_preamp), style = MaterialTheme.typography.labelLarge, maxLines = 1) }
    }
}

/** Which measurements and targets the graph shows. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CurvesSheet(editor: EditorModel, onDismiss: () -> Unit, onAddMeasurement: () -> Unit) {
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    val importTarget = rememberImportLauncher { text, name ->
        scope.launch(Dispatchers.IO) {
            val curve = runCatching {
                val title = name?.substringBeforeLast('.')?.takeIf { it.isNotBlank() } ?: "Imported curve"
                Curve(
                    uniqueCurveName(title, editor.curves), CurveKind.TARGET,
                    normalizeCurveAt1k(AppStores.core.parseCurvePoints(text)),
                )
            }
            withContext(Dispatchers.Main) {
                curve.onSuccess(editor::addCurve)
                    .onFailure { editor.updateMessage("Could not import curve: ${it.message}") }
            }
        }
    }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = LocalGlacierColors.current.popover) {
        Column(Modifier.padding(horizontal = 16.dp)) {
            SearchField(query, { query = it }, appString(R.string.search_curves))
            Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                val matches = editor.curves.withIndex().filter { it.value.name.contains(query.trim(), ignoreCase = true) }
                if (matches.isEmpty()) {
                    Text(
                        appString(if (query.isBlank()) R.string.curves_empty else R.string.curves_no_match),
                        Modifier.fillMaxWidth().padding(24.dp), textAlign = TextAlign.Center,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                for ((kind, title) in listOf(CurveKind.MEASUREMENT to R.string.measurements, CurveKind.TARGET to R.string.targets)) {
                    val rows = matches.filter { it.value.kind == kind }
                    if (rows.isEmpty()) continue
                    Text(
                        appString(title), Modifier.padding(start = 8.dp, top = 16.dp, bottom = 4.dp),
                        style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    rows.forEach { (index, curve) -> CurveRow(editor, index, curve) }
                }
            }
            InspectorDivider()
            GhostButton(onClick = onAddMeasurement, Modifier.padding(top = 8.dp)) {
                IconLabel("plus", appString(R.string.sem_add_measurement))
            }
            GhostButton(onClick = importTarget, Modifier.padding(bottom = 16.dp)) {
                IconLabel("upload", appString(R.string.import_target_file))
            }
        }
    }
}

@Composable
private fun CurveRow(editor: EditorModel, index: Int, curve: Curve) {
    val colors = MaterialTheme.colorScheme
    val dot = if (curve.kind == CurveKind.TARGET) colors.onSurfaceVariant else LocalGlacierColors.current.band(curve.colorIndex)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).height(TOUCH_HEIGHT).clip(MaterialTheme.shapes.small)
                .toggleable(curve.visible, role = Role.Checkbox) { editor.setCurveVisible(index, it) }
                .padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                Modifier.size(20.dp).background(
                    if (curve.visible) colors.primaryContainer else LocalGlacierColors.current.field, RoundedCornerShape(5.dp),
                ),
                contentAlignment = Alignment.Center,
            ) { if (curve.visible) AppIcon("check", size = 14.dp, tint = colors.onPrimaryContainer) }
            Box(Modifier.size(7.dp).background(dot, CircleShape))
            Text(curve.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (!editor.isBuiltIn(curve)) {
            AppIconButton("trash", appString(R.string.sem_delete_curve, curve.name), { editor.removeCurve(index) })
        }
    }
}

@Composable
internal fun SaveToDacDialog(
    dac: Dac, verify: Boolean, onDismiss: () -> Unit, onConfirm: (Int) -> Unit,
) {
    var slot by remember { mutableStateOf(-1) }
    AppDialog(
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
            PrimaryButton(enabled = dac.slots.isEmpty() || slot in dac.slots, onClick = { onConfirm(slot) }) {
                Text(appString(R.string.save))
            }
        },
        dismissButton = { SecondaryButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}
