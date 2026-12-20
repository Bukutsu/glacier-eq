package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.clickable
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.outlined.CloudDownload
import androidx.compose.material.icons.outlined.FileOpen
import androidx.compose.material.icons.outlined.Headphones
import androidx.compose.material.icons.outlined.TrackChanges
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.foundation.layout.*
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.geometry.Offset
import androidx.compose.foundation.Canvas
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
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
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TuningScreen(
    usb: UsbModel, editor: EditorModel, onBack: () -> Unit, onUseInEditor: () -> Unit,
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
    LaunchedEffect(startInSearch) {
        if (startInSearch) {
            showSearch = true
            onConsumeStartSearch()
        }
    }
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

    if (showSearch) {
        var searchMenu by remember { mutableStateOf(false) }
        var ownerSheet by remember { mutableStateOf(false) }
        val focusRequester = remember { FocusRequester() }
        LaunchedEffect(onlineReady) { if (onlineReady) focusRequester.requestFocus() }
        val searchPending = onlineQuery.trim().lowercase() != debouncedQuery.trim().lowercase()
        val transparent = ListItemDefaults.colors(containerColor = Color.Transparent)
        Scaffold(
            topBar = {
                TopAppBar(
                    title = {
                        SearchBarDefaults.InputField(
                            query = onlineQuery,
                            onQueryChange = { onlineQuery = it },
                            onSearch = {},
                            expanded = true,
                            onExpandedChange = {},
                            enabled = onlineReady,
                            placeholder = { Text(appString(R.string.search_headphones)) },
                            leadingIcon = {
                                IconButton(onClick = { showSearch = false },
                                    modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_back) }) {
                                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
                                }
                            },
                            trailingIcon = {
                                Box {
                                    IconButton(onClick = { searchMenu = true },
                                        modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_search_actions) }) {
                                        Icon(Icons.Filled.MoreVert, contentDescription = null)
                                    }
                                    DropdownMenu(expanded = searchMenu, onDismissRequest = { searchMenu = false }) {
                                        DropdownMenuItem(
                                            text = { Text(appString(R.string.delete_downloaded_database)) },
                                            onClick = { searchMenu = false; showClearConfirm = true },
                                        )
                                    }
                                }
                            },
                            modifier = Modifier.focusRequester(focusRequester),
                        )
                    },
                )
            },
        ) { padding ->
            LazyColumn(
                Modifier.padding(padding).fillMaxSize().imePadding(),
                contentPadding = PaddingValues(bottom = 16.dp),
            ) {
                item {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                        Text(
                            "Search headphone measurements from the Squig-Rank database. " +
                                "Downloads once (about 16 MB), then available offline.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (onlineMessage.isNotEmpty()) {
                            Text(onlineMessage, style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.padding(top = 4.dp))
                        }
                        if (onlineReady) {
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
                                modifier = Modifier.padding(top = 4.dp)
                                    .semantics { liveRegion = LiveRegionMode.Polite },
                            )
                        }
                    }
                }
                if (!onlineReady) {
                    item {
                        Column(Modifier.padding(horizontal = 16.dp)) {
                            EmptyState(
                                title = "Download measurement database",
                                body = "About 16 MB, once. Works offline afterwards.",
                                icon = Icons.Outlined.CloudDownload,
                            ) {
                                Button(onClick = { downloadDatabase() }, enabled = !onlineBusy,
                                    modifier = Modifier.heightIn(min = 48.dp)) {
                                    Text(appString(R.string.download))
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
                        }
                    }
                }
                if (onlineReady && owners.isNotEmpty()) {
                    item {
                        Row(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                            FilterChip(
                                selected = selectedOwner.isNotEmpty(),
                                onClick = { ownerSheet = true },
                                label = { Text(appString(R.string.owner) + selectedOwner.ifEmpty { "All" }) },
                                trailingIcon = { Icon(Icons.Filled.ArrowDropDown, contentDescription = null) },
                            )
                        }
                    }
                }
                when {
                    searchPending && onlineReady -> item {
                        Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), contentAlignment = Alignment.Center) {
                            Text(appString(R.string.searching_measurements), color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    debouncedQuery.isBlank() -> {
                        item { SectionTitle("On this device") }
                        itemsIndexed(measurements, key = { index, curve -> curve.name + "#" + index }) { _, curve ->
                            ListItem(
                                headlineContent = { Text(curve.name) },
                                trailingContent = {
                                    if (curve.name == measurementName) {
                                        Icon(Icons.Filled.Check, contentDescription = null)
                                    }
                                },
                                colors = transparent,
                                modifier = Modifier.selectable(
                                    selected = curve.name == measurementName, role = Role.RadioButton,
                                    onClick = { measurementName = curve.name; showSearch = false },
                                ),
                            )
                        }
                        item {
                            ListItem(
                                headlineContent = { Text(appString(R.string.import_measurement_file)) },
                                leadingContent = { Icon(Icons.Outlined.FileOpen, contentDescription = null) },
                                colors = transparent,
                                modifier = Modifier.clickable {
                                    importKind = CurveKind.MEASUREMENT; importFile()
                                },
                            )
                        }
                    }
                    !onlineReady -> { /* the download prompt above covers this state */ }
                    searchResults.isEmpty() -> item {
                        EmptyState(
                            title = "No matching measurements",
                            body = "Try a shorter name or check the spelling.",
                        )
                    }
                    else -> {
                        if (searchResults.any { it.quality != null }) {
                            item {
                                Text(
                                    "Measurements of the same headphones are ranked by how closely they " +
                                        "agree with the others and how clean they are. Pick the top one.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                                )
                            }
                        }
                        items(searchResults, key = { it.id }) { device ->
                            val added = device.id in editor.onlineAddedIds
                            val adding = addingId == device.id
                            ListItem(
                                headlineContent = { Text(device.displayName, maxLines = 1) },
                                supportingContent = {
                                    Text(buildAnnotatedString {
                                        append("Measurement owner: " + device.source)
                                        device.quality?.let { quality ->
                                            append(" · ")
                                            withStyle(SpanStyle(
                                                color = when {
                                                    quality.confident && quality.agreement > UNUSUAL_AGREEMENT_DB ->
                                                        MaterialTheme.colorScheme.tertiary
                                                    quality.confident && quality.rank <= 3 ->
                                                        MaterialTheme.colorScheme.onSurface
                                                    else -> MaterialTheme.colorScheme.onSurfaceVariant
                                                },
                                                fontWeight = FontWeight.Medium,
                                            )) {
                                                append("${pickLabel(quality)}#${quality.rank} of ${quality.of}")
                                            }
                                        }
                                        device.price?.let { price ->
                                            append(" · ")
                                            append(if (price == price.toInt().toDouble()) "$${price.toInt()}" else "$$price")
                                        }
                                    }, maxLines = 2)
                                },
                                trailingContent = {
                                    when {
                                        adding -> CircularProgressIndicator(
                                            Modifier.size(20.dp), strokeWidth = 2.dp)
                                        added -> Icon(Icons.Filled.Check, contentDescription = appString(R.string.sem_added))
                                    }
                                },
                                colors = transparent,
                                modifier = Modifier.clickable(
                                    enabled = !added && addingId == null,
                                    onClickLabel = appString(R.string.sem_add_measurement),
                                ) { addOnline(device) { showSearch = false } },
                            )
                        }
                    }
                }
            }
        }
        if (ownerSheet) {
            var ownerQuery by remember { mutableStateOf("") }
            val options = (listOf("") + owners).filter { value ->
                val label = value.ifEmpty { "All owners" }
                label.contains(ownerQuery, ignoreCase = true)
            }
            ModalBottomSheet(onDismissRequest = { ownerSheet = false }) {
                Column(
                    Modifier.heightIn(max = 560.dp).verticalScroll(rememberScrollState())
                        .padding(horizontal = 16.dp, vertical = 8.dp).padding(bottom = 24.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(appString(R.string.measurement_owner), style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 8.dp)
                            .semantics { heading() })
                    FilterField(ownerQuery, { ownerQuery = it }, "Search owners")
                    Spacer(Modifier.height(8.dp))
                    if (options.isEmpty()) {
                        Text(appString(R.string.no_owners_match), style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 16.dp))
                    }
                    Column(Modifier.selectableGroup()) {
                        options.forEach { value ->
                            val label = value.ifEmpty { "All owners" }
                            ListItem(
                                headlineContent = { Text(label) },
                                trailingContent = {
                                    RadioButton(selected = selectedOwner == value, onClick = null)
                                },
                                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                                modifier = Modifier.selectable(
                                    selected = selectedOwner == value, role = Role.RadioButton,
                                ) {
                                    selectedOwner = value
                                    ownerSheet = false
                                },
                            )
                        }
                    }
                }
            }
        }
    } else {
        val transparent = ListItemDefaults.colors(containerColor = Color.Transparent)
        Scaffold(
            topBar = {
                TopAppBar(
                    title = { Text(appString(R.string.tune_headphones)) },
                    navigationIcon = {
                        IconButton(onClick = onBack,
                            modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_back) }) {
                            Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
                        }
                    },
                )
            },
            bottomBar = {
                Surface(color = MaterialTheme.colorScheme.surfaceContainer, shadowElevation = 3.dp) {
                    Row(
                        Modifier.navigationBarsPadding().padding(horizontal = 16.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val result = editor.tuningGenerated
                        Text(
                            when {
                                result != null ->
                                    "${result.bands.size} bands · preamp ${Parameter.Gain.format(result.preampTenths)} dB · preview only"
                                measurement == null -> "Add headphones to continue."
                                target == null -> "Add a target to continue."
                                else -> "Generates an EQ fitted to your DAC."
                            },
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                        )
                        Spacer(Modifier.width(12.dp))
                        if (result != null) {
                            TextButton(onClick = { editor.tuningGenerated = null }) { Text(appString(R.string.discard)) }
                            Spacer(Modifier.width(8.dp))
                            Button(
                                onClick = {
                                    editor.loadReading(result)
                                    editor.updateMessage("Generated EQ loaded into the editor.")
                                    onUseInEditor()
                                },
                                modifier = Modifier.heightIn(min = 48.dp),
                            ) { Text(appString(R.string.use_in_editor)) }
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
            },
            snackbarHost = { SnackbarHost(tuningSnackbar) },
        ) { padding ->
            Column(Modifier.padding(padding).fillMaxSize()) {
                Box(
                    Modifier.fillMaxWidth()
                        .height(if (LocalConfiguration.current.screenHeightDp < 500) 140.dp else 220.dp)
                        .padding(horizontal = 16.dp),
                ) {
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
                        description = "Measured ${measurement?.name ?: "none"}, target ${target?.name ?: "none"}" +
                            if (editor.tuningGenerated != null) ", predicted EQ" else "",
                        onSelectBand = {},
                        snapFrequency = false,
                        onBeginBandDrag = {},
                        onBandDragLive = { _, _ -> },
                        onEndBandDrag = {},
                    )
                }
                if (measurement == null) {
                    Text(
                        "Choose a measurement to see its frequency response.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    )
                } else {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(16.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            LegendSwatch("Measured", MaterialTheme.colorScheme.tertiary, dashed = true, dotted = false)
                            if (editor.tuningGenerated != null) LegendSwatch("Predicted", MaterialTheme.colorScheme.tertiary, dashed = false, dotted = false)
                            if (editor.tuningGenerated != null) LegendSwatch("EQ", MaterialTheme.colorScheme.primaryContainer, dashed = false, dotted = false)
                            LegendSwatch("Target", MaterialTheme.colorScheme.secondary, dashed = false, dotted = true)
                        }
                        editor.tuningGenerated?.warnings?.forEach { warning ->
                            Text(warning, color = MaterialTheme.colorScheme.error,
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.padding(top = 4.dp))
                        }
                    }
                }
                Column(
                    Modifier.weight(1f).verticalScroll(tuningScroll),
                ) {
                    ListItem(
                        headlineContent = {
                            Text(
                                measurement?.name ?: "Choose headphones",
                                color = if (measurement == null) MaterialTheme.colorScheme.onSurfaceVariant
                                else MaterialTheme.colorScheme.onSurface,
                            )
                        },
                        overlineContent = { Text(appString(R.string.headphones)) },
                        leadingContent = { Icon(Icons.Outlined.Headphones, contentDescription = null) },
                        colors = transparent,
                        modifier = Modifier.clickable(onClickLabel = appString(R.string.sem_choose_headphones)) { showSearch = true },
                    )
                    ListItem(
                        headlineContent = {
                            Text(
                                target?.name ?: "Choose target",
                                color = if (target == null) MaterialTheme.colorScheme.onSurfaceVariant
                                else MaterialTheme.colorScheme.onSurface,
                            )
                        },
                        overlineContent = { Text(appString(R.string.target)) },
                        leadingContent = { Icon(Icons.Outlined.TrackChanges, contentDescription = null) },
                        colors = transparent,
                        modifier = Modifier.clickable(onClickLabel = appString(R.string.sem_choose_target)) { showTargetSheet = true },
                    )
                    SectionTitle("Fit")
                    Column(Modifier.padding(horizontal = 16.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(appString(R.string.filter_bands), style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.weight(1f))
                            Text("$bands of $maxBands", style = MaterialTheme.typography.titleMedium)
                        }
                        Slider(
                            value = bands.toFloat(),
                            onValueChange = { bands = it.toInt().coerceIn(1, maxBands) },
                            valueRange = 1f..maxBands.toFloat(),
                            steps = if (maxBands > 2) maxBands - 2 else 0,
                            modifier = Modifier.fillMaxWidth().semantics {
                                contentDescription = resString(context, R.string.sem_filter_bands)
                                stateDescription = "$bands of $maxBands"
                            },
                        )
                        if (dac != null && bands < dac.numBands) {
                            Text(appString(R.string.fewer_bands_than_your_dac_supports_the_fit_will_),
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    ListItem(
                        headlineContent = { Text(appString(R.string.advanced)) },
                        trailingContent = {
                            Icon(Icons.Filled.KeyboardArrowDown, contentDescription = null,
                                modifier = Modifier.graphicsLayer(rotationZ = if (advanced) 180f else 0f))
                        },
                        colors = transparent,
                        modifier = Modifier.clickable { advanced = !advanced }.semantics {
                            role = Role.Button
                            stateDescription = if (advanced) "Expanded" else "Collapsed"
                        },
                    )
                    if (advanced) {
                        Column(
                            Modifier.padding(horizontal = 16.dp, vertical = 4.dp).padding(bottom = 16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            AdaptiveChoice("Treble smoothing", listOf("In-ear", "Over-ear", "Off"), smoothIndex) {
                                smoothIndex = it
                            }
                            AdaptiveChoice(
                                "Optimizer",
                                listOf("500 (fast)", "1,000", "2,000 (standard)", "3,000", "5,000 (extended)"),
                                stepsIndex,
                            ) { stepsIndex = it }
                            Text(appString(R.string.more_steps_fit_more_precisely_but_take_longer),
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            if (dac == null) {
                                AdaptiveChoice("Sample rate", listOf("44.1 kHz", "48 kHz", "96 kHz"), rateIndex) {
                                    rateIndex = it
                                }
                                Text(appString(R.string.must_match_the_dsp_sample_rate_your_eq_will_play),
                                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            } else {
                                ListItem(
                                    headlineContent = { Text(appString(R.string.sample_rate)) },
                                    supportingContent = { Text("${(dac.sampleRate / 1000).toInt()} kHz from your DAC") },
                                    colors = transparent,
                                )
                            }
                        }
                    }
                    Spacer(Modifier.height(16.dp))
                }
            }
        }
    }

    if (showTargetSheet) {
        ChoiceSheet(
            title = "Choose target",
            options = targets.map { it.name },
            selectedIndex = targets.indexOfFirst { it.name == target?.name },
            onSelect = { targetName = targets[it].name },
            onDismiss = { showTargetSheet = false },
            footer = {
                ListItem(
                    headlineContent = { Text(appString(R.string.import_target_file)) },
                    leadingContent = { Icon(Icons.Outlined.FileOpen, contentDescription = null) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable {
                        importKind = CurveKind.TARGET; importFile(); showTargetSheet = false
                    },
                )
            },
        )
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
