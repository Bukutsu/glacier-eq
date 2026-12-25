package com.bukutsu.glaciereq.dev

import android.hardware.usb.UsbDevice
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.pow
import kotlin.math.roundToInt

/** Points of a computed response, spaced evenly from 20 Hz to 20 kHz on a log axis. */
internal const val RESPONSE_POINTS = 160

internal interface ReportIo {
    fun read(timeout: Int): ByteArray
    fun write(reportId: Int, payload: ByteArray)
}

internal fun bandsToJson(bands: List<Band>, preampTenths: Int): JSONObject {
    val filters = JSONArray()
    bands.forEachIndexed { index, band ->
        filters.put(
            JSONObject()
                .put("index", index)
                .put("enabled", band.enabled)
                .put("freq", band.hz)
                .put("gain", band.tenthsDb / 10.0)
                .put("q", band.hundredthsQ / 100.0)
                .put("type", band.type),
        )
    }
    return JSONObject().put("filters", filters).put("globalGain", preampTenths / 10.0)
}

internal fun bandsFromJson(eq: JSONObject): Pair<List<Band>, Int> {
    val array = eq.getJSONArray("filters")
    val bands = List(array.length()) { index ->
        val filter = array.getJSONObject(index)
        Band(
            filter.getInt("freq"),
            (filter.getDouble("gain") * 10).roundToInt(),
            (filter.getDouble("q") * 100).roundToInt(),
            filter.optBoolean("enabled", true),
            filter.getString("type"),
        )
    }
    val preamp = (eq.optDouble("globalGain", eq.optDouble("global_gain", 0.0)) * 10).roundToInt()
    return bands to preamp
}

/** One device EQ snapshot. Keep the full JSON so untouched values keep their precision on write. */
internal class Reading(result: JSONObject) {
    private val eq = if (result.has("eq")) result.getJSONObject("eq") else result
    val warnings = if (result.has("warnings")) {
        result.getJSONArray("warnings").let { array -> List(array.length()) { array.getString(it) } }
    } else emptyList()
    val restarts = result.optBoolean("restarts", false)
    val bands: List<Band>
    val preampTenths: Int

    init {
        val parsed = bandsFromJson(eq)
        bands = parsed.first
        preampTenths = parsed.second
        require(bands.isNotEmpty()) { "The device returned no EQ bands" }
    }

    fun encode(edited: List<Band>, preampTenths: Int = this.preampTenths): String {
        require(edited.size == bands.size)
        val copy = JSONObject(eq.toString())
        val filters = copy.getJSONArray("filters")
        edited.forEachIndexed { index, band ->
            val original = bands[index]
            val filter = filters.getJSONObject(index)
            if (band.hz != original.hz) filter.put("freq", band.hz)
            if (band.tenthsDb != original.tenthsDb) filter.put("gain", band.tenthsDb / 10.0)
            if (band.hundredthsQ != original.hundredthsQ) filter.put("q", band.hundredthsQ / 100.0)
            if (band.enabled != original.enabled) filter.put("enabled", band.enabled)
            if (band.type != original.type) filter.put("type", band.type)
        }
        if (preampTenths != this.preampTenths) {
            copy.put("globalGain", preampTenths / 10.0)
            copy.remove("global_gain")
        }
        return copy.toString()
    }
}

/** Filters that shape the sound even at 0 dB. */
internal val cutTypes = setOf("HP", "LP")

/**
 * Whether a DAC that reported [stored] already holds the EQ in the editor.
 * One without per-band enable stores a disabled band as 0 dB.
 */
internal fun Dac.holds(stored: Reading, bands: List<Band>, preampTenths: Int): Boolean =
    stored.preampTenths == preampTenths && stored.bands.size == bands.size &&
        stored.bands.zip(bands).all { (on, wanted) ->
            on == wanted || !perBand && !wanted.enabled && on.tenthsDb == 0 && on.type !in cutTypes
        }

internal typealias EqData = Reading

internal class Dac private constructor(
    val vid: Int,
    val pid: Int,
    val product: String,
    val deviceName: String,
    val deviceId: Int,
    val manufacturer: String?,
    /** Null for the simulated DAC, which has no USB connection. */
    val usb: UsbDevice?,
    info: JSONObject,
) {
    private val device = info.getJSONObject("device")
    val name = device.getString("name")
    val hardwareEq = device.getBoolean("hardware_eq")
    val restart = info.getBoolean("restart")
    val perBand = device.getBoolean("supports_per_band_enable")
    val supportsRamApply = device.getBoolean("supports_ram_apply")
    val integerPreamp = device.getBoolean("integer_preamp")
    val controls = device.optString("controls").takeIf { it.isNotEmpty() && it != "null" }
    val status = device.optString("status")
    val family = device.optString("family")
    val responseModel = device.optString("response_model").ifEmpty { "CanonicalQ" }
    val numBands = device.getInt("num_bands")
    val sampleRate = device.optDouble("dsp_sample_rate", 48000.0)
    val slots = device.getJSONArray("user_eq_slots").let { array ->
        List(array.length()) { array.getInt(it) }
    }
    val filterTypes = device.getJSONArray("supported_filter_types").let { array ->
        List(array.length()) { array.getString(it) }
    }
    val spec: JSONObject? = device.optJSONObject("spec")

    private fun range(key: String, multiplier: Int): IntRange {
        val bounds = device.getJSONArray(key)
        return (bounds.getDouble(0) * multiplier).roundToInt()..(bounds.getDouble(1) * multiplier).roundToInt()
    }

    val frequency = range("freq_range", 1)
    val gain = range("band_gain_range", 10)
    val quality = range("q_range", 100)
    val preamp = range("global_gain_range", 10)

    val simulated get() = usb == null
    val label get() = if (deviceId >= 0 && simulated.not()) "$name ($deviceId)" else name

    companion object {
        fun fromUsb(usb: UsbDevice, info: JSONObject) = Dac(
            usb.vendorId, usb.productId, usb.productName.orEmpty(), usb.deviceName,
            usb.deviceId, usb.manufacturerName, usb, info,
        )

        fun simulated(info: JSONObject) = Dac(
            0x3302, 0x43E8, "", "Simulated TRN Black Pearl", -1, null, null, info,
        )
    }
}

internal class CatalogDevice(entry: JSONObject) {
    val name = entry.getString("name")
    val vid = entry.getInt("vendor_id")
    val pid = entry.optInt("product_id", 0).takeIf { entry.has("product_id") && entry.optInt("product_id", 0) != 0 }
    val status = entry.optString("status")
    val family = entry.optString("family")
    val hardwareEq = entry.getBoolean("hardware_eq")
    val controls = entry.optString("controls").takeIf { it.isNotEmpty() && it != "null" }
    val usbProductNames = entry.optJSONArray("usb_product_names")?.let { array ->
        List(array.length()) { array.getString(it) }
    } ?: emptyList()
    val numBands = entry.optInt("num_bands")
    val spec: JSONObject? = entry.optJSONObject("spec")
}

// Confined to the USB worker for sessions. Keep the nonce even after a failed transaction.
internal class Core {
    init { System.loadLibrary("glacier_android") }

    @JvmField var nonce = 0

    external fun exchange(
        vid: Int, pid: Int, product: String, io: ReportIo?, draft: String?, slot: Int,
        skipVerification: Boolean,
    ): String?

    external fun execute(
        vid: Int, pid: Int, product: String, io: ReportIo?, commandJson: String,
    ): String?

    external fun catalog(): String

    external fun response(
        peqJson: String, sampleRate: Double, model: String, freqsJson: String,
    ): String?

    external fun autoEq(
        vid: Int, pid: Int, product: String, measurementJson: String, targetJson: String,
        bands: Int, steps: Int, smooth: String, sampleRate: Double,
    ): String?

    external fun parseCurve(text: String): String?
    external fun parseAutoEq(text: String): String?
    external fun peqToAutoEq(json: String): String

    external fun fuzzyMatch(query: String, target: String): Boolean
    external fun onlineDevices(databaseJson: String): String
    external fun onlineFind(devicesJson: String, query: String, owner: String): String
    external fun onlineRank(frequenciesJson: String, curvesJson: String): String
    external fun filterCurves(mode: String, length: Int): String
    external fun themeTokens(json: String): String

    private fun checked(text: String?) =
        checkNotNull(text?.takeIf { it.isNotEmpty() }) { "Unknown USB device" }

    fun identify(usb: UsbDevice): Dac? {
        val product = usb.productName.orEmpty()
        val info = exchange(usb.vendorId, usb.productId, product, null, null, -1, false)
            ?.takeIf { it.isNotEmpty() } ?: return null
        return Dac.fromUsb(usb, JSONObject(info))
    }

    fun identifySimulated(): Dac {
        val info = exchange(0x3302, 0x43E8, "", null, null, -1, false)
        return Dac.simulated(JSONObject(checked(info)))
    }

    fun transact(dac: Dac, io: ReportIo, draft: String?, slot: Int, skipVerification: Boolean = false): Reading {
        val result = if (draft == null) {
            exchange(dac.vid, dac.pid, dac.product, io, null, slot, skipVerification)
        } else {
            exchange(dac.vid, dac.pid, dac.product, io, draft, slot, skipVerification)
        }
        return Reading(JSONObject(checked(result)))
    }

    /** Run one typed glacier-core device command. Returns the raw outcome JSON. */
    fun execute(dac: Dac, io: ReportIo, command: JSONObject): String =
        checked(execute(dac.vid, dac.pid, dac.product, io, command.toString()))

    fun catalogDevices(): List<CatalogDevice> {
        val array = JSONArray(catalog())
        return List(array.length()) { CatalogDevice(array.getJSONObject(it)) }
    }

    fun responseValues(
        bands: List<Band>, preampTenths: Int, sampleRate: Double, model: String,
    ): FloatArray {
        val freqs = JSONArray()
        for (i in 0 until RESPONSE_POINTS) {
            freqs.put(20.0 * 1000.0.pow(i.toDouble() / (RESPONSE_POINTS - 1)))
        }
        val text = checked(
            response(bandsToJson(bands, preampTenths).toString(), sampleRate, model, freqs.toString()),
        )
        val array = JSONArray(text)
        return FloatArray(array.length()) { array.getDouble(it).toFloat() }
    }

    fun autoEq(
        dac: Dac?, measurement: List<Pair<Double, Double>>, target: List<Pair<Double, Double>>,
        bands: Int, steps: Int, smooth: String, sampleRate: Double,
    ): Reading {
        fun pointsJson(points: List<Pair<Double, Double>>): String {
            val array = JSONArray()
            points.forEach { (freq, db) -> array.put(JSONArray().put(freq).put(db)) }
            return array.toString()
        }
        val text = checked(
            autoEq(
                dac?.vid ?: 0, dac?.pid ?: 0, dac?.product.orEmpty(),
                pointsJson(measurement), pointsJson(target), bands, steps, smooth, sampleRate,
            ),
        )
        return Reading(JSONObject(text))
    }

    fun parseCurvePoints(text: String): List<Pair<Double, Double>> {
        val array = JSONArray(checked(parseCurve(text)))
        return List(array.length()) { index ->
            val point = array.getJSONArray(index)
            point.getDouble(0) to point.getDouble(1)
        }
    }

    fun parseAutoEqText(text: String): Triple<Reading, String?, List<String>> {
        val result = JSONObject(checked(parseAutoEq(text)))
        val reading = Reading(result)
        val warnings = result.getJSONArray("warnings").let { array ->
            List(array.length()) { array.getString(it) }
        }
        val name = if (result.isNull("name")) null else result.optString("name").takeIf { it.isNotEmpty() }
        return Triple(reading, name, warnings)
    }
    fun autoEqText(bands: List<Band>, preampTenths: Int): String =
        checked(peqToAutoEq(bandsToJson(bands, preampTenths).toString()))
}
