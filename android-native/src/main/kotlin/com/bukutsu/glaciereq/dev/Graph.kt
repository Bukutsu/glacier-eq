package com.bukutsu.glaciereq.dev

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.log10
import kotlin.math.pow
import kotlin.math.roundToInt

// The desktop's response graph (src-gpui/src/graph.rs): a tinted curve over
// faint band curves, numbered handles, and axis labels outside the plot.

private const val GRAPH_DB = 18f
private val gridFrequencies = listOf(20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000)
private val axisDecibels = listOf(12, 6, 0, -6, -12)

private fun responseFrequency(index: Int): Double =
    20.0 * 1000.0.pow(index.toDouble() / (RESPONSE_POINTS - 1))

internal fun interpolateResponse(values: FloatArray, freq: Double): Float {
    if (values.isEmpty()) return 0f
    val x = log10(freq / 20.0) / 3.0 * (values.size - 1)
    val low = x.toInt().coerceIn(0, values.size - 1)
    val high = minOf(low + 1, values.size - 1)
    val fraction = (x - low).coerceIn(0.0, 1.0).toFloat()
    return values[low] * (1 - fraction) + values[high] * fraction
}

/** "1.4k" for 1350 Hz. */
internal fun shortFrequency(hz: Int): String {
    if (hz < 1000) return hz.toString()
    val tenths = (hz / 100.0).roundToInt()
    return if (tenths % 10 == 0) "${tenths / 10}k" else "${tenths / 10}.${tenths % 10}k"
}

/** The plot inside the canvas, without the gutters for the axis labels. */
private class Plot(density: Density, size: Size) {
    val left = with(density) { 30.dp.toPx() }
    val right = size.width
    val top = 0f
    val bottom = size.height - with(density) { 22.dp.toPx() }
    val width = (right - left).coerceAtLeast(1f)
    val height = (bottom - top).coerceAtLeast(1f)
    private val pad = with(density) { 14.dp.toPx() }

    fun x(freq: Double): Float = left + width * (log10(freq / 20.0) / 3.0).toFloat()
    fun y(db: Float): Float = top + height * (GRAPH_DB - db) / (2 * GRAPH_DB)

    fun handle(band: Band) = Offset(
        x(band.hz.toDouble()).coerceIn(left + pad, maxOf(left + pad, right - pad)),
        y(band.tenthsDb / 10f).coerceIn(top + pad, maxOf(top + pad, bottom - pad)),
    )

    fun hit(position: Offset, bands: List<Band>, radius: Float): Int? = bands.indices
        .filter { bands[it].enabled }
        .minByOrNull { (handle(bands[it]) - position).getDistance() }
        ?.takeIf { (handle(bands[it]) - position).getDistance() <= radius }
}

/** Lets a band be dragged in the graph. */
internal class BandDrag(
    val snapFrequency: Boolean,
    val onSelect: (Int) -> Unit,
    val onBegin: () -> Unit,
    val onMove: (Int, Band) -> Unit,
    val onEnd: () -> Unit,
)

/**
 * Frequency response computed by glacier-core. With [drag], bands have handles:
 * touching one selects it and dragging moves its frequency and gain. Touches
 * elsewhere are left to the page, so it can still scroll from the graph.
 */
@Composable
internal fun ResponseGraph(
    bands: List<Band>, preampTenths: Int, graphMode: String, curves: List<Curve>, dac: Dac?,
    modifier: Modifier = Modifier, bypassed: Boolean = false, selected: Int = -1, drag: BandDrag? = null,
    description: String? = null,
) {
    val glacier = LocalGlacierColors.current
    val colors = MaterialTheme.colorScheme
    val rate = dac?.sampleRate ?: 48000.0
    val model = dac?.responseModel ?: "CanonicalQ"
    fun compute(of: List<Band>, preamp: Int): FloatArray =
        runCatching { AppStores.core.responseValues(of, preamp, rate, model) }
            .getOrElse { FloatArray(RESPONSE_POINTS) }

    val response = remember(bands, preampTenths, bypassed, graphMode, rate, model) {
        val base = if (bypassed || bands.none { it.enabled }) FloatArray(RESPONSE_POINTS) else compute(bands, preampTenths)
        val offset = when {
            bypassed -> 0f
            graphMode == "level" -> preampTenths / 10f
            else -> -interpolateResponse(base, 1000.0)
        }
        FloatArray(RESPONSE_POINTS) { base[it] + offset }
    }
    // One entry per band, so a drag recomputes only the band that moves.
    val bandCurves = bands.map { band ->
        remember(band, bypassed, rate, model) {
            if (bypassed || !band.enabled || band.tenthsDb == 0 && band.type !in cutTypes) null else compute(listOf(band), 0)
        }
    }

    val currentBands by rememberUpdatedState(bands)
    val currentDrag by rememberUpdatedState(drag)
    val currentDac by rememberUpdatedState(dac)
    var dragging by remember { mutableStateOf<Int?>(null) }
    val haptic = LocalHapticFeedback.current
    val measurer = rememberTextMeasurer()
    val axisStyle = MaterialTheme.typography.labelSmall.tabular.copy(color = colors.onSurfaceVariant)
    val handleStyle = MaterialTheme.typography.labelSmall.copy(color = glacier.onPlot, fontWeight = FontWeight.SemiBold)

    val label = description ?: appString(
        if (bypassed) R.string.sem_graph_desc_bypassed else R.string.sem_graph_desc,
        bands.count { it.enabled }, Parameter.Gain.format(preampTenths),
        appString(if (drag != null) R.string.sem_graph_drag_hint else R.string.sem_graph_readonly),
    )
    val gestures = if (drag == null) Modifier else Modifier.pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown()
            val plot = Plot(this, Size(size.width.toFloat(), size.height.toFloat()))
            val index = plot.hit(down.position, currentBands, 28.dp.toPx()) ?: return@awaitEachGesture
            currentDrag?.onSelect(index)
            val moved = awaitTouchSlopOrCancellation(down.id) { change, _ -> change.consume() }
                ?: return@awaitEachGesture
            val start = currentBands[index]
            var lastHz = start.hz
            dragging = index
            haptic.performHapticFeedback(HapticFeedbackType.LongPress)
            currentDrag?.onBegin()
            try {
                drag(moved.id) { change ->
                    val offset = change.position - down.position
                    var hz = (start.hz * 10.0.pow(offset.x / plot.width * 3.0)).roundToInt()
                    if (currentDrag?.snapFrequency == true) {
                        hz = snapToIso(hz)
                        if (hz != lastHz) haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        lastHz = hz
                    }
                    val gain = start.tenthsDb - (offset.y / plot.height * 2 * GRAPH_DB * 10).roundToInt()
                    val band = start.copy(
                        hz = hz.coerceIn(currentDac?.frequency ?: Parameter.Frequency.range),
                        tenthsDb = gain.coerceIn(currentDac?.gain ?: Parameter.Gain.range),
                    )
                    if (band != currentBands.getOrNull(index)) currentDrag?.onMove(index, band)
                    change.consume()
                }
            } finally {
                dragging = null
                currentDrag?.onEnd()
            }
        }
    }

    Canvas(modifier.clearAndSetSemantics { contentDescription = label }.then(gestures)) {
        val plot = Plot(this, size)
        fun text(value: String, x: Float, y: Float, align: Float, style: TextStyle = axisStyle) {
            val layout = measurer.measure(value, style)
            drawText(layout, topLeft = Offset(x - layout.size.width * align, y - layout.size.height / 2f))
        }

        val hairline = 1.dp.toPx()
        gridFrequencies.forEach { freq ->
            val x = plot.x(freq.toDouble()).coerceAtMost(plot.right - hairline)
            drawLine(if (freq == 1000) glacier.gridStrong else glacier.grid, Offset(x, plot.top), Offset(x, plot.bottom), hairline)
        }
        for (db in -18..18 step 6) {
            val y = plot.y(db.toFloat()).coerceAtLeast(hairline / 2)
            drawLine(if (db == 0) glacier.gridStrong else glacier.grid, Offset(plot.left, y), Offset(plot.right, y), hairline)
        }

        val labelRight = plot.left - 8.dp.toPx()
        text("dB", labelRight, 7.dp.toPx(), 1f)
        axisDecibels.forEach { db ->
            val value = if (db > 0) "+$db" else db.toString().replace('-', '−')
            text(value, labelRight, plot.y(db.toFloat()), 1f)
        }
        val labelY = plot.bottom + 13.dp.toPx()
        text("Hz", labelRight, labelY, 1f)
        gridFrequencies.forEachIndexed { index, freq ->
            val x = plot.x(freq.toDouble())
            val last = index == gridFrequencies.lastIndex
            // The last label is right-aligned: leave it room on narrow plots.
            if (!last && x > plot.right - 40.dp.toPx()) return@forEachIndexed
            text(shortFrequency(freq), x, labelY, if (index == 0) 0f else if (last) 1f else 0.5f)
        }

        clipRect(plot.left, plot.top, plot.right, plot.bottom) {
            val dashes = PathEffect.dashPathEffect(floatArrayOf(5.dp.toPx(), 4.dp.toPx()))
            curves.filter { it.visible }.forEach { curve ->
                if (curve.kind == CurveKind.TARGET) {
                    val points = curve.points.map { (freq, db) -> freq to db.toFloat() }
                    line(plot, points, colors.onSurfaceVariant, 1.5.dp.toPx(), dashes)
                } else {
                    val color = glacier.band(curve.colorIndex)
                    val raw = curve.points.map { (freq, db) -> freq to db.toFloat() }
                    line(plot, raw, color.copy(alpha = 0.6f), hairline)
                    val equalized = raw.map { (freq, db) -> freq to db + interpolateResponse(response, freq) }
                    line(plot, equalized, color, 2.dp.toPx())
                }
            }
            bandCurves.forEachIndexed { index, values ->
                if (values == null) return@forEachIndexed
                val active = index == selected
                line(
                    plot, values.toPoints(), glacier.band(index).copy(alpha = if (active) 0.6f else 0.22f),
                    (if (active) 1.5.dp else 1.dp).toPx(),
                )
            }
            val points = response.toPoints()
            val area = path(plot, points)
            area.lineTo(plot.right, plot.y(0f))
            area.lineTo(plot.left, plot.y(0f))
            area.close()
            drawPath(area, glacier.curve.copy(alpha = 0.12f))
            line(plot, points, glacier.curve, 2.5.dp.toPx())
        }

        if (drag == null) return@Canvas
        // The selected handle last, so a neighbor never covers it.
        bands.indices.filter { bands[it].enabled }.sortedBy { it == selected }.forEach { index ->
            val center = plot.handle(bands[index])
            val color = glacier.band(index)
            if (index == selected) drawCircle(color.copy(alpha = 0.55f), 15.dp.toPx(), center)
            drawCircle(colors.background, 12.dp.toPx(), center)
            drawCircle(color, 10.dp.toPx(), center)
            text((index + 1).toString(), center.x, center.y, 0.5f, handleStyle)
        }
        // A finger hides the handle and the inspector may be scrolled away.
        dragging?.let(bands::getOrNull)?.let { band ->
            val value = "${band.hz} Hz, ${Parameter.Gain.format(band.tenthsDb)} dB"
            val layout = measurer.measure(value, axisStyle.copy(color = colors.onSurface, fontSize = 12.sp))
            val center = plot.handle(band)
            val pad = 8.dp.toPx()
            val box = Size(layout.size.width + 2 * pad, layout.size.height + pad)
            val x = (center.x - box.width / 2).coerceIn(plot.left, maxOf(plot.left, plot.right - box.width))
            val above = center.y - 56.dp.toPx() - box.height
            val y = if (above >= 0f) above else center.y + 32.dp.toPx()
            drawRoundRect(glacier.popover, Offset(x, y), box, androidx.compose.ui.geometry.CornerRadius(8.dp.toPx()))
            drawText(layout, topLeft = Offset(x + pad, y + pad / 2))
        }
    }
}

private fun FloatArray.toPoints(): List<Pair<Double, Float>> = mapIndexed { index, db -> responseFrequency(index) to db }

private fun path(plot: Plot, points: List<Pair<Double, Float>>) = Path().apply {
    points.forEachIndexed { index, (freq, db) ->
        if (index == 0) moveTo(plot.x(freq), plot.y(db)) else lineTo(plot.x(freq), plot.y(db))
    }
}

private fun DrawScope.line(
    plot: Plot, points: List<Pair<Double, Float>>, color: Color, width: Float, effect: PathEffect? = null,
) {
    if (points.size >= 2) drawPath(path(plot, points), color, style = Stroke(width, join = StrokeJoin.Round, pathEffect = effect))
}

/** Names the curves drawn beside the EQ. Empty when there are none. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun GraphLegend(curves: List<Curve>, modifier: Modifier = Modifier) {
    val glacier = LocalGlacierColors.current
    val colors = MaterialTheme.colorScheme
    val visible = curves.filter { it.visible }
    val measurements = visible.filter { it.kind == CurveKind.MEASUREMENT }
    FlowRow(modifier, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        visible.filter { it.kind == CurveKind.TARGET }.forEach {
            LegendItem(it.name, colors.onSurfaceVariant, dashed = true)
        }
        measurements.forEach {
            LegendItem(appString(R.string.curve_eq_applied, it.name), glacier.band(it.colorIndex))
            LegendItem(appString(R.string.curve_raw, it.name), glacier.band(it.colorIndex).copy(alpha = 0.6f))
        }
        if (visible.isNotEmpty() && measurements.isEmpty()) LegendItem(appString(R.string.curve_eq), glacier.curve)
    }
}

@Composable
private fun LegendItem(name: String, color: Color, dashed: Boolean = false) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Canvas(Modifier.size(20.dp, 8.dp)) {
            val effect = if (dashed) PathEffect.dashPathEffect(floatArrayOf(5.dp.toPx(), 2.5.dp.toPx())) else null
            drawLine(color, Offset(0f, center.y), Offset(size.width, center.y), 2.dp.toPx(), pathEffect = effect)
        }
        Spacer(Modifier.width(8.dp))
        Text(name, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
