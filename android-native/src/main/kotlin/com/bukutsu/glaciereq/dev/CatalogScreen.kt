package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Full-screen list of every DAC glacier-core supports. Rows open a details
 * sheet; hardware connection itself happens on the Device destination.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun CatalogScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    var catalog by remember { mutableStateOf(emptyList<CatalogDevice>()) }
    var error by remember { mutableStateOf("") }
    var reload by remember { mutableIntStateOfCompat(0) }
    var loaded by remember { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var detail by remember { mutableStateOf<CatalogDevice?>(null) }
    LaunchedEffect(reload) {
        val result = withContext(Dispatchers.IO) {
            runCatching { AppStores.core.catalogDevices() }
        }
        result.onSuccess { catalog = it; error = ""; loaded = true }
            .onFailure { error = "Could not load the device list: ${it.message}"; loaded = true }
    }
    val shown = catalog.filter {
        query.isBlank() || it.name.contains(query, ignoreCase = true) ||
            it.family.contains(query, ignoreCase = true)
    }
    val transparent = ListItemDefaults.colors(containerColor = Color.Transparent)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(appString(R.string.supported_devices)) },
                navigationIcon = {
                    IconButton(onClick = onBack,
                        modifier = Modifier.semantics { contentDescription = resString(context, R.string.sem_back) }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
                    }
                },
            )
        },
    ) { padding ->
        LazyColumn(
            Modifier.padding(padding).fillMaxSize(),
            contentPadding = PaddingValues(bottom = 16.dp),
        ) {
            item {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                    FilterField(query, { query = it }, "Search devices")
                    if (query.isNotBlank()) {
                        Text(
                            "${shown.size} matching devices",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 4.dp)
                                .semantics { liveRegion = LiveRegionMode.Polite },
                        )
                    }
                }
            }
            when {
                error.isNotEmpty() -> item {
                    EmptyState(
                        title = "Could not load the device list",
                        body = error,
                    ) {
                        TextButton(onClick = { reload++ }) { Text(appString(R.string.retry)) }
                    }
                }
                !loaded -> item {
                    Box(Modifier.fillMaxWidth().padding(40.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator()
                    }
                }
                shown.isEmpty() -> item {
                    EmptyState(
                        title = "No matching devices",
                        body = "Try another name.",
                    ) {
                        TextButton(onClick = { query = "" }) { Text(appString(R.string.clear_search)) }
                    }
                }
                else -> itemsIndexed(shown, key = { index, device -> device.name + "#" + index }) { _, device ->
                    ListItem(
                        headlineContent = { Text(device.name, maxLines = 1) },
                        supportingContent = { Text(catalogSummary(device), maxLines = 1) },
                        colors = transparent,
                        modifier = Modifier.clickable(
                            onClickLabel = appString(R.string.sem_details_for, device.name),
                        ) { detail = device },
                    )
                }
            }
        }
    }
    detail?.let { device ->
        DeviceDetailsSheet(device.name, catalogSections(device)) { detail = null }
    }
}

private fun usbId(vid: Int, pid: Int): String =
    vid.toString(16).uppercase().padStart(4, '0') + ":" + pid.toString(16).uppercase().padStart(4, '0')

private fun catalogSummary(device: CatalogDevice): String {
    val parts = mutableListOf<String>()
    device.pid?.let { parts += "USB " + usbId(device.vid, it) }
    if (device.hardwareEq && device.numBands > 0) parts += "${device.numBands} EQ bands"
    if (device.status.isNotBlank()) parts += device.status
    return parts.joinToString(" · ")
}

private fun catalogSections(device: CatalogDevice): List<Pair<String, List<Pair<String, String>>>> {
    val deviceRows = mutableListOf<Pair<String, String>>()
    if (device.status.isNotBlank()) deviceRows += "Status" to device.status
    if (device.family.isNotBlank()) deviceRows += "Family" to device.family
    device.pid?.let { deviceRows += "USB ID" to usbId(device.vid, it) }
    deviceRows += "Hardware EQ" to if (device.hardwareEq) "Yes" else "No"
    if (device.numBands > 0) deviceRows += "EQ bands" to device.numBands.toString()
    device.controls?.let { deviceRows += "Controls" to it }
    val sections = mutableListOf<Pair<String, List<Pair<String, String>>>>()
    if (deviceRows.isNotEmpty()) sections += "Device" to deviceRows
    device.spec?.let { spec ->
        val rows = listOf(
            "chip" to "Chip", "outputs" to "Outputs", "maxPower" to "Output power",
            "decoding" to "Decoding", "snr" to "SNR", "thd" to "THD",
        ).mapNotNull { (key, label) ->
            spec.optString(key).takeIf { it.isNotBlank() }?.let { label to it }
        }
        if (rows.isNotEmpty()) sections += "Specifications" to rows
    }
    if (device.usbProductNames.isNotEmpty()) {
        sections += "USB product names" to listOf("Names" to device.usbProductNames.joinToString(", "))
    }
    return sections
}
