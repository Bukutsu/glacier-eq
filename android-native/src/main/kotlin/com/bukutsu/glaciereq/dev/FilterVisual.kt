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
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.sin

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

private fun sinc(x: Double): Double {
    if (abs(x) < 1e-6) return 1.0
    val pix = PI * x
    return sin(pix) / pix
}

internal const val FILTER_CURVE_POINTS = 181

/** Impulse response over [-0.8, +0.8] ms at a 48 kHz base rate, peak 1.0. */
internal fun filterTimeCurve(mode: String, length: Int = FILTER_CURVE_POINTS): FloatArray {
    val meta = filterModeMeta(mode)
    val samplePeriodMs = 1.0 / 48.0
    val stepMs = 1.6 / (length - 1)
    return FloatArray(length) { i ->
        val t = -0.8 + i * stepMs
        val n = t / samplePeriodMs
        val y = when (meta.phaseType) {
            "nos" -> if (abs(t) <= samplePeriodMs * 0.75) 1.0 else 0.0
            "minimum" -> when {
                t < -0.015 -> 0.0
                meta.rollOff == "fast" -> sinc(n) * exp(-0.065 * n)
                else -> sinc(0.65 * n) * exp(-0.16 * n)
            }
            else -> if (meta.rollOff == "fast") {
                sinc(n) * exp(-0.0032 * n * n)
            } else {
                sinc(0.65 * n) * exp(-0.022 * n * n)
            }
        }
        y.toFloat()
    }
}

/** Attenuation in dB over [10, 24] kHz, range [-60, 0]. */
internal fun filterFreqCurve(mode: String, length: Int = FILTER_CURVE_POINTS): FloatArray {
    val meta = filterModeMeta(mode)
    val stepKhz = 14.0 / (length - 1)
    return FloatArray(length) { i ->
        val f = 10.0 + i * stepKhz
        val db = when (meta.rollOff) {
            "none" -> {
                val sincVal = abs(sinc(f / 48.0))
                if (sincVal > 1e-4) 20.0 * (ln(sincVal) / ln(10.0)) else -40.0
            }
            "slow" -> if (f <= 15.0) 0.0 else -((f - 15.0) / 2.8).pow(2.2)
            else -> when {
                f <= 20.0 -> 0.0
                f <= 22.05 -> -(((f - 20.0) / 2.05).pow(2.5)) * 60.0
                else -> -60.0
            }
        }
        maxOf(-60.0, db).toFloat()
    }
}

internal fun lerpCurve(a: FloatArray, b: FloatArray, t: Float): FloatArray {
    val len = minOf(a.size, b.size)
    return FloatArray(len) { i -> a[i] + (b[i] - a[i]) * t }
}

/**
 * Animated plot of the selected reconstruction filter's impulse or frequency
 * response, with the mode's sound character and description below it.
 */
@OptIn(ExperimentalMaterial3Api::class)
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

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(meta.name, style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            SingleChoiceSegmentedButtonRow(Modifier.width(190.dp)) {
                listOf("time" to "Time", "freq" to "Frequency").forEachIndexed { index, (key, label) ->
                    SegmentedButton(
                        selected = domain == key,
                        onClick = { domain = key },
                        shape = SegmentedButtonDefaults.itemShape(index = index, count = 2),
                    ) { Text(label) }
                }
            }
        }
        Surface(
            color = colors.surfaceContainer,
            shape = MaterialTheme.shapes.large,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Canvas(
                Modifier.fillMaxWidth().height(136.dp).padding(4.dp)
                    .semantics { contentDescription = meta.name + ". " + meta.description },
            ) {
                val left = 40.dp.toPx()
                val right = size.width - 14.dp.toPx()
                val top = 14.dp.toPx()
                val bottom = size.height - 22.dp.toPx()
                val plotW = right - left
                val plotH = bottom - top
                val grid = colors.onSurface.copy(alpha = 0.16f)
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
                val labelPaint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
                    color = colors.onSurfaceVariant.toArgb()
                    textSize = 10.sp.toPx()
                    typeface = android.graphics.Typeface.MONOSPACE
                }
                labelPaint.textAlign = android.graphics.Paint.Align.RIGHT
                yTicks.forEach { tick ->
                    val label = if (timeDomain) tick.toString() else tick.toInt().toString()
                    drawContext.canvas.nativeCanvas.drawText(label, left - 4.dp.toPx(), yFor(tick) + 3.dp.toPx(), labelPaint)
                }
                labelPaint.textAlign = android.graphics.Paint.Align.CENTER
                xTicks.forEach { tick ->
                    val label = if (timeDomain) tick.toString() else tick.toInt().toString() + "k"
                    val x = left + plotW * ((tick - xMin) / xSpan).toFloat()
                    drawContext.canvas.nativeCanvas.drawText(label, x, size.height - 6.dp.toPx(), labelPaint)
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
                drawPath(areaPath, colors.primary.copy(alpha = 0.12f))
                val linePath = Path()
                curve.forEachIndexed { i, v ->
                    val p = Offset(xFor(i), yFor(v))
                    if (i == 0) linePath.moveTo(p.x, p.y) else linePath.lineTo(p.x, p.y)
                }
                drawPath(
                    linePath, colors.primary,
                    style = Stroke(1.75.dp.toPx(), cap = StrokeCap.Round, join = androidx.compose.ui.graphics.StrokeJoin.Round),
                )
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(meta.sound, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.SemiBold)
            Text(appString(R.string.text) + meta.badge, style = MaterialTheme.typography.bodySmall,
                color = colors.primary)
        }
        Text(meta.description, style = MaterialTheme.typography.bodySmall,
            color = colors.onSurfaceVariant)
    }
}
