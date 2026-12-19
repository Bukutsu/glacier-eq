package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.geometry.Offset
import androidx.compose.foundation.Canvas
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.HourglassEmpty
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TuningScreen(usb: UsbModel, editor: EditorModel, onBack: () -> Unit, onUseInEditor: () -> Unit) {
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
    var rateIndex by rememberSaveable { mutableIntStateOfCompat(1) }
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
                            if (total != null) {
                                val percent = downloadedBytes.toFloat() / total
                                withContext(Dispatchers.Main) { downloadPercent = percent }
                            }
                        }
                    }
                }
                if (!tmp.renameTo(target)) {
                    tmp.copyTo(target, overwrite = true)
                    tmp.delete()
                }
                JSONObject(target.readText()).getJSONObject("curves").length()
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
            onlineMessage = "Could not load the search index: ${it.message}"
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
    val stepsLabels = listOf("Fast (500 steps)", "1000 steps", "Standard (2000 steps)", "3000 steps", "Extended (5000 steps)")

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

    val tuningScroll = rememberSaveable(saver = ScrollState.Saver) { ScrollState(0) }
    var showSearch by rememberSaveable { mutableStateOf(false) }
    val tuningSnackbar = remember { SnackbarHostState() }
    LaunchedEffect(editor.message) {
        if (editor.message.isNotEmpty()) {
            val text = editor.message
            editor.updateMessage("")
            tuningSnackbar.showSnackbar(text)
        }
    }
    var showTargetSheet by remember { mutableStateOf(false) }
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

    BackHandler(enabled = showSearch) { showSearch = false }

    Box(Modifier.fillMaxSize()) {

    if (showSearch) {
        Column(Modifier.fillMaxSize()) {
            TopAppBar(
                title = { Text("Search measurements") },
                navigationIcon = {
                    IconButton(onClick = { showSearch = false }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                    }
                },
            )
            Column(
                Modifier.weight(1f).imePadding().verticalScroll(rememberScrollState())
                    .padding(horizontal = 16.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("On this device", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                measurements.forEach { curve ->
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 48.dp)
                            .clickable { measurementName = curve.name; showSearch = false },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(curve.name, Modifier.weight(1f))
                        if (curve.name == measurementName) Icon(Icons.Filled.Check, contentDescription = null)
                    }
                }
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 48.dp)
                        .clickable { importKind = CurveKind.MEASUREMENT; importFile() },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Import measurement file…", Modifier.weight(1f))
                    Icon(Icons.Filled.KeyboardArrowRight, contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                HorizontalDivider()
            Text(
                "Search headphone measurements from the Squig-Rank database. " +
                    "Downloads once (about 16 MB), then available offline.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (onlineMessage.isNotEmpty()) {
                Text(onlineMessage, style = MaterialTheme.typography.bodySmall)
            }
            if (!onlineReady) {
                Button(onClick = { downloadDatabase() }, enabled = !onlineBusy,
                    modifier = Modifier.heightIn(min = 48.dp)) {
                    Text("Download measurement database")
                }
            }
            if (onlineBusy) {
                val percent = downloadPercent
                if (percent != null) {
                    LinearProgressIndicator(progress = { percent }, modifier = Modifier.fillMaxWidth())
                } else {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                }
            }
            if (onlineReady) {
                OutlinedTextField(
                    value = onlineQuery,
                    onValueChange = { onlineQuery = it },
                    label = { Text("Search measurements") },
                    placeholder = { Text("For example, HD 600") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (owners.isNotEmpty()) {
                    var ownerExpanded by remember { mutableStateOf(false) }
                    ExposedDropdownMenuBox(expanded = ownerExpanded, onExpandedChange = { ownerExpanded = it }) {
                        OutlinedTextField(
                            value = selectedOwner.ifEmpty { "All owners" },
                            onValueChange = {},
                            readOnly = true,
                            label = { Text("Measurement owner") },
                            trailingIcon = {
                                ExposedDropdownMenuDefaults.TrailingIcon(expanded = ownerExpanded)
                            },
                            modifier = Modifier.fillMaxWidth()
                                .menuAnchor(MenuAnchorType.PrimaryNotEditable)
                                .semantics { contentDescription = "Measurement owner picker" },
                            singleLine = true,
                        )
                        ExposedDropdownMenu(
                            expanded = ownerExpanded,
                            onDismissRequest = { ownerExpanded = false },
                        ) {
                            DropdownMenuItem(
                                text = { Text("All owners") },
                                onClick = { selectedOwner = ""; ownerExpanded = false },
                            )
                            owners.forEach { owner ->
                                DropdownMenuItem(
                                    text = { Text(owner) },
                                    onClick = { selectedOwner = owner; ownerExpanded = false },
                                )
                            }
                        }
                    }
                }
                val searchPending = onlineQuery.trim().lowercase() != debouncedQuery.trim().lowercase()
                Text(
                    when {
                        loadingIndex -> "Loading the search index…"
                        searchPending -> "Searching…"
                        debouncedQuery.isBlank() -> "Search by brand or model name"
                        searchTotal == 0 -> "No matching measurements"
                        searchTotal > ONLINE_RESULT_LIMIT ->
                            "Showing $ONLINE_RESULT_LIMIT of $searchTotal matches. Narrow your search to see more."
                        searchTotal == 1 -> "1 measurement found."
                        else -> "$searchTotal measurements found."
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
                when {
                    loadingIndex -> {
                        // The status line above already announces index loading.
                    }
                    searchPending -> {
                        Box(
                            Modifier.fillMaxWidth().padding(vertical = 24.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                "Searching measurements…",
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    debouncedQuery.isBlank() -> {
                        Column(
                            Modifier.fillMaxWidth().padding(vertical = 24.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Icon(
                                Icons.Filled.Search,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(32.dp),
                            )
                            Spacer(Modifier.height(8.dp))
                            Text("Search headphone measurements",
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text("Search the measurements in the offline database.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    searchResults.isEmpty() -> {
                        Column(
                            Modifier.fillMaxWidth().padding(vertical = 24.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Text("No measurements found",
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text("Try a shorter name or check the spelling.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    else -> {
                        if (searchResults.any { it.quality != null }) {
                            Text(
                                "Measurements of the same headphones are ranked by how closely they " +
                                    "agree with the others and how clean they are. Pick the top one.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(vertical = 8.dp),
                            )
                        }
                        searchResults.forEach { device ->
                            val added = device.id in editor.onlineAddedIds
                            val adding = addingId == device.id
                            Row(
                                Modifier.fillMaxWidth().padding(vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(Modifier.weight(1f)) {
                                    Text(device.displayName, style = MaterialTheme.typography.titleSmall,
                                        fontWeight = FontWeight.SemiBold)
                                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                        Text("Measurement owner: ${device.source}",
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                                        device.quality?.let { quality ->
                                            Text(
                                                "${pickLabel(quality)}#${quality.rank} of ${quality.of}",
                                                style = MaterialTheme.typography.bodySmall,
                                                color = when {
                                                    quality.confident && quality.agreement > UNUSUAL_AGREEMENT_DB ->
                                                        MaterialTheme.colorScheme.tertiary
                                                    quality.confident && quality.rank <= 3 ->
                                                        MaterialTheme.colorScheme.primary
                                                    else -> MaterialTheme.colorScheme.onSurfaceVariant
                                                },
                                                fontWeight = FontWeight.Medium,
                                            )
                                        }
                                        device.price?.let { price ->
                                            Text(
                                                if (price == price.toInt().toDouble()) "$${price.toInt()}" else "$$price",
                                                style = MaterialTheme.typography.bodySmall,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            )
                                        }
                                    }
                                }
                                Button(
                                    onClick = { addOnline(device) { showSearch = false } },
                                    enabled = !added && addingId == null,
                                    modifier = Modifier.heightIn(min = 48.dp).semantics {
                                        contentDescription = if (added) "Added ${device.displayName}"
                                        else "Add measurement ${device.displayName}"
                                    },
                                ) {
                                    Icon(
                                        when {
                                            added -> Icons.Filled.Check
                                            adding -> Icons.Filled.HourglassEmpty
                                            else -> Icons.Filled.Add
                                        },
                                        contentDescription = null,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Spacer(Modifier.width(6.dp))
                                    Text(if (added) "Added" else if (adding) "Adding…" else "Add")
                                }
                            }
                            HorizontalDivider()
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
        }
    } else {
    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("Tune headphones") },
            navigationIcon = {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                }
            },
        )
        Box(Modifier.fillMaxWidth().height(if (LocalConfiguration.current.screenHeightDp < 500) 140.dp else 220.dp).padding(horizontal = 16.dp)) {
            ResponseGraph(
                bands = editor.tuningGenerated?.bands ?: emptyList(),
                preampTenths = editor.tuningGenerated?.preampTenths ?: 0,
                bypassed = editor.tuningGenerated == null,
                graphMode = "shape",
                curves = listOfNotNull(measurement?.copy(visible = true), target?.copy(visible = true)),
                dac = dac,
                selected = -1,
                canvasModifier = Modifier.fillMaxSize(),
                interactive = false,
                onSelectBand = {},
                snapFrequency = false,
                onBeginBandDrag = {},
                onBandDragLive = { _, _ -> },
                onEndBandDrag = {},
            )
            if (measurement == null) {
                Text(
                    "Choose a measurement to see its frequency response.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.align(Alignment.Center).padding(horizontal = 24.dp),
                )
            }
        }
        if (measurement != null) {
            Row(
                Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                LegendSwatch("Measured", MaterialTheme.colorScheme.tertiary, dashed = true, dotted = false)
                if (editor.tuningGenerated != null) LegendSwatch("Predicted", MaterialTheme.colorScheme.tertiary, dashed = false, dotted = false)
                if (editor.tuningGenerated != null) LegendSwatch("EQ", MaterialTheme.colorScheme.primary, dashed = false, dotted = false)
                LegendSwatch("Target", MaterialTheme.colorScheme.secondary, dashed = false, dotted = true)
            }
        }
        Column(
            Modifier.weight(1f).verticalScroll(tuningScroll)
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("Your headphones", style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Row(
                Modifier.fillMaxWidth().heightIn(min = 56.dp)
                    .clickable { showSearch = true }
                    .padding(vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(measurement?.name ?: "Search measurements", Modifier.weight(1f),
                    style = MaterialTheme.typography.titleMedium)
                Icon(Icons.Filled.KeyboardArrowRight, contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Text("Target", style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            Row(
                Modifier.fillMaxWidth().heightIn(min = 56.dp)
                    .clickable { showTargetSheet = true }
                    .padding(vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(target?.name ?: "Choose target", Modifier.weight(1f),
                    style = MaterialTheme.typography.titleMedium)
                Icon(Icons.Filled.KeyboardArrowRight, contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            HorizontalDivider(Modifier.padding(vertical = 4.dp))
            Text("Fit options", style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Filter bands", Modifier.weight(1f))
                Text("$bands of $maxBands", style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Slider(
                value = bands.toFloat(),
                onValueChange = { bands = it.toInt().coerceIn(1, maxBands) },
                valueRange = 1f..maxBands.toFloat(),
                steps = if (maxBands > 2) maxBands - 2 else 0,
                modifier = Modifier.fillMaxWidth().semantics {
                    contentDescription = "Filter bands"
                    stateDescription = "$bands of $maxBands"
                },
            )
            if (dac != null && bands < dac.numBands) {
                Text("Fewer bands than your DAC supports — the fit will be rougher.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }

            Row(
                Modifier.fillMaxWidth().clickable { advanced = !advanced }.padding(vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Advanced settings", Modifier.weight(1f))
                Icon(
                    Icons.Filled.KeyboardArrowDown,
                    contentDescription = if (advanced) "Hide advanced settings" else "Show advanced settings",
                    modifier = Modifier.graphicsLayer(rotationZ = if (advanced) 180f else 0f),
                )
            }
            if (advanced) {
                Text("Treble smoothing", style = MaterialTheme.typography.labelLarge)
                ChipRow(listOf("In-ear", "Over-ear", "Off"), smoothIndex) { smoothIndex = it }
                Text("Optimizer steps", style = MaterialTheme.typography.labelLarge)
                ChipRow(listOf("500", "1000", "2000", "3000", "5000"), stepsIndex) { stepsIndex = it }
                Text(stepsLabels[stepsIndex], color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(
                    "More steps fit more precisely but take longer.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (dac == null) {
                    Text("Sample rate", style = MaterialTheme.typography.labelLarge)
                    ChipRow(listOf("44.1 kHz", "48 kHz", "96 kHz"), rateIndex) { rateIndex = it }
                    Text("Must match the DSP sample rate your EQ will play at.",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                } else {
                    Row {
                        Text("Sample rate: ", color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text("${(dac.sampleRate / 1000).toInt()} kHz (from your DAC)")
                    }
                }
            }
            editor.tuningGenerated?.let { result ->
                Text("${result.bands.size} bands · preamp ${Parameter.Gain.format(result.preampTenths)} dB")
                result.warnings.forEach { Text(it, color = MaterialTheme.colorScheme.error) }
                Text("Preview only — your current EQ is unchanged until you use it.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Spacer(Modifier.height(16.dp))
        }
        Surface(color = MaterialTheme.colorScheme.surfaceContainer, shadowElevation = 3.dp,
            modifier = Modifier.navigationBarsPadding()) {
            Row(
                Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    when {
                        editor.tuningGenerated != null -> "Applying replaces the editor EQ."
                        measurement == null -> "Add a measurement to continue."
                        target == null -> "Add a target curve to continue."
                        else -> "Generate an EQ fitted to your DAC."
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.width(12.dp))
                val generatedNow = editor.tuningGenerated
                if (generatedNow != null) {
                    TextButton(onClick = { editor.tuningGenerated = null }) { Text("Discard") }
                    Spacer(Modifier.width(8.dp))
                    Button(
                        onClick = {
                            editor.loadReading(generatedNow)
                            editor.updateMessage("Generated EQ loaded into the editor.")
                            onUseInEditor()
                        },
                        modifier = Modifier.heightIn(min = 48.dp),
                    ) { Text("Use in editor") }
                } else {
                    Button(
                        onClick = { generate() },
                        enabled = measurement != null && target != null && !editor.tuningGenerating,
                        modifier = Modifier.heightIn(min = 48.dp),
                    ) {
                        if (editor.tuningGenerating) {
                            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            Spacer(Modifier.width(8.dp))
                        }
                        Text(if (editor.tuningGenerating) "Generating…" else "Generate EQ")
                    }
                }
            }
        }
    }

    }

    if (showTargetSheet) {
        ModalBottomSheet(onDismissRequest = { showTargetSheet = false }) {
            Column(Modifier.heightIn(max = 480.dp).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp)) {
                Text("Choose target", style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold)
                targets.forEach { curve ->
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 48.dp)
                            .clickable { targetName = curve.name; showTargetSheet = false },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(curve.name, Modifier.weight(1f))
                        if (curve.name == target?.name) Icon(Icons.Filled.Check, contentDescription = null)
                    }
                }
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 48.dp)
                        .clickable { importKind = CurveKind.TARGET; importFile(); showTargetSheet = false },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Import target file…", Modifier.weight(1f))
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
        SnackbarHost(tuningSnackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = 84.dp))
    }
}

@Composable
private fun LegendSwatch(label: String, color: Color, dashed: Boolean, dotted: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Canvas(Modifier.size(width = 22.dp, height = 8.dp)) {
            val effect = when {
                dotted -> PathEffect.dashPathEffect(floatArrayOf(2f, 6f))
                dashed -> PathEffect.dashPathEffect(floatArrayOf(10f, 7f))
                else -> null
            }
            drawLine(
                color = color,
                start = Offset(0f, size.height / 2),
                end = Offset(size.width, size.height / 2),
                strokeWidth = 2.dp.toPx(),
                pathEffect = effect,
            )
        }
        Spacer(Modifier.width(6.dp))
        Text(label, style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

private fun uniqueCurveName(base: String, existing: List<Curve>): String {
    if (existing.none { it.name == base }) return base
    var n = 2
    while (existing.any { it.name == "$base ($n)" }) n++
    return "$base ($n)"
}
