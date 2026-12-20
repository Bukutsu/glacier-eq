package com.bukutsu.glaciereq.dev

import java.io.Serializable
import java.math.BigDecimal

// Display ticks only. Keep the full device snapshot for writes.
internal data class Band(
    val hz: Int, val tenthsDb: Int, val hundredthsQ: Int,
    val enabled: Boolean = true, val type: String = "PK",
) : Serializable

internal val isoFrequencies = listOf(
    20, 25, 31, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600,
    2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500, 16000, 20000,
)

internal fun snapToIso(hz: Int): Int = isoFrequencies.minByOrNull { kotlin.math.abs(it - hz) } ?: hz

internal val filterTypeLabels = listOf(
    "PK" to "Peak",
    "LSQ" to "Low shelf",
    "HSQ" to "High shelf",
    "HP" to "High pass",
    "LP" to "Low pass",
)

internal fun filterTypeLabel(code: String): String =
    filterTypeLabels.firstOrNull { it.first == code }?.second ?: code

/** Editor capability names ("LowShelf") to wire codes ("LSQ"). */
internal fun filterTypeCode(name: String): String = when (name) {
    "Peak" -> "PK"
    "LowShelf" -> "LSQ"
    "HighShelf" -> "HSQ"
    "HighPass" -> "HP"
    "LowPass" -> "LP"
    else -> name
}

internal val demoBands = listOf(
    Band(60, 45, 70),
    Band(250, -25, 120),
    Band(1000, 15, 100),
    Band(3200, -40, 175),
    Band(10000, 30, 80),
)

internal enum class Parameter(
    @androidx.annotation.StringRes val labelRes: Int, val unit: String, val range: IntRange, val scale: Int,
) {
    Frequency(R.string.param_frequency, "Hz", 20..20000, 0),
    Gain(R.string.param_gain, "dB", -120..120, 1),
    Quality(R.string.param_quality, "", 10..1000, 2);

    fun format(ticks: Int): String =
        BigDecimal.valueOf(ticks.toLong(), scale).toPlainString().replaceFirst("-", "−")

    fun parse(input: String, limits: IntRange = range): Int? {
        val decimal = input.trim().replace('−', '-').replace(',', '.')
        if (!decimal.matches(Regex("-?[0-9]*[.]?[0-9]+"))) return null
        val number = decimal.toBigDecimalOrNull() ?: return null
        return try {
            number.movePointRight(scale).intValueExact().takeIf { it in limits }
        } catch (_: ArithmeticException) {
            null
        }
    }
}

/** Starting frequency for a newly added band, spread over the audible
 * range (mirrors the original app's bandForAdd defaults). */
internal fun defaultBandFreq(index: Int, numBands: Int): Int {
    val spread = when (numBands) {
        5 -> listOf(63, 250, 1000, 4000, 12500)
        8 -> listOf(31, 80, 200, 500, 1250, 3150, 8000, 16000)
        else -> listOf(31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000)
    }
    return spread.getOrElse(index) { 1000 }
}

/**
 * The original app's "Default EQ": every band off at 0 dB with the spread
 * starting frequencies. A reset must not keep HighPass/LowPass types, since
 * those still cut at 0 dB.
 */
internal fun flatBands(numBands: Int): List<Band> =
    List(numBands) { index -> Band(defaultBandFreq(index, numBands), 0, 100, enabled = false) }
