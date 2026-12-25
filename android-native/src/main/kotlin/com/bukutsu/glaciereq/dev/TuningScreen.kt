package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import kotlin.math.log10

private const val ONLINE_DB_URL =
    "https://raw.githubusercontent.com/PEQHUB/Squig-Rank/main/public/data/curves.json"

// Same ceiling as the original app.
private const val ONLINE_DB_MAX_BYTES = 64L * 1024 * 1024

private fun normalizeAt1k(points: List<Pair<Double, Double>>): List<Pair<Double, Double>> {
    if (points.size < 2) return points
    var reference = points.first().second
    for (i in 1 until points.size) {
        if (points[i].first >= 1000.0) {
            val first = points[i - 1]
            val second = points[i]
            val span = log10(second.first) - log10(first.first)
            reference = if (span > 0) {
                first.second + (second.second - first.second) * (log10(1000.0) - log10(first.first)) / span
            } else first.second
            break
        }
    }
    return points.map { it.first to it.second - reference }
}

@Composable
internal fun TuningScreen(
    usb: UsbModel, editor: EditorModel, onUseInEditor: () -> Unit,
    startInSearch: Boolean = false, onConsumeStartSearch: () -> Unit = {},
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val dac = usb.current?.dac
    val measurements = editor.curves.filter { it.kind == CurveKind.MEASUREMENT }
    val targets = editor.curves.filter { it.kind == CurveKind.TARGET }

    var measurementName by rememberSaveable { mutableStateOf<String?>(null) }
    var targetName by rememberSaveable { mutableStateOf<String?>(null) }
    var bands by rememberSaveable { mutableIntStateOfCompat(dac?.numBands ?: 10) }
    var smoothIndex by rememberSaveable { mutableIntStateOfCompat(0) }
    var stepsIndex by rememberSaveable { mutableIntStateOfCompat(2) }
    var rateIndex by rememberSaveable { mutableIntStateOfCompat(2) }
    var advanced by rememberSaveable { mutableStateOf(false) }

    var onlineBusy by remember { mutableStateOf(false) }
    var downloadPercent by remember { mutableStateOf<Float?>(null) }
    var onlineReady by remember { mutableStateOf(File(context.filesDir, "curves.json").exists()) }
    var onlineQuery by rememberSaveable { mutableStateOf("") }
    var debouncedQuery by remember { mutableStateOf("") }
    var loadingIndex by remember { mutableStateOf(false) }
    var indexVersion by remember { mutableIntStateOfCompat(0) }
    var searchResults by remember { mutableStateOf(emptyList<OnlineDevice>()) }
    var searchTotal by remember { mutableIntStateOfCompat(0) }
    var owners by remember { mutableStateOf(emptyList<String>()) }
    var selectedOwner by rememberSaveable { mutableStateOf("") }
    var addingId by remember { mutableStateOf<String?>(null) }
    var showClearConfirm by remember { mutableStateOf(false) }
    var onlineMessage by remember { mutableStateOf("") }

    fun downloadDatabase() {
        onlineBusy = true
        downloadPercent = null
        onlineMessage = "Downloading the measurement database…"
        scope.launch(Dispatchers.IO) {
            val result = runCatching {
                val connection = URL(ONLINE_DB_URL).openConnection() as HttpURLConnection
                connection.connectTimeout = 15000
                connection.readTimeout = 60000
                val total = connection.contentLengthLong.takeIf { it > 0 }
                val target = File(context.filesDir, "curves.json")
                val tmp = File(context.filesDir, "curves.json.tmp")
                var downloadedBytes = 0L
                connection.inputStream.use { input ->
                    tmp.outputStream().use { out ->
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            val count = input.read(buffer)
                            if (count == -1) break
                            out.write(buffer, 0, count)
                            downloadedBytes += count
                            check(downloadedBytes <= ONLINE_DB_MAX_BYTES) {
                                "The database is larger than 64 MB"
                            }
                            if (total != null) {
                                val percent = downloadedBytes.toFloat() / total
                                withContext(Dispatchers.Main) { downloadPercent = percent }
                            }
                        }
                    }
                }
                val parsed = parseOnlineDatabase(JSONObject(tmp.readText()))
                check(parsed.isNotEmpty()) { "The database contains no usable measurements" }
                if (!tmp.renameTo(target)) {
                    tmp.copyTo(target, overwrite = true)
                    tmp.delete()
                }
                parsed.size
            }
            withContext(Dispatchers.Main) {
                onlineBusy = false
                downloadPercent = null
                result.onSuccess { count ->
                    onlineReady = true
                    indexVersion++
                    onlineMessage = "Database downloaded ($count curves). Search below."
                }.onFailure { onlineMessage = "Download failed: ${it.message}" }
            }
        }
    }

    LaunchedEffect(onlineReady, indexVersion) {
        if (!onlineReady) return@LaunchedEffect
        loadingIndex = true
        val loaded = withContext(Dispatchers.IO) {
            runCatching {
                val database = JSONObject(File(context.filesDir, "curves.json").readText())
                val freqs = database.getJSONObject("meta").getJSONArray("frequencies")
                Triple(
                    parseOnlineDatabase(database),
                    database,
                    List(freqs.length()) { freqs.getDouble(it) },
                )
            }
        }
        loadingIndex = false
        loaded.onSuccess { (parsedDevices, database, freqs) ->
            editor.onlineDevices = parsedDevices
            editor.onlineDatabaseJson = database
            editor.onlineFrequencies = freqs
        }.onFailure {
            editor.onlineDevices = emptyList()
            runCatching { File(context.filesDir, "curves.json").delete() }
            onlineReady = false
            onlineMessage = "The saved database was unreadable and was removed. Download it again. (" + it.message + ")"
        }
    }

    LaunchedEffect(onlineQuery) {
        delay(150)
        debouncedQuery = onlineQuery
    }

    LaunchedEffect(debouncedQuery, selectedOwner, editor.onlineDevices) {
        if (editor.onlineDevices.isEmpty()) {
            searchResults = emptyList()
            searchTotal = 0
            owners = emptyList()
            return@LaunchedEffect
        }
        val (results, total, own) = withContext(Dispatchers.Default) {
            findOnlineMeasurements(editor.onlineDevices, debouncedQuery, selectedOwner.ifEmpty { null })
        }
        searchResults = results
        searchTotal = total
        owners = own
    }

    LaunchedEffect(owners) {
        if (selectedOwner.isNotEmpty() && selectedOwner !in owners) selectedOwner = ""
    }

    fun addOnline(device: OnlineDevice, onLoaded: () -> Unit = {}) {
        if (addingId != null || device.id in editor.onlineAddedIds) return
        addingId = device.id
        scope.launch(Dispatchers.IO) {
            val result = runCatching {
                val database = editor.onlineDatabaseJson
                    ?: JSONObject(File(context.filesDir, "curves.json").readText())
                val freqs = editor.onlineFrequencies.ifEmpty {
                    val array = database.getJSONObject("meta").getJSONArray("frequencies")
                    List(array.length()) { array.getDouble(it) }
                }
                val values = database.getJSONObject("curves").getJSONObject(device.id).getJSONArray("d")
                val points = List(minOf(freqs.size, values.length())) { index ->
                    freqs[index] to values.getDouble(index)
                }.filter { it.first in 20.0..20000.0 }
                Curve(device.displayName, CurveKind.MEASUREMENT, normalizeAt1k(points))
            }
            withContext(Dispatchers.Main) {
                addingId = null
                result.onSuccess { curve ->
                    editor.addCurve(curve)
                    measurementName = curve.name
                    editor.onlineAddedIds = editor.onlineAddedIds + device.id
                    onLoaded()
                }.onFailure { onlineMessage = "Could not load curve: ${it.message}" }
            }
        }
    }

    var importKind by remember { mutableStateOf(CurveKind.MEASUREMENT) }
    val importFile = rememberImportLauncher { text, name ->
        scope.launch(Dispatchers.IO) {
            val curve = runCatching {
                Curve(uniqueCurveName(name?.substringBeforeLast('.')?.takeIf { it.isNotBlank() } ?: "Imported curve", editor.curves), importKind, AppStores.core.parseCurvePoints(text).let { pts -> if (importKind == CurveKind.TARGET) normalizeCurveAt1k(pts) else pts })
            }
            withContext(Dispatchers.Main) {
                curve.onSuccess {
                    editor.addCurve(it)
                    if (importKind == CurveKind.MEASUREMENT) measurementName = it.name else targetName = it.name
                }.onFailure { editor.updateMessage("Could not import curve: ${it.message}") }
            }
        }
    }

    val maxBands = dac?.numBands ?: 10
    val chosenRate = listOf(44100.0, 48000.0, 96000.0)[rateIndex]
    val effectiveRate = dac?.sampleRate ?: chosenRate
    val measurement = measurements.firstOrNull { it.name == measurementName }
    val target = targets.firstOrNull { it.name == targetName } ?: targets.firstOrNull()
    val stepsOptions = listOf(500, 1000, 2000, 3000, 5000)

    fun generate() {
        val meas = measurement ?: return
        val targ = target ?: return
        val smooth = listOf("IE", "OE", "None")[smoothIndex]
        val steps = stepsOptions[stepsIndex]
        editor.runTuning {
            withContext(Dispatchers.IO) {
                AppStores.core.autoEq(dac, meas.points, targ.points, bands, steps, smooth, effectiveRate)
            }
        }
    }

    var showSearch by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(startInSearch) {
        if (startInSearch) {
            showSearch = true
            onConsumeStartSearch()
        }
    }
    var prevTuningInputs by remember { mutableStateOf<List<Any?>?>(null) }
    LaunchedEffect(measurementName, targetName, bands, stepsIndex, smoothIndex, rateIndex, maxBands, effectiveRate) {
        val inputs = listOf(measurementName, targetName, bands, stepsIndex, smoothIndex, rateIndex, maxBands, effectiveRate)
        val previous = prevTuningInputs
        prevTuningInputs = inputs
        if (previous != null && previous != inputs) {
            editor.tuningGenerated = null
            editor.tuningToken++
        }
    }

    @Composable
    fun Graph(modifier: Modifier) {
        val curves = listOfNotNull(target?.copy(visible = true), measurement?.copy(visible = true))
        Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            GraphLegend(curves)
            ResponseGraph(
                bands = editor.tuningGenerated?.bands ?: emptyList(),
                preampTenths = editor.tuningGenerated?.preampTenths ?: 0,
                graphMode = "shape", curves = curves, dac = dac, modifier = Modifier.fillMaxSize(),
                description = "Measured ${measurement?.name ?: "none"}, target ${target?.name ?: "none"}" +
                    if (editor.tuningGenerated != null) ", predicted EQ" else "",
            )
        }
    }

    @Composable
    fun Setup(wide: Boolean, modifier: Modifier) {
        Inspector(wide, modifier.then(if (wide) Modifier.verticalScroll(rememberScrollState()) else Modifier)) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Heading(appString(R.string.headphones))
                ValueField(
                    onClick = { showSearch = true }, modifier = Modifier.fillMaxWidth(),
                    label = appString(R.string.sem_choose_headphones) + ", " + (measurement?.name ?: ""),
                ) {
                    AppIcon("search", size = 16.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Spacer(Modifier.width(8.dp))
                    Text(
                        measurement?.name ?: appString(R.string.sem_choose_headphones), maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        color = if (measurement == null) MaterialTheme.colorScheme.onSurfaceVariant
                        else MaterialTheme.colorScheme.onSurface,
                    )
                }
                Spacer(Modifier.height(4.dp))
                Heading(appString(R.string.target))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    SelectField(
                        appString(R.string.sem_choose_target), targets.map { it.name },
                        targets.indexOfFirst { it.name == target?.name }, { targetName = targets[it].name },
                        Modifier.weight(1f), placeholder = appString(R.string.sem_choose_target),
                    )
                    AppIconButton(
                        "upload", appString(R.string.import_target_file),
                        { importKind = CurveKind.TARGET; importFile() }, Modifier.offset(x = 8.dp),
                    )
                }
                Row(Modifier.heightIn(min = 56.dp), verticalAlignment = Alignment.CenterVertically) {
                    Heading(appString(R.string.filter_bands), Modifier.weight(1f))
                    Row(
                        Modifier.background(LocalGlacierColors.current.field, MaterialTheme.shapes.small),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        AppIconButton("minus", appString(R.string.sem_fewer_bands), { bands-- }, enabled = bands > 1)
                        Text(
                            "$bands", Modifier.width(28.dp), textAlign = TextAlign.Center,
                            style = MaterialTheme.typography.labelLarge.tabular,
                        )
                        AppIconButton("plus", appString(R.string.sem_more_bands), { bands++ }, enabled = bands < maxBands)
                    }
                }
                Row(
                    Modifier.fillMaxWidth().height(TOUCH_HEIGHT).clip(MaterialTheme.shapes.small)
                        .clickable(role = Role.Button) { advanced = !advanced }
                        .semantics { stateDescription = if (advanced) "Expanded" else "Collapsed" },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        appString(R.string.advanced), Modifier.weight(1f), style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    AppIcon(
                        if (advanced) "chevron-up" else "chevron-down", size = 16.dp,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (advanced) {
                    DividedColumn {
                        ChoiceRow("Treble smoothing", listOf("In-ear", "Over-ear", "Off"), smoothIndex) { smoothIndex = it }
                        ChoiceRow(
                            "Optimizer", listOf("500 (fast)", "1,000", "2,000 (standard)", "3,000", "5,000 (extended)"),
                            stepsIndex, help = appString(R.string.more_steps_fit_more_precisely_but_take_longer),
                        ) { stepsIndex = it }
                        if (dac == null) {
                            ChoiceRow(
                                appString(R.string.sample_rate), listOf("44.1 kHz", "48 kHz", "96 kHz"), rateIndex,
                                help = appString(R.string.must_match_the_dsp_sample_rate_your_eq_will_play),
                            ) { rateIndex = it }
                        } else {
                            SettingRow(appString(R.string.sample_rate)) { Text("${(dac.sampleRate / 1000).toInt()} kHz") }
                        }
                    }
                }
                Spacer(Modifier.height(4.dp))
                val result = editor.tuningGenerated
                if (result == null) {
                    PrimaryButton(
                        onClick = { generate() }, modifier = Modifier.fillMaxWidth(),
                        enabled = measurement != null && target != null && !editor.tuningGenerating,
                    ) {
                        if (editor.tuningGenerating) {
                            CircularProgressIndicator(
                                Modifier.size(16.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                            Spacer(Modifier.width(8.dp))
                        }
                        Text(if (editor.tuningGenerating) "Generating…" else "Generate EQ")
                    }
                } else {
                    result.warnings.forEach { warning ->
                        Text(warning, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                    }
                    Text(
                        bandSummary(result.bands, result.preampTenths), style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        PrimaryButton(
                            onClick = {
                                editor.loadReading(result)
                                editor.updateMessage("Generated EQ loaded into the editor.")
                                onUseInEditor()
                            },
                            modifier = Modifier.weight(1f),
                        ) { Text(appString(R.string.use_in_editor)) }
                        SecondaryButton(onClick = { editor.tuningGenerated = null }) { Text(appString(R.string.discard)) }
                    }
                }
            }
        }
    }

    if (isWideWindow(LocalConfiguration.current)) {
        Row(Modifier.fillMaxSize()) {
            Graph(Modifier.weight(1f).fillMaxHeight().padding(start = 20.dp, end = 20.dp, bottom = 12.dp))
            Setup(wide = true, Modifier.width(INSPECTOR_WIDTH).fillMaxHeight())
        }
    } else {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Graph(Modifier.fillMaxWidth().height(260.dp))
            Setup(wide = false, Modifier.fillMaxWidth())
        }
    }

    if (showSearch) {
        MeasurementSheet(
            onDismiss = { showSearch = false }, query = onlineQuery, onQuery = { onlineQuery = it },
            searchable = onlineReady,
            status = when {
                onlineMessage.isNotEmpty() -> onlineMessage
                loadingIndex -> "Loading the search index…"
                debouncedQuery.isNotBlank() && searchTotal > ONLINE_RESULT_LIMIT ->
                    "Showing $ONLINE_RESULT_LIMIT of $searchTotal matches. Narrow your search to see more."
                else -> null
            },
            owners = owners, selectedOwner = selectedOwner, onOwner = { selectedOwner = it },
        ) {
            if (!onlineReady) {
                item {
                    EmptyState(
                        "download", "Download measurement database", body = "About 16 MB, once. Works offline afterwards.",
                    ) {
                        PrimaryButton(onClick = { downloadDatabase() }, enabled = !onlineBusy) {
                            Text(appString(R.string.download))
                        }
                        if (onlineBusy) {
                            val percent = downloadPercent
                            if (percent != null) LinearProgressIndicator(progress = { percent }, Modifier.fillMaxWidth())
                            else LinearProgressIndicator(Modifier.fillMaxWidth())
                        }
                    }
                }
            }
            if (debouncedQuery.isBlank() || !onlineReady) {
                itemsIndexed(measurements, key = { index, curve -> curve.name + "#" + index }) { _, curve ->
                    MeasurementRow(curve.name, null, chosen = curve.name == measurementName) {
                        measurementName = curve.name
                        showSearch = false
                    }
                }
                item {
                    GhostButton(onClick = { importKind = CurveKind.MEASUREMENT; importFile() }) {
                        IconLabel("upload", appString(R.string.import_measurement_file))
                    }
                    if (onlineReady) {
                        GhostButton(onClick = { showClearConfirm = true }) {
                            IconLabel("trash", appString(R.string.delete_downloaded_database))
                        }
                    }
                }
            } else {
                if (searchResults.isEmpty() && !loadingIndex) item { EmptyState("search", "No matching measurements") }
                items(searchResults, key = { it.id }) { device ->
                    MeasurementRow(
                        device.displayName, measurementDetails(device), chosen = device.id in editor.onlineAddedIds,
                        busy = addingId == device.id,
                    ) {
                        if (device.id in editor.onlineAddedIds) {
                            measurementName = device.displayName
                            showSearch = false
                        } else {
                            addOnline(device) { showSearch = false }
                        }
                    }
                }
            }
        }
    }

    if (showClearConfirm) {
        ConfirmDialog(
            title = "Clear cached database?",
            body = "Clear the cached measurement database (~16 MB)? Added curves are retained.",
            confirmLabel = "Clear cache",
            onDismiss = { showClearConfirm = false },
            onConfirm = {
                showClearConfirm = false
                File(context.filesDir, "curves.json").delete()
                editor.onlineDevices = emptyList()
                editor.onlineDatabaseJson = null
                editor.onlineFrequencies = emptyList()
                searchResults = emptyList()
                searchTotal = 0
                owners = emptyList()
                selectedOwner = ""
                onlineReady = false
                onlineMessage = "Database cache cleared. Download it again to search."
            },
        )
    }
}

/** Finds headphones among stored measurements and the downloaded database. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MeasurementSheet(
    onDismiss: () -> Unit, query: String, onQuery: (String) -> Unit, searchable: Boolean, status: String?,
    owners: List<String>, selectedOwner: String, onOwner: (String) -> Unit, results: LazyListScope.() -> Unit,
) {
    ModalBottomSheet(
        onDismissRequest = onDismiss, containerColor = LocalGlacierColors.current.popover,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(Modifier.fillMaxSize().padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (searchable) {
                SearchField(query, onQuery, appString(R.string.search_headphones))
                if (query.isNotBlank() && owners.size > 1) {
                    val all = appString(R.string.measurement_owner)
                    SelectField(all, listOf(all) + owners, owners.indexOf(selectedOwner) + 1, { onOwner(if (it == 0) "" else owners[it - 1]) })
                }
            }
            if (status != null) {
                Text(
                    status, Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(bottom = 16.dp), content = results)
        }
    }
}

@Composable
private fun MeasurementRow(name: String, details: String?, chosen: Boolean, busy: Boolean = false, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).clip(MaterialTheme.shapes.small)
            .clickable(enabled = !busy, role = Role.Button, onClick = onClick).padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (details != null) {
                Text(
                    details, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (busy) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
        else if (chosen) AppIcon("check")
    }
}

/** Who measured it, and how it ranks among measurements of the same headphones. */
private fun measurementDetails(device: OnlineDevice): String = listOfNotNull(
    device.source,
    device.quality?.let { "${pickLabel(it)}#${it.rank} of ${it.of}" },
    device.price?.let { price -> if (price % 1.0 == 0.0) "$${price.toInt()}" else "$$price" },
).joinToString(", ")

internal fun uniqueCurveName(base: String, existing: List<Curve>): String {
    if (existing.none { it.name == base }) return base
    var n = 2
    while (existing.any { it.name == "$base ($n)" }) n++
    return "$base ($n)"
}
