package com.bukutsu.glaciereq.dev

import android.annotation.SuppressLint

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.foundation.clickable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Search
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sqrt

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
internal fun rememberImportLauncher(onText: (String, String?) -> Unit): () -> Unit {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            val displayName = runCatching {
                context.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
                    ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
            }.getOrNull()
            readTextFromUri(context, uri)?.let { onText(it, displayName) }
        }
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
    Text(text, style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 8.dp)
            .semantics { heading() })
}

@Composable
internal fun SettingSwitchRow(
    title: String, description: String, checked: Boolean, enabled: Boolean = true,
    onChange: (Boolean) -> Unit,
) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = { Text(description) },
        trailingContent = { Switch(checked = checked, onCheckedChange = null, enabled = enabled) },
        modifier = Modifier.toggleable(
            value = checked, role = Role.Switch, enabled = enabled, onValueChange = onChange),
    )
}

@Composable
internal fun InfoRow(label: String, value: String) {
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Text(label, Modifier.weight(0.4f), style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, Modifier.weight(0.6f), style = MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.Medium, textAlign = TextAlign.End)
    }
}

@Composable
internal fun ConfirmDialog(
    title: String, body: String, confirmLabel: String, onDismiss: () -> Unit, onConfirm: () -> Unit,
    confirmColor: Color = Color.Unspecified,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(body) },
        confirmButton = {
            TextButton(onClick = onConfirm,
                colors = if (confirmColor == Color.Unspecified) ButtonDefaults.textButtonColors()
                else ButtonDefaults.textButtonColors(contentColor = confirmColor)) { Text(confirmLabel) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(appString(R.string.cancel)) } },
    )
}


@Composable
internal fun FilterField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        placeholder = { Text(placeholder) },
        leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
        trailingIcon = {
            if (value.isNotEmpty()) {
                IconButton(onClick = { onValueChange("") },
                    modifier = Modifier.semantics { contentDescription = resString(context, R.string.clear_search) }) {
                    Icon(Icons.Filled.Close, contentDescription = null)
                }
            }
        },
        singleLine = true,
        modifier = modifier.fillMaxWidth(),
    )
}

@Composable
internal fun EmptyState(
    title: String,
    body: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector? = null,
    actions: @Composable RowScope.() -> Unit = {},
) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (icon != null) {
            Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(48.dp))
        }
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        Text(body, style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { actions() }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChoiceSheet(
    title: String,
    options: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    onDismiss: () -> Unit,
    descriptions: List<String?>? = null,
    footer: (@Composable () -> Unit)? = null,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.selectableGroup().verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 8.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
                modifier = Modifier.padding(horizontal = 8.dp, vertical = 8.dp).semantics { heading() })
            options.forEachIndexed { index, label ->
                ListItem(
                    headlineContent = { Text(label) },
                    supportingContent = descriptions?.getOrNull(index)?.let { { Text(it) } },
                    trailingContent = { RadioButton(selected = index == selectedIndex, onClick = null) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.selectable(
                        selected = index == selectedIndex, role = Role.RadioButton,
                        onClick = { onSelect(index); onDismiss() },
                    ),
                )
            }
            footer?.invoke()
        }
    }
}

/**
 * Short choice controls as a segmented button row; longer option sets as a
 * selection row that opens a choice sheet. Used by every device control.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AdaptiveChoice(
    label: String,
    options: List<String>,
    selectedIndex: Int,
    enabled: Boolean = true,
    onSelect: (Int) -> Unit,
) {
    if (options.size <= 3) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(label, style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                options.forEachIndexed { index, option ->
                    SegmentedButton(
                        selected = index == selectedIndex,
                        onClick = { onSelect(index) },
                        enabled = enabled,
                        shape = SegmentedButtonDefaults.itemShape(index = index, count = options.size),
                    ) { Text(option) }
                }
            }
        }
    } else {
        var sheet by remember { mutableStateOf(false) }
        ListItem(
            headlineContent = { Text(label) },
            supportingContent = { Text(options.getOrElse(selectedIndex) { "" }) },
            trailingContent = { Icon(Icons.Filled.ArrowDropDown, contentDescription = null) },
            modifier = Modifier.clickable(enabled = enabled) { sheet = true },
        )
        if (sheet) {
            ChoiceSheet(label, options, selectedIndex, { onSelect(it) }, { sheet = false })
        }
    }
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


@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun DeviceDetailsSheet(
    title: String,
    sections: List<Pair<String, List<Pair<String, String>>>>,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.verticalScroll(rememberScrollState())
                .padding(vertical = 8.dp).padding(bottom = 24.dp),
        ) {
            Text(title, style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)
                    .semantics { heading() })
            sections.forEach { (name, rows) ->
                SectionTitle(name)
                Column(Modifier.padding(horizontal = 16.dp)) {
                    rows.forEach { (label, value) -> InfoRow(label, value) }
                }
            }
        }
    }
}


// stringResource from androidx.compose.ui:ui does not resolve on this
// toolchain's compile classpath, so resolve through the context directly.
@SuppressLint("LocalContextGetResourceValueCall")
@Composable
internal fun appString(@androidx.annotation.StringRes id: Int): String =
    LocalContext.current.getString(id)

@SuppressLint("LocalContextGetResourceValueCall")
@Composable
internal fun appString(@androidx.annotation.StringRes id: Int, vararg args: Any): String =
    LocalContext.current.getString(id, *args)

/** Resource lookup for semantics lambdas, which run outside composition. */
internal fun resString(context: Context, @androidx.annotation.StringRes id: Int, vararg args: Any): String =
    context.getString(id, *args)

/**
 * Frequency-response graph computed by glacier-core. Axis labels are drawn
 * on the canvas so they align with the gridlines. Tapping near a band
 * selects it; dragging a band point moves its frequency and gain.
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
    canvasModifier: Modifier = Modifier.fillMaxWidth().height(168.dp),
    interactive: Boolean = true,
    description: String? = null,
    useCurveColors: Boolean = false,
    onSelectBand: (Int) -> Unit,
    snapFrequency: Boolean = false,
    onBeginBandDrag: () -> Unit = {},
    onBandDragLive: (Int, Band) -> Unit = { _, _ -> },
    onEndBandDrag: () -> Unit = {},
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
    val extent = kotlin.math.ceil(peak).toInt().coerceIn(6, 24)
    val extentState by rememberUpdatedState(extent)
    val shapeState by rememberUpdatedState(shape)
    val haptic = LocalHapticFeedback.current
    // Desktop plot palette (colors.css): light themes use the darker ink set.
    val palette = LocalCurvePalette.current.ifEmpty { if (colors.background.luminance() > 0.5f) listOf(
        Color(0xFFB52E4A), Color(0xFFA85817), Color(0xFF84700C), Color(0xFF347C3D),
        Color(0xFF16736E), Color(0xFF087E9C), Color(0xFF405CC4), Color(0xFF8543AF),
    ) else listOf(
        Color(0xFFEE8794), Color(0xFFEAB065), Color(0xFFD9D66F), Color(0xFF82C58C),
        Color(0xFF4CB1AA), Color(0xFF77D4EF), Color(0xFF8498ED), Color(0xFFBB8CDE),
    ) }

    val graphHint = if (interactive) appString(R.string.sem_graph_drag_hint) else appString(R.string.sem_graph_readonly)
    val graphDescription = description ?: if (bypassed) {
        appString(R.string.sem_graph_desc_bypassed, bands.size, Parameter.Gain.format(preampTenths), graphHint)
    } else {
        appString(R.string.sem_graph_desc, bands.size, Parameter.Gain.format(preampTenths), graphHint)
    }
    Surface(modifier = canvasModifier, shape = MaterialTheme.shapes.large, color = colors.surfaceContainer) {
        Canvas(
            Modifier.fillMaxSize().padding(16.dp)
                .clearAndSetSemantics {
                    contentDescription = graphDescription
                }
                .then(if (interactive) Modifier.pointerInput(Unit) {
                    detectTapGestures { offset ->
                        val left = 44.dp.toPx()
                        val plotWidth = (size.width - left - 6.dp.toPx()).coerceAtLeast(1f)
                        val top = 10.dp.toPx()
                        val plotHeight = (size.height - top - 22.dp.toPx()).coerceAtLeast(1f)
                        var best = -1
                        var bestDistance = Float.MAX_VALUE
                        var bestX = -1
                        var bestXDistance = Double.MAX_VALUE
                        bandsState.forEachIndexed { index, band ->
                            val bx = left + plotWidth * (log10(band.hz / 20.0) / 3.0).toFloat()
                            val shapeIndex = (log10(band.hz / 20.0) / 3.0 * (points - 1)).toInt().coerceIn(0, points - 1)
                            val tipY = top + plotHeight / 2 * (1f - shapeState[shapeIndex] / extentState)
                            val dx = offset.x - bx
                            val dy = offset.y - tipY
                            val distance = sqrt(dx * dx + dy * dy)
                            if (distance < bestDistance) { bestDistance = distance; best = index }
                            val xDistance = abs(log10(band.hz / 20.0) / 3.0 - ((offset.x - left) / plotWidth).coerceIn(0f, 1f))
                            if (xDistance < bestXDistance) { bestXDistance = xDistance; bestX = index }
                        }
                        val pick = if (best >= 0 && bestDistance <= 48.dp.toPx()) best else bestX
                        if (pick >= 0) onSelectBand(pick)
                    }
                } else Modifier)
                .then(if (interactive) Modifier.pointerInput(Unit) {
                    var startBand: Band? = null
                    var startX = 0f
                    var startY = 0f
                    var lastSnapHz = -1
                    var frozenExtent = 12
                    detectDragGestures(
                        onDragStart = { offset ->
                            val left = 44.dp.toPx()
                            val plotWidth = (size.width - left - 6.dp.toPx()).coerceAtLeast(1f)
                            val top = 10.dp.toPx()
                            val plotHeight = (size.height - top - 22.dp.toPx()).coerceAtLeast(1f)
                            var best = -1
                            var bestDistance = Float.MAX_VALUE
                            bandsState.forEachIndexed { index, band ->
                                val bx = left + plotWidth * (log10(band.hz / 20.0) / 3.0).toFloat()
                                val shapeIndex = (log10(band.hz / 20.0) / 3.0 * (points - 1))
                                    .toInt().coerceIn(0, points - 1)
                                val tipY = top + plotHeight / 2 *
                                    (1f - shapeState[shapeIndex] / extentState)
                                val dx = offset.x - bx
                                val dy = offset.y - tipY
                                val distance = sqrt(dx * dx + dy * dy)
                                if (distance < bestDistance) { bestDistance = distance; best = index }
                            }
                            if (best >= 0 && bestDistance <= 40.dp.toPx()) {
                                dragIndex = best
                                startBand = bandsState[best]
                                startX = offset.x
                                startY = offset.y
                                lastSnapHz = bandsState[best].hz
                                frozenExtent = extentState
                                onSelectBand(best)
                                onBeginBandDrag()
                                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                            } else {
                                dragIndex = null
                                startBand = null
                            }
                        },
                        onDragEnd = {
                            if (dragIndex != null) onEndBandDrag()
                            dragIndex = null
                            startBand = null
                        },
                        onDragCancel = {
                            if (dragIndex != null) onEndBandDrag()
                            dragIndex = null
                            startBand = null
                        },
                    ) { change, _ ->
                        val index = dragIndex ?: return@detectDragGestures
                        val start = startBand ?: return@detectDragGestures
                        val left = 44.dp.toPx()
                        val plotWidth = (size.width - left - 6.dp.toPx()).coerceAtLeast(1f)
                        val plotHeight = (size.height - 10.dp.toPx() - 22.dp.toPx()).coerceAtLeast(1f)
                        val gainLimits = dacState?.gain ?: Parameter.Gain.range
                        val freqLimits = dacState?.frequency ?: Parameter.Frequency.range
                        val dx = change.position.x - startX
                        val dy = change.position.y - startY
                        val freqFactor = 10.0.pow(dx / plotWidth * 3.0)
                        var newHz = (start.hz * freqFactor).roundToInt()
                        if (snapState) {
                            val snapped = snapToIso(newHz)
                            if (snapped != lastSnapHz) {
                                lastSnapHz = snapped
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            }
                            newHz = snapped
                        }
                        // Clamp after snapping so a snap can never push the
                        // band outside the device's frequency range.
                        newHz = newHz.coerceIn(freqLimits)
                        val gainDelta = (-dy / plotHeight * 2 * frozenExtent * 10).roundToInt()
                        val newBand = start.copy(
                            hz = newHz,
                            tenthsDb = (start.tenthsDb + gainDelta).coerceIn(gainLimits),
                        )
                        if (newBand != bandsState.getOrNull(index)) onBandDragLive(index, newBand)
                        change.consume()
                    }
                } else Modifier),
        ) {
            val left = 44.dp.toPx()
            val right = size.width - 6.dp.toPx()
            val top = 10.dp.toPx()
            val bottom = size.height - 22.dp.toPx()
            val plotWidth = right - left
            val plotHeight = bottom - top
            val grid = colors.outlineVariant
            fun yFor(db: Float): Float = top + plotHeight / 2 * (1f - db / extent)
            fun xFor(freq: Double): Float = left + plotWidth * (log10(freq / 20.0) / 3.0).toFloat()
            for (i in 0..4) {
                val y = top + plotHeight * i / 4
                drawLine(if (i == 2) colors.onSurfaceVariant else grid,
                    Offset(left, y), Offset(right, y), 1.dp.toPx())
            }
            for (i in 0..3) {
                val x = left + plotWidth * i / 3
                drawLine(grid, Offset(x, top), Offset(x, bottom), 1.dp.toPx())
            }
            val labelPaint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
                color = colors.onSurfaceVariant.toArgb()
                textSize = 11.sp.toPx()
                typeface = android.graphics.Typeface.DEFAULT
            }
            for ((db, text) in listOf(extent.toFloat() to "+" + extent + " dB", 0f to "0", -extent.toFloat() to "−$extent")) {
                labelPaint.textAlign = android.graphics.Paint.Align.RIGHT
                drawContext.canvas.nativeCanvas.drawText(
                    text, left - 6.dp.toPx(), yFor(db) + labelPaint.textSize * 0.35f, labelPaint,
                )
            }
            labelPaint.textAlign = android.graphics.Paint.Align.CENTER
            for ((freq, text) in listOf(20.0 to "20 Hz", 200.0 to "200", 2000.0 to "2k", 20000.0 to "20 kHz")) {
                drawContext.canvas.nativeCanvas.drawText(
                    text, xFor(freq), size.height - 6.dp.toPx(), labelPaint,
                )
            }
            fun stroke(pointsDb: List<Pair<Double, Float>>, color: Color, width: Float, pathEffect: PathEffect? = null) {
                if (pointsDb.size < 2) return
                val path = Path()
                pointsDb.forEachIndexed { index, (freq, db) ->
                    val point = Offset(xFor(freq), yFor(db))
                    if (index == 0) path.moveTo(point.x, point.y) else path.lineTo(point.x, point.y)
                }
                drawPath(path, color, style = Stroke(width, pathEffect = pathEffect))
            }
            drawContext.canvas.nativeCanvas.save()
            drawContext.canvas.nativeCanvas.clipRect(left, top, right, bottom)
            if (response != null && !bypassed) {
                stroke(List(points) { graphFreq(it, points) to shape[it] }, colors.primaryContainer, 3.dp.toPx())
            }
            curves.filter { it.visible }.forEach { curve ->
                val color = if (useCurveColors) palette[curve.colorIndex % palette.size]
                    else if (curve.kind == CurveKind.MEASUREMENT) colors.tertiary else colors.secondary
                if (curve.kind == CurveKind.MEASUREMENT) {
                    stroke(curve.points.map { it.first to it.second.toFloat() }, color, 1.5.dp.toPx(), PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx())))
                    if (response != null && !bypassed) {
                        stroke(curve.points.map { (freq, db) ->
                            freq to (db + interpolateResponse(shape, freq)).toFloat()
                        }, color, 2.5.dp.toPx())
                    }
                } else {
                    stroke(curve.points.map { it.first to it.second.toFloat() }, color, 2.dp.toPx(), PathEffect.dashPathEffect(floatArrayOf(1.dp.toPx(), 3.5.dp.toPx())))
                }
            }
            bands.forEachIndexed { index, band ->
                val x = xFor(band.hz.toDouble())
                val tip = Offset(x, yFor(shape.getOrElse(
                    (log10(band.hz / 20.0) / 3.0 * (points - 1)).toInt().coerceIn(0, points - 1)) { 0f }))
                val active = index == selected
                val color = if (!band.enabled) colors.outline else if (active) colors.primary else colors.onSurfaceVariant
                drawCircle(color, if (active) 8.dp.toPx() else 4.dp.toPx(), tip,
                    style = if (band.enabled) androidx.compose.ui.graphics.drawscope.Fill else Stroke(2.dp.toPx()))
                if (active) drawCircle(color, 13.dp.toPx(), tip, style = Stroke(2.dp.toPx()))
                if (index == selected && dragIndex == null) {
                    val num = (index + 1).toString()
                    drawContext.canvas.nativeCanvas.drawText(
                        num, tip.x, (tip.y - 16.dp.toPx()).coerceAtLeast(top + 10.sp.toPx()), labelPaint,
                    )
                }
                if (index == dragIndex) {
                    val text = band.hz.toString() + " Hz · " + Parameter.Gain.format(band.tenthsDb) + " dB"
                    val textWidth = labelPaint.measureText(text)
                    val tx = if (textWidth >= right - left) (left + right) / 2 else tip.x.coerceIn(left + textWidth / 2, right - textWidth / 2)
                    val ty = (tip.y - 18.dp.toPx()).coerceAtLeast(top + 12.sp.toPx())
                    drawContext.canvas.nativeCanvas.drawText(text, tx, ty, labelPaint)
                }
            }
            drawContext.canvas.nativeCanvas.restore()
        }
    }
}

@Composable
internal fun BandPicker(bands: List<Band>, selected: Int, onSelect: (Int) -> Unit) {
    val listState = rememberLazyListState()
    LaunchedEffect(selected) {
        val visible = listState.layoutInfo.visibleItemsInfo.map { it.index }
        if (selected !in visible) listState.animateScrollToItem(selected)
    }
    LazyRow(
        state = listState,
        contentPadding = PaddingValues(end = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        itemsIndexed(bands) { index, band ->
            val active = index == selected
            val colors = MaterialTheme.colorScheme
            val bandDescription = if (band.enabled) {
                appString(R.string.sem_band_desc, index + 1, band.hz, Parameter.Gain.format(band.tenthsDb))
            } else {
                appString(R.string.sem_band_desc_disabled, index + 1, band.hz, Parameter.Gain.format(band.tenthsDb))
            }
            Surface(
                shape = if (active) MaterialTheme.shapes.extraLarge else MaterialTheme.shapes.large,
                color = if (active) colors.primaryContainer else colors.surfaceContainer,
            ) {
                Box(
                    Modifier.widthIn(min = 76.dp).heightIn(min = 56.dp)
                        .selectable(active, role = Role.RadioButton) { onSelect(index) }
                        .semantics {
                            contentDescription = bandDescription
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Column(
                        Modifier.clearAndSetSemantics {},
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            "${index + 1}",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold,
                            color = if (active) colors.onPrimaryContainer else colors.onSurface,
                        )
                        Text(
                            if (band.hz >= 1000) {
                                val k = band.hz / 1000.0
                                (if (k % 1.0 == 0.0) k.toInt().toString() else k.toString()) + " kHz"
                            } else {
                                "${band.hz} Hz"
                            },
                            style = MaterialTheme.typography.labelSmall,
                            color = if (active) colors.onPrimaryContainer else colors.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }
}
