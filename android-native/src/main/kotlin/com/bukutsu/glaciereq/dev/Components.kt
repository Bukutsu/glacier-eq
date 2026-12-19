package com.bukutsu.glaciereq.dev

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.pow
import kotlin.math.roundToInt

internal fun readTextFromUri(context: Context, uri: Uri): String? {
    val text = context.contentResolver.openInputStream(uri)?.use { input ->
        val limit = 1024 * 1024 + 1
        val buffer = ByteArray(limit)
        var read = 0
        while (read < limit) {
            val count = input.read(buffer, read, limit - read)
            if (count < 0) break
            read += count
        }
        buffer.copyOf(read).toString(Charsets.UTF_8)
    } ?: return null
    return if (text.length > 1024 * 1024) null else text
}

@Composable
internal fun rememberImportLauncher(onText: (String) -> Unit): () -> Unit {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) readTextFromUri(context, uri)?.let(onText)
    }
    return { launcher.launch(arrayOf("*/*")) }
}

@Composable
internal fun rememberExportLauncher(): (String) -> Unit {
    val context = LocalContext.current
    var pending by remember { mutableStateOf("") }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri != null) {
            context.contentResolver.openOutputStream(uri)?.use { it.write(pending.toByteArray()) }
        }
    }
    return { text ->
        pending = text
        launcher.launch("glacier-eq.txt")
    }
}

internal fun shareText(context: Context, text: String, title: String) {
    val intent = Intent(Intent.ACTION_SEND)
        .setType("text/plain")
        .putExtra(Intent.EXTRA_SUBJECT, title)
        .putExtra(Intent.EXTRA_TEXT, text)
    context.startActivity(Intent.createChooser(intent, title))
}

@Composable
internal fun SectionTitle(text: String) {
    Text(text, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold,
        modifier = Modifier.padding(top = 8.dp, bottom = 4.dp))
}

@Composable
internal fun SettingSwitchRow(
    title: String, description: String, checked: Boolean, enabled: Boolean = true,
    onChange: (Boolean) -> Unit,
) {
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            Text(description, style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Switch(checked = checked, onCheckedChange = onChange, enabled = enabled)
    }
}

@Composable
internal fun InfoRow(label: String, value: String) {
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
    }
}

@Composable
internal fun ChipRow(options: List<String>, selected: Int, onSelect: (Int) -> Unit) {
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        options.forEachIndexed { index, label ->
            FilterChip(selected = index == selected, onClick = { onSelect(index) }, label = { Text(label) })
        }
    }
}

@Composable
internal fun ConfirmDialog(
    title: String, body: String, confirmLabel: String, onDismiss: () -> Unit, onConfirm: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(body) },
        confirmButton = { TextButton(onClick = onConfirm) { Text(confirmLabel) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

private fun graphFreq(index: Int, points: Int): Double = 20.0 * 1000.0.pow(index.toDouble() / (points - 1))

private fun interpolateResponse(values: FloatArray, freq: Double): Float {
    if (values.isEmpty()) return 0f
    val x = log10(freq / 20.0) / 3.0 * (values.size - 1)
    val low = x.toInt().coerceIn(0, values.size - 1)
    val high = minOf(low + 1, values.size - 1)
    val fraction = (x - low).coerceIn(0.0, 1.0).toFloat()
    return values[low] * (1 - fraction) + values[high] * fraction
}

/**
 * Frequency-response graph computed by glacier-core. A filled marker joins the
 * response; measurement curves show the raw trace and, unless bypassed, the
 * corrected trace. Tapping near a band selects it.
 */
@Composable
internal fun ResponseGraph(
    bands: List<Band>,
    preampTenths: Int,
    bypassed: Boolean,
    graphMode: String,
    curves: List<Curve>,
    dac: Dac?,
    selected: Int,
    onSelectBand: (Int) -> Unit,
    snapFrequency: Boolean = false,
    onBeginBandDrag: () -> Unit = {},
    onBandDragLive: (Int, Band) -> Unit = { _, _ -> },
    onEndBandDrag: () -> Unit = {},
    onBypassChange: ((Boolean) -> Unit)? = null,
) {
    val colors = MaterialTheme.colorScheme
    val bandsState by rememberUpdatedState(bands)
    val dacState by rememberUpdatedState(dac)
    val snapState by rememberUpdatedState(snapFrequency)
    var dragIndex by remember { mutableStateOf<Int?>(null) }
    val points = 96
    val response = remember(bands, preampTenths, bypassed, dac?.sampleRate, dac?.responseModel) {
        if (bypassed) FloatArray(points) else runCatching {
            AppStores.core.responseValues(
                bands, preampTenths, dac?.sampleRate ?: 48000.0, dac?.responseModel ?: "CanonicalQ",
            )
        }.getOrNull()
    }
    val shape = remember(response, preampTenths, graphMode) {
        val base = response ?: FloatArray(points)
        if (graphMode == "level") {
            FloatArray(points) { base[it] + preampTenths / 10f }
        } else {
            val at1k = interpolateResponse(base, 1000.0)
            FloatArray(points) { base[it] - at1k }
        }
    }
    var peak = 12f
    if (response != null) shape.forEach { peak = maxOf(peak, abs(it)) }
    curves.filter { it.visible }.forEach { curve ->
        curve.points.forEach { peak = maxOf(peak, abs(it.second.toFloat())) }
    }
    val extent = kotlin.math.ceil(peak).toInt().coerceAtLeast(6)
    val extentState by rememberUpdatedState(extent)
    val palette = listOf(colors.primary, Color(0xFFE8912D), Color(0xFF7BC47F), Color(0xFFB07FE8))

    Surface(shape = MaterialTheme.shapes.large, color = colors.surfaceContainer) {
        Column(Modifier.padding(16.dp).clearAndSetSemantics {
            contentDescription = "Frequency response graph. ${bands.size} bands, preamp " +
                "${Parameter.Gain.format(preampTenths)} dB${if (bypassed) ", bypassed" else ""}"
        }) {
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                Text(
                    if (bypassed) "Bypassed — no EQ applied" else "Frequency response",
                    style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.weight(1f),
                )
                if (onBypassChange != null) {
                    Switch(
                        checked = bypassed,
                        onCheckedChange = onBypassChange,
                        modifier = Modifier.semantics { contentDescription = "Bypass EQ" },
                    )
                }
            }
            Row(Modifier.padding(top = 8.dp)) {
                Column(Modifier.height(136.dp).width(36.dp),
                    verticalArrangement = Arrangement.SpaceBetween,
                    horizontalAlignment = androidx.compose.ui.Alignment.End) {
                    Text("+$extent", style = MaterialTheme.typography.labelMedium)
                    Text("0", style = MaterialTheme.typography.labelMedium)
                    Text("−$extent", style = MaterialTheme.typography.labelMedium)
                }
                Canvas(
                    Modifier.weight(1f).height(116.dp).padding(horizontal = 8.dp)
                        .pointerInput(bands) {
                            detectTapGestures { offset ->
                                val x = offset.x / size.width.coerceAtLeast(1)
                                var best = -1
                                var bestDistance = Double.MAX_VALUE
                                bands.forEachIndexed { index, band ->
                                    val bandX = log10(band.hz / 20.0) / 3.0
                                    val distance = abs(bandX - x)
                                    if (distance < bestDistance) { bestDistance = distance; best = index }
                                }
                                if (best >= 0) onSelectBand(best)
                            }
                        }
                        .pointerInput(bandsState) {
                            detectDragGestures(
                                onDragStart = { offset ->
                                    val x = offset.x / size.width.coerceAtLeast(1)
                                    var best = -1
                                    var bestDistance = Double.MAX_VALUE
                                    bandsState.forEachIndexed { index, band ->
                                        val bandX = log10(band.hz / 20.0) / 3.0
                                        val distance = kotlin.math.abs(bandX - x)
                                        if (distance < bestDistance) { bestDistance = distance; best = index }
                                    }
                                    dragIndex = best.takeIf { it >= 0 }
                                    if (best >= 0) {
                                        onSelectBand(best)
                                        onBeginBandDrag()
                                    }
                                },
                                onDragEnd = {
                                    dragIndex = null
                                    onEndBandDrag()
                                },
                                onDragCancel = {
                                    dragIndex = null
                                    onEndBandDrag()
                                },
                            ) { change, dragAmount ->
                                val index = dragIndex ?: return@detectDragGestures
                                val band = bandsState.getOrNull(index) ?: return@detectDragGestures
                                val width = size.width.coerceAtLeast(1)
                                val height = size.height.coerceAtLeast(1)
                                val gainLimits = dacState?.gain ?: Parameter.Gain.range
                                val freqLimits = dacState?.frequency ?: Parameter.Frequency.range
                                val gainDelta = (-dragAmount.y / height * 2 * extentState * 10).roundToInt()
                                val freqFactor = 10.0.pow(dragAmount.x / width * 3.0)
                                val newHz = (band.hz * freqFactor).roundToInt().coerceIn(freqLimits)
                                val newBand = band.copy(
                                    hz = if (snapState) snapToIso(newHz) else newHz,
                                    tenthsDb = (band.tenthsDb + gainDelta).coerceIn(gainLimits),
                                )
                                if (newBand != band) onBandDragLive(index, newBand)
                                change.consume()
                            }
                        },
                ) {
                    val grid = colors.onSurface.copy(alpha = 0.16f)
                    fun yFor(db: Float): Float = center.y * (1f - db / extent)
                    for (i in 0..4) {
                        val y = size.height * i / 4
                        drawLine(if (i == 2) colors.onSurfaceVariant else grid,
                            Offset(0f, y), Offset(size.width, y), 1.dp.toPx())
                    }
                    for (i in 0..3) {
                        val x = size.width * i / 3
                        drawLine(grid, Offset(x, 0f), Offset(x, size.height), 1.dp.toPx())
                    }
                    fun xFor(freq: Double): Float = (size.width * log10(freq / 20.0) / 3.0).toFloat()
                    fun stroke(pointsDb: List<Pair<Double, Float>>, color: androidx.compose.ui.graphics.Color, width: Float) {
                        if (pointsDb.size < 2) return
                        val path = Path()
                        pointsDb.forEachIndexed { index, (freq, db) ->
                            val point = Offset(xFor(freq), yFor(db))
                            if (index == 0) path.moveTo(point.x, point.y) else path.lineTo(point.x, point.y)
                        }
                        drawPath(path, color, style = Stroke(width))
                    }
                    if (response != null && !bypassed) {
                        stroke(List(points) { graphFreq(it, points) to shape[it] }, colors.primary, 3.dp.toPx())
                    }
                    curves.filter { it.visible }.forEachIndexed { curveIndex, curve ->
                        val color = palette[(curveIndex + 1) % palette.size]
                        if (curve.kind == CurveKind.MEASUREMENT) {
                            stroke(curve.points.map { it.first to it.second.toFloat() }, color, 1.5.dp.toPx())
                            if (response != null && !bypassed) {
                                stroke(curve.points.map { (freq, db) ->
                                    freq to (db + interpolateResponse(shape, freq)).toFloat()
                                }, color, 2.5.dp.toPx())
                            }
                        } else {
                            stroke(curve.points.map { it.first to it.second.toFloat() }, color, 2.dp.toPx())
                        }
                    }
                    bands.forEachIndexed { index, band ->
                        val x = xFor(band.hz.toDouble())
                        val tip = Offset(x, yFor(shape.getOrElse(
                            (log10(band.hz / 20.0) / 3.0 * (points - 1)).toInt().coerceIn(0, points - 1)) { 0f }))
                        val active = index == selected
                        val color = if (!band.enabled) colors.outline else if (active) colors.primary else colors.onSurfaceVariant
                        drawCircle(color, if (active) 6.dp.toPx() else 3.5.dp.toPx(), tip,
                            style = if (band.enabled) androidx.compose.ui.graphics.drawscope.Fill else Stroke(2.dp.toPx()))
                        if (active) drawCircle(color, 10.dp.toPx(), tip, style = Stroke(2.dp.toPx()))
                    }
                }
            }
            Row(Modifier.fillMaxWidth().padding(start = 36.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                Text("20 Hz", style = MaterialTheme.typography.labelMedium)
                Text("200", style = MaterialTheme.typography.labelMedium)
                Text("2k", style = MaterialTheme.typography.labelMedium)
                Text("20 kHz", style = MaterialTheme.typography.labelMedium)
            }
        }
    }
}
