package com.bukutsu.glaciereq.dev

import org.json.JSONArray
import org.json.JSONObject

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

/** Case-insensitive fuzzy search, shared with desktop (glacier-app online). */
internal fun fuzzyMatch(query: String, target: String): Boolean =
    AppStores.core.fuzzyMatch(query, target)

private fun qualityFromJson(value: JSONObject): MeasurementQuality = MeasurementQuality(
    rank = value.getInt("rank"),
    of = value.getInt("of"),
    agreement = value.getDouble("agreement"),
    confident = value.getBoolean("confident"),
)

private fun deviceFromJson(value: JSONObject): OnlineDevice = OnlineDevice(
    id = value.getString("id"),
    brand = value.getString("brand"),
    name = value.getString("name"),
    price = if (value.isNull("price")) null else value.getDouble("price"),
    source = value.getString("source"),
    quality = if (value.isNull("quality")) null else qualityFromJson(value.getJSONObject("quality")),
)

private fun deviceToJson(device: OnlineDevice): JSONObject = JSONObject()
    .put("id", device.id)
    .put("brand", device.brand)
    .put("name", device.name)
    .put("price", device.price ?: JSONObject.NULL)
    .put("source", device.source)
    .put(
        "quality",
        device.quality?.let { quality ->
            JSONObject()
                .put("rank", quality.rank)
                .put("of", quality.of)
                .put("agreement", quality.agreement)
                .put("confident", quality.confident)
        } ?: JSONObject.NULL,
    )

/** Prefer literal and single-word matches over matches scattered across a name. */
internal fun findOnlineMeasurements(
    devices: List<OnlineDevice>,
    query: String,
    owner: String? = null,
): Triple<List<OnlineDevice>, Int, List<String>> {
    val array = JSONArray()
    devices.forEach { array.put(deviceToJson(it)) }
    val result = JSONObject(AppStores.core.onlineFind(array.toString(), query, owner.orEmpty()))
    val found = result.getJSONArray("devices")
    val owners = result.getJSONArray("owners")
    return Triple(
        List(found.length()) { deviceFromJson(found.getJSONObject(it)) },
        result.getInt("total"),
        List(owners.length()) { owners.getString(it) },
    )
}

/** Rank every group of same-model measurements by agreement with the group consensus. */
internal fun rankMeasurements(
    frequencies: List<Double>,
    curves: Map<String, List<Double>>,
): Map<String, MeasurementQuality> {
    val freqArray = JSONArray()
    frequencies.forEach { freqArray.put(it) }
    val curvesJson = JSONObject()
    for ((id, values) in curves) {
        val array = JSONArray()
        values.forEach { array.put(it) }
        curvesJson.put(id, array)
    }
    val ranked = JSONObject(AppStores.core.onlineRank(freqArray.toString(), curvesJson.toString()))
    val result = mutableMapOf<String, MeasurementQuality>()
    val keys = ranked.keys()
    while (keys.hasNext()) {
        val id = keys.next()
        result[id] = qualityFromJson(ranked.getJSONObject(id))
    }
    return result
}

/** Short prefix for a ranked measurement, matching the web app labels. */
internal fun pickLabel(quality: MeasurementQuality): String = when {
    !quality.confident ->
        if (quality.rank == 1 && quality.of >= MIN_MEASUREMENTS_FOR_PICK) "No clear consensus \u00b7 " else ""
    quality.rank == 1 -> "\u2605 Best pick \u00b7 "
    quality.agreement > UNUSUAL_AGREEMENT_DB -> "Differs from others \u00b7 "
    quality.rank <= 3 -> "Good pick \u00b7 "
    else -> ""
}

/**
 * Parse a downloaded curves.json into the searchable device index,
 * best-ranked first per model. Parsing, ranking and search run in the
 * shared glacier-app implementation; the bridge drops unusable
 * measurements before the strict shared parser sees them.
 */
internal fun parseOnlineDatabase(database: JSONObject): List<OnlineDevice> {
    val raw = try {
        AppStores.core.onlineDevices(database.toString())
    } catch (error: RuntimeException) {
        throw IllegalArgumentException(error.message, error)
    }
    val parsed = JSONObject(raw)
    val skipped = parsed.optInt("skipped")
    if (skipped > 0) {
        AppStores.log("info", "online", "Skipped " + skipped + " unusable measurement(s) in the database")
    }
    val array = parsed.getJSONArray("devices")
    return List(array.length()) { deviceFromJson(array.getJSONObject(it)) }
}
