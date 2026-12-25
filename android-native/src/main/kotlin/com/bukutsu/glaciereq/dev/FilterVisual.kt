package com.bukutsu.glaciereq.dev

import androidx.compose.animation.core.animate
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/**
 * Reconstruction-filter mode descriptions and simulated time/frequency
 * curves, ported from the original app's dacFilterModes module.
 */
internal data class FilterModeMeta(
    val name: String,
    val sound: String,
    val badge: String,
    val description: String,
    val phaseType: String,
    val rollOff: String,
)

internal val filterModeMetas = mapOf(
    "FAST-LL" to FilterModeMeta(
        "Fast roll-off, low latency", "Minimum phase", "No pre-ringing",
        "Fast roll-off with minimum phase and no pre-ringing.", "minimum", "fast",
    ),
    "FAST-PC" to FilterModeMeta(
        "Fast roll-off, phase compensated", "Linear phase", "Symmetric",
        "Fast roll-off with linear phase and a symmetric impulse response.", "linear", "fast",
    ),
    "Slow-LL" to FilterModeMeta(
        "Slow roll-off, low latency", "Minimum phase", "Gentle slope",
        "Slow roll-off with minimum phase and no pre-ringing.", "minimum", "slow",
    ),
    "Slow-PC" to FilterModeMeta(
        "Slow roll-off, phase compensated", "Linear phase", "Soft treble",
        "Slow roll-off with linear phase and a symmetric impulse response.", "linear", "slow",
    ),
    "NON-OS" to FilterModeMeta(
        "Non-oversampling (NOS)", "Direct NOS", "Zero ringing",
        "Bypasses digital interpolation, with a gradual reduction in high-frequency output.",
        "nos", "none",
    ),
)

internal val defaultFilterMeta = FilterModeMeta(
    "Standard interpolation", "Default", "Standard",
    "Standard digital filter applied by the hardware to convert samples to analog.",
    "linear", "fast",
)

internal fun filterModeMeta(mode: String): FilterModeMeta = filterModeMetas[mode] ?: defaultFilterMeta

internal const val FILTER_CURVE_POINTS = 181

private val filterCurveCache = mutableMapOf<Pair<String, Int>, Pair<FloatArray, FloatArray>>()

private fun filterCurves(mode: String, length: Int): Pair<FloatArray, FloatArray> =
    filterCurveCache.getOrPut(mode to length) {
        val json = JSONObject(AppStores.core.filterCurves(mode, length))
        fun values(name: String): FloatArray {
            val array = json.getJSONArray(name)
            return FloatArray(array.length()) { array.getDouble(it).toFloat() }
        }
        values("time") to values("freq")
    }

/** Impulse response over [-0.8, +0.8] ms at a 48 kHz base rate, peak 1.0. */
internal fun filterTimeCurve(mode: String, length: Int = FILTER_CURVE_POINTS): FloatArray =
    filterCurves(mode, length).first

/** Attenuation in dB over [10, 24] kHz, range [-60, 0]. */
internal fun filterFreqCurve(mode: String, length: Int = FILTER_CURVE_POINTS): FloatArray =
    filterCurves(mode, length).second

internal fun lerpCurve(a: FloatArray, b: FloatArray, t: Float): FloatArray {
    val len = minOf(a.size, b.size)
    return FloatArray(len) { i -> a[i] + (b[i] - a[i]) * t }
}

/**
 * Animated plot of the selected reconstruction filter's impulse or frequency
 * response, with the mode's sound character and description below it.
 */
@Composable
internal fun FilterModeVisual(modeKey: String) {
    val meta = filterModeMeta(modeKey)
    var domain by remember { mutableStateOf("time") }
    var fromMode by remember { mutableStateOf(modeKey) }
    var progress by remember { mutableFloatStateOf(1f) }
    LaunchedEffect(modeKey) {
        if (fromMode != modeKey) {
            progress = 0f
            animate(0f, 1f, animationSpec = androidx.compose.animation.core.tween(160)) { value, _ ->
                progress = value
            }
            fromMode = modeKey
        }
    }
    val fromCurve = if (domain == "time") filterTimeCurve(fromMode) else filterFreqCurve(fromMode)
    val toCurve = if (domain == "time") filterTimeCurve(modeKey) else filterFreqCurve(modeKey)
    val curve = if (fromMode == modeKey) toCurve else lerpCurve(fromCurve, toCurve, progress)
    val colors = MaterialTheme.colorScheme
    val curveColor = LocalGlacierColors.current.curve
    val measurer = rememberTextMeasurer()
    val axisStyle = MaterialTheme.typography.labelSmall.tabular.copy(color = colors.onSurfaceVariant)

    Column(Modifier.padding(vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(meta.sound, Modifier.weight(1f), color = colors.onSurfaceVariant)
            HelpIcon(meta.description)
            Segmented(listOf("Time", "Frequency"), if (domain == "time") 0 else 1, { domain = if (it == 0) "time" else "freq" })
        }
        Canvas(
            Modifier.fillMaxWidth().height(136.dp)
                .semantics { contentDescription = meta.name + ". " + meta.description },
        ) {
            val left = 30.dp.toPx()
            val right = size.width
            val top = 14.dp.toPx()
            val bottom = size.height - 22.dp.toPx()
            val plotW = right - left
            val plotH = bottom - top
            val grid = colors.onSurface.copy(alpha = 0.08f)
            val timeDomain = domain == "time"
            val yMin = if (timeDomain) -0.5f else -60f
            val yMax = if (timeDomain) 1.1f else 0f
            fun xFor(i: Int): Float = left + plotW * i / (curve.size - 1)
            fun yFor(v: Float): Float = top + plotH * (1f - (v - yMin) / (yMax - yMin))
            val yTicks = if (timeDomain) listOf(-0.5f, 0f, 0.5f, 1.0f)
                else listOf(0f, -12f, -24f, -36f, -48f, -60f)
            val xTicks = if (timeDomain) listOf(-0.6, -0.3, 0.0, 0.3, 0.6)
                else listOf(10.0, 14.0, 18.0, 20.0, 22.0, 24.0)
            val xMin = if (timeDomain) -0.8 else 10.0
            val xSpan = if (timeDomain) 1.6 else 14.0
            yTicks.forEach { tick ->
                val y = yFor(tick)
                drawLine(if (tick == 0f) colors.onSurfaceVariant else grid,
                    Offset(left, y), Offset(right, y), 1.dp.toPx())
            }
            xTicks.forEach { tick ->
                val x = left + plotW * ((tick - xMin) / xSpan).toFloat()
                drawLine(grid, Offset(x, top), Offset(x, bottom), 1.dp.toPx())
            }
            fun label(text: String, x: Float, y: Float, align: Float) {
                val layout = measurer.measure(text, axisStyle)
                val start = (x - layout.size.width * align).coerceAtMost(size.width - layout.size.width)
                drawText(layout, topLeft = Offset(start, y - layout.size.height / 2f))
            }
            yTicks.forEach { tick ->
                label(if (timeDomain) tick.toString() else tick.toInt().toString(), left - 6.dp.toPx(), yFor(tick), 1f)
            }
            xTicks.forEach { tick ->
                val x = left + plotW * ((tick - xMin) / xSpan).toFloat()
                label(if (timeDomain) tick.toString() else "${tick.toInt()}k", x, size.height - 8.dp.toPx(), 0.5f)
            }
            val baselineY = yFor(0f)
            val areaPath = Path()
            curve.forEachIndexed { i, v ->
                val p = Offset(xFor(i), yFor(v))
                if (i == 0) areaPath.moveTo(p.x, p.y) else areaPath.lineTo(p.x, p.y)
            }
            areaPath.lineTo(xFor(curve.size - 1), baselineY)
            areaPath.lineTo(xFor(0), baselineY)
            areaPath.close()
            drawPath(areaPath, curveColor.copy(alpha = 0.12f))
            val linePath = Path()
            curve.forEachIndexed { i, v ->
                val p = Offset(xFor(i), yFor(v))
                if (i == 0) linePath.moveTo(p.x, p.y) else linePath.lineTo(p.x, p.y)
            }
            drawPath(
                linePath, curveColor,
                style = Stroke(1.75.dp.toPx(), cap = StrokeCap.Round, join = androidx.compose.ui.graphics.StrokeJoin.Round),
            )
        }
    }
}
