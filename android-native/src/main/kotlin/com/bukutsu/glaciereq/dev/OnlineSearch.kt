package com.bukutsu.glaciereq.dev

import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.sqrt

internal data class MeasurementQuality(
    val rank: Int,
    val of: Int,
    val agreement: Double,
    val confident: Boolean,
)

internal data class OnlineDevice(
    val id: String,
    val brand: String,
    val name: String,
    val price: Double?,
    val source: String,
    val quality: MeasurementQuality?,
) {
    val displayName: String get() = if (brand.isEmpty()) name else "$brand $name"
}

internal const val ONLINE_RESULT_LIMIT = 50
internal const val MIN_MEASUREMENTS_FOR_PICK = 5
internal const val UNUSUAL_AGREEMENT_DB = 1.0

/** Case-insensitive fuzzy search: every query token must appear as a subsequence. */
internal fun fuzzyMatch(query: String, target: String): Boolean {
    val q = query.trim().lowercase()
    if (q.isEmpty()) return true
    val t = target.lowercase()
    return q.split(Regex("\\s+")).all { token -> isSubsequence(token, t) }
}

private fun isSubsequence(chars: String, target: String): Boolean {
    var ti = 0
    for (char in chars) {
        val found = target.indexOf(char, ti)
        if (found == -1) return false
        ti = found + 1
    }
    return true
}

/** Prefer literal and single-word matches over matches scattered across a name. */
internal fun findOnlineMeasurements(
    devices: List<OnlineDevice>,
    query: String,
    owner: String? = null,
): Triple<List<OnlineDevice>, Int, List<String>> {
    val normalized = query.trim().lowercase()
    val tokens = if (normalized.isEmpty()) emptyList() else normalized.split(Regex("\\s+"))
    val buckets = Array(3) { mutableListOf<OnlineDevice>() }
    val owners = sortedSetOf<String>()
    var total = 0
    for (device in devices) {
        val name = "${device.brand} ${device.name}".lowercase()
        val source = device.source.lowercase()
        val matchesName = normalized.isNotEmpty() && fuzzyMatch(normalized, name)
        val matchesSource = normalized.isNotEmpty() && fuzzyMatch(normalized, source)
        val matchesBoth = normalized.isNotEmpty() && fuzzyMatch(normalized, "$name $source")
        if (normalized.isNotEmpty() && !matchesName && !matchesSource && !matchesBoth) continue
        owners.add(device.source)
        if (normalized.isEmpty() || (owner != null && device.source != owner)) continue
        val words = name.split(Regex("\\s+"))
        val rank = when {
            !matchesName -> 2
            tokens.all { name.contains(it) } -> 0
            tokens.all { token -> words.any { fuzzyMatch(token, it) } } -> 1
            else -> 2
        }
        total++
        if (buckets[rank].size < ONLINE_RESULT_LIMIT) buckets[rank].add(device)
    }
    val results = buckets.flatMap { it }.take(ONLINE_RESULT_LIMIT)
    return Triple(results, total, owners.toList())
}

/** Same model across sources: ignore case, spaces and punctuation, keep the 5128 rig apart. */
internal fun modelKey(deviceId: String): String {
    val separator = deviceId.indexOf("::")
    if (separator < 0) return deviceId.lowercase()
    val rig = if (deviceId.slice(0 until separator).endsWith("5128")) "5128:" else ""
    return rig + deviceId.substring(separator + 2).lowercase().replace(Regex("[^\\p{L}\\p{N}()]+"), "")
}

private fun median(values: List<Double>): Double {
    val sorted = values.sorted()
    val mid = sorted.size / 2
    return if (sorted.size % 2 == 1) sorted[mid] else (sorted[mid - 1] + sorted[mid]) / 2
}

private fun rms(values: List<Double>): Double =
    if (values.isEmpty()) 0.0 else sqrt(values.sumOf { it * it } / values.size)

private fun roughness(curve: List<Double>): Double {
    val half = 2
    val residuals = mutableListOf<Double>()
    for (i in half until curve.size - half) {
        var sum = 0.0
        for (j in i - half..i + half) sum += curve[j]
        residuals.add(curve[i] - sum / 5)
    }
    return rms(residuals)
}

/**
 * Rank every group of same-model measurements. Levels are aligned at
 * 200 Hz-2 kHz, then each curve is scored by its distance from the group
 * median plus its own noise. Identical curves count once and share a rank.
 */
internal fun rankMeasurements(
    frequencies: List<Double>,
    curves: Map<String, List<Double>>,
): Map<String, MeasurementQuality> {
    val levelBand = frequencies.indices.filter { frequencies[it] in 200.0..2000.0 }
    val compareBand = frequencies.indices.filter { frequencies[it] in 20.0..8000.0 }
    if (levelBand.isEmpty() || compareBand.isEmpty()) return emptyMap()

    val groups = mutableMapOf<String, MutableList<String>>()
    for (id in curves.keys) {
        groups.getOrPut(modelKey(id)) { mutableListOf() }.add(id)
    }

    val ranked = mutableMapOf<String, MeasurementQuality>()
    for (ids in groups.values) {
        if (ids.size < 3) continue
        val byShape = mutableMapOf<String, MutableList<String>>()
        for (id in ids) {
            byShape.getOrPut(curves[id].orEmpty().joinToString(",")) { mutableListOf() }.add(id)
        }
        if (byShape.size < 3) continue
        val copies = byShape.values.toList()
        val distinct = copies.map { it.first() }
        val aligned = distinct.map { id ->
            val curve = curves[id].orEmpty()
            val level = levelBand.sumOf { curve.getOrElse(it) { 0.0 } } / levelBand.size
            curve.map { it - level }
        }
        val consensus = frequencies.indices.map { i -> median(aligned.map { it[i] }) }
        data class Scored(val id: String, val agreement: Double, val score: Double)
        val scored = distinct.mapIndexed { n, id ->
            val agreement = rms(compareBand.map { aligned[n][it] - consensus[it] })
            Scored(id, agreement, agreement + roughness(aligned[n]))
        }.sortedWith(compareBy<Scored> { it.score }.thenBy { it.id })
        val confident = scored.size >= MIN_MEASUREMENTS_FOR_PICK &&
            scored.first().agreement <= UNUSUAL_AGREEMENT_DB
        scored.forEachIndexed { index, entry ->
            val quality = MeasurementQuality(
                rank = index + 1,
                of = scored.size,
                agreement = entry.agreement,
                confident = confident,
            )
            val shape = curves[entry.id].orEmpty().joinToString(",")
            byShape[shape]?.forEach { copy -> ranked[copy] = quality }
        }
    }
    return ranked
}

/** Short prefix for a ranked measurement, matching the web app's labels. */
internal fun pickLabel(quality: MeasurementQuality): String = when {
    !quality.confident ->
        if (quality.rank == 1 && quality.of >= MIN_MEASUREMENTS_FOR_PICK) "No clear consensus · " else ""
    quality.rank == 1 -> "★ Best pick · "
    quality.agreement > UNUSUAL_AGREEMENT_DB -> "Differs from others · "
    quality.rank <= 3 -> "Good pick · "
    else -> ""
}

/** Parse a downloaded curves.json into the searchable device index, best-ranked first per model. */
internal fun parseOnlineDatabase(database: JSONObject): List<OnlineDevice> {
    val frequenciesArray = database.getJSONObject("meta").getJSONArray("frequencies")
    require(frequenciesArray.length() in 2..100_000) { "Unusable frequency axis" }
    val frequencies = List(frequenciesArray.length()) { index ->
        frequenciesArray.optDouble(index).also { value ->
            require(value.isFinite() && value in 20.0..20_000.0) { "Unusable frequency axis" }
        }
    }
    require(frequencies.zipWithNext().all { (a, b) -> b > a }) { "Unusable frequency axis" }
    val curvesObject = database.getJSONObject("curves")
    val curves = mutableMapOf<String, List<Double>>()
    var skipped = 0
    val ids = curvesObject.keys()
    while (ids.hasNext()) {
        val id = ids.next()
        // Usable ids are "source::name" and reach the UI as the display name.
        val separator = id.indexOf("::")
        val entry = curvesObject.optJSONObject(id)
        val values = entry?.optJSONArray("d")
        val usable = id.length <= 1024 && separator > 0 && separator + 2 < id.length &&
            values != null && values.length() == frequencies.size &&
            (0 until values.length()).all { values.optDouble(it).isFinite() }
        if (!usable) {
            skipped++
            continue
        }
        curves[id] = List(values!!.length()) { values.optDouble(it) }
    }
    if (skipped > 0) {
        AppStores.log("info", "online", "Skipped " + skipped + " unusable measurement(s) in the database")
    }
    val quality = rankMeasurements(frequencies, curves)
    val devices = curves.keys.map { id ->
        val separator = id.indexOf("::")
        val source = id.slice(0 until separator)
        val fullName = id.substring(separator + 2)
        val firstSpace = fullName.indexOf(' ')
        val brand = if (firstSpace > 0) fullName.substring(0, firstSpace) else source
        val name = if (firstSpace > 0) fullName.substring(firstSpace + 1) else fullName
        val priceValue = curvesObject.getJSONObject(id).opt("p")
        OnlineDevice(
            id = id,
            brand = brand,
            name = name,
            price = (priceValue as? Number)?.toDouble()?.takeIf { it.isFinite() },
            source = source,
            quality = quality[id],
        )
    }
    return devices.sortedWith(
        compareBy<OnlineDevice> { (it.brand + " " + it.name).lowercase() }
            .thenBy { it.quality?.rank ?: Int.MAX_VALUE }
            .thenBy { it.source },
    )
}
