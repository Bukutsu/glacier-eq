package com.bukutsu.glaciereq.dev

import android.app.Application
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Shifts a curve so its value at 1 kHz is 0 dB, matching measurement normalization. */
internal fun normalizeCurveAt1k(points: List<Pair<Double, Double>>): List<Pair<Double, Double>> {
    if (points.isEmpty()) return points
    val at1k = when {
        points.first().first >= 1000.0 -> points.first().second
        points.last().first <= 1000.0 -> points.last().second
        else -> {
            val hi = points.indexOfFirst { it.first >= 1000.0 }
            val lo = points[hi - 1]
            val up = points[hi]
            val t = (1000.0 - lo.first) / (up.first - lo.first)
            lo.second + t * (up.second - lo.second)
        }
    }
    return points.map { it.first to it.second - at1k }
}

internal enum class CurveKind { MEASUREMENT, TARGET }

internal data class Curve(
    val name: String,
    val kind: CurveKind,
    val points: List<Pair<Double, Double>>,
    val visible: Boolean = true,
    val colorIndex: Int = 0,
)

internal data class EditorSnapshot(val bands: List<Band>, val preampTenths: Int)

/**
 * The one editor document shared by the demo, offline editing, profile loads
 * and a connected DAC. History entries are whole-document snapshots.
 */
internal class EditorModel(app: Application) : AndroidViewModel(app) {
    private val prefs = app.getSharedPreferences("glacier", Context.MODE_PRIVATE)

    var bands by mutableStateOf(demoBands)
        private set
    var preampTenths by mutableIntStateOfCompat(0)
        private set
    var profileName by mutableStateOf<String?>(null)
        private set
    var selected by mutableStateOf(0)
        private set
    var curves by mutableStateOf(emptyList<Curve>())
        private set
    var message by mutableStateOf("")
        private set
    var canUndo by mutableStateOf(false)
        private set
    var canRedo by mutableStateOf(false)
        private set

    private var baseline: EditorSnapshot = EditorSnapshot(demoBands, 0)
    private val undoStack = ArrayDeque<EditorSnapshot>()
    private val redoStack = ArrayDeque<EditorSnapshot>()

    /** Draft saved by a previous session, waiting for Restore/Discard. */
    var pendingDraft by mutableStateOf<EditorSnapshot?>(null)
        private set
    var pendingDraftName by mutableStateOf<String?>(null)
        private set

    val dirty: Boolean get() = bands != baseline.bands || preampTenths != baseline.preampTenths

    // Before init, which fills it: a later initializer would empty it again.
    private var builtinCurveNames: Set<String> = emptySet()

    init {
        val draft = prefs.getString("draft_json", null) ?: prefs.getString("working_draft_json", null)
        if (draft != null) {
            try {
                val parsed = bandsFromJson(JSONObject(draft))
                pendingDraft = EditorSnapshot(parsed.first, parsed.second)
                pendingDraftName = prefs.getString("draft_name", null) ?: prefs.getString("working_draft_name", null)
                if (prefs.getString("draft_json", null) == null) {
                    prefs.edit()
                        .putString("draft_json", draft)
                        .putString("draft_name", pendingDraftName)
                        .remove("working_draft_json")
                        .remove("working_draft_name")
                        .apply()
                }
            } catch (_: Exception) {
                prefs.edit().remove("draft_json").remove("working_draft_json").apply()
            }
        }
        runCatching {
            val names = getApplication<android.app.Application>().assets.list("targets") ?: emptyArray()
            builtinCurveNames = names.filter { it.endsWith(".txt") }.map { it.removeSuffix(".txt") }.toSet()
            curves = names.filter { it.endsWith(".txt") }.sorted().mapIndexedNotNull { index, file ->
                runCatching {
                    val text = getApplication<android.app.Application>().assets.open("targets/$file").bufferedReader().use { it.readText() }
                    Curve(file.removeSuffix(".txt"), CurveKind.TARGET, normalizeCurveAt1k(AppStores.core.parseCurvePoints(text)), visible = false, colorIndex = index)
                }.getOrNull()
            }
            // Restore user curves persisted by earlier sessions (the original
            // app persists its trace library the same way).
            val stored = org.json.JSONArray(prefs.getString("curves_json", "[]") ?: "[]")
            val restored = List(stored.length()) { i ->
                val o = stored.getJSONObject(i)
                val pts = o.getJSONArray("points")
                val points = List(pts.length()) { j ->
                    val pt = pts.getJSONArray(j)
                    pt.getDouble(0) to pt.getDouble(1)
                }.filter { it.first.isFinite() && it.second.isFinite() && it.first > 0 }
                Curve(
                    o.getString("name"),
                    if (o.optString("kind") == "TARGET") CurveKind.TARGET else CurveKind.MEASUREMENT,
                    points,
                    o.optBoolean("visible", true),
                    o.optInt("colorIndex", 0),
                )
            }.filter { it.points.size >= 2 && it.name !in builtinCurveNames }
            curves = curves + restored
            // Built-in target visibility is not persisted with user curves;
            // the legacy import hands its active built-ins over exactly once.
            val legacyActive = runCatching {
                val names = org.json.JSONArray(prefs.getString("legacy_active_target_names", "[]") ?: "[]")
                (0 until names.length()).map { names.optString(it) }.filter { it.isNotBlank() }.toSet()
            }.getOrDefault(emptySet())
            if (legacyActive.isNotEmpty()) {
                curves = curves.map { if (it.name in legacyActive) it.copy(visible = true) else it }
                prefs.edit().remove("legacy_active_target_names").apply()
            }
        }
    }

    // Tuning session state, hoisted so switching destinations keeps work.
    var tuningGenerated by mutableStateOf<Reading?>(null)
    var tuningGenerating by mutableStateOf(false)
    var tuningToken by mutableStateOf(0)
    var lastEqReading by mutableStateOf<Reading?>(null)
    var onlineDevices by mutableStateOf(emptyList<OnlineDevice>())
    var onlineDatabaseJson by mutableStateOf<JSONObject?>(null)
    var onlineFrequencies by mutableStateOf(emptyList<Double>())
    var onlineAddedIds by mutableStateOf(emptySet<String>())

    /** Runs tuning generation in the model scope so leaving the screen cannot strand it. */
    fun runTuning(work: suspend () -> Reading) {
        if (tuningGenerating) return
        val token = tuningToken
        tuningGenerating = true
        tuningGenerated = null
        viewModelScope.launch {
            try {
                val result = work()
                if (tuningToken == token) tuningGenerated = result
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                updateMessage("Could not generate EQ: " + e.message)
            } finally {
                tuningGenerating = false
            }
        }
    }

    fun updateMessage(text: String) { message = text }

    fun select(index: Int) {
        selected = index.coerceIn(0, (bands.size - 1).coerceAtLeast(0))
    }


    private fun snapshot() = EditorSnapshot(bands, preampTenths)

    private fun record() {
        undoStack.addLast(snapshot())
        if (undoStack.size > 100) undoStack.removeFirst()
        redoStack.clear()
        syncHistory()
    }

    private fun syncHistory() {
        canUndo = undoStack.isNotEmpty()
        canRedo = redoStack.isNotEmpty()
    }

    private fun persistDraft() {
        val edit = prefs.edit()
        if (dirty) {
            edit.putString("working_draft_json", bandsToJson(bands, preampTenths).toString())
                .putString("working_draft_name", profileName)
        } else {
            // Nothing unfinished: do not offer to restore a saved state.
            edit.remove("working_draft_json").remove("working_draft_name")
        }
        edit.apply()
    }

    /**
     * Auto preamp: keep the preamp at minus the peak enabled filter gain,
     * so the loudest boost never clips. No-op when the setting is off.
     */
    fun applyAutoPreamp() {
        if (AppStores.settingsOrNull()?.autoPreamp != true) return
        val peak = bands.filter { it.enabled }.maxOfOrNull { it.tenthsDb } ?: 0
        var target = -maxOf(0, peak)
        // Whole-dB DACs get a whole-dB preamp, rounded down so the headroom
        // is never smaller than the boost.
        if (integerPreamp) target = Math.floorDiv(target, 10) * 10
        target = target.coerceIn(preampLimits.first, preampLimits.last)
        if (target != preampTenths) preampTenths = target
    }

    /** Device preamp limits, kept in sync by the EQ screen. */
    var preampLimits: IntRange = -160..60
    var integerPreamp: Boolean = false

    fun editBand(index: Int, band: Band) {
        if (bands[index] == band) return
        record()
        bands = bands.toMutableList().apply { set(index, band) }
        applyAutoPreamp()
        persistDraft()
    }

    private var transientSnapshot: EditorSnapshot? = null

    /** Start a graph drag: edits apply live without flooding undo history. */
    fun beginTransientEdit() {
        transientSnapshot = snapshot()
    }

    fun editBandLive(index: Int, band: Band) {
        if (bands[index] == band) return
        bands = bands.toMutableList().apply { set(index, band) }
        applyAutoPreamp()
    }

    /** Finish a graph drag as a single undo step. */
    fun editPreampLive(tenths: Int) {
        val clamped = tenths.coerceIn(preampLimits)
        if (preampTenths != clamped) preampTenths = clamped
    }

    fun endTransientEdit() {
        val start = transientSnapshot ?: return
        transientSnapshot = null
        if (start != snapshot()) {
            undoStack.addLast(start)
            if (undoStack.size > 100) undoStack.removeFirst()
            redoStack.clear()
            syncHistory()
        }
        persistDraft()
    }

    fun setPreamp(tenths: Int) {
        if (tenths == preampTenths) return
        record()
        preampTenths = tenths
        persistDraft()
    }

    fun addBand(default: Band): Int {
        record()
        val index = bands.size
        bands = bands + default
        selected = index
        applyAutoPreamp()
        persistDraft()
        return index
    }

    /** Switches the first disabled band back on, or appends one, and selects it. */
    fun addNextBand(maxBands: Int, limits: IntRange?) {
        val range = limits ?: Parameter.Frequency.range
        val index = bands.indexOfFirst { !it.enabled }
        if (index < 0) {
            if (bands.size < maxBands) addBand(Band(defaultBandFreq(bands.size, maxBands).coerceIn(range), 0, 100))
            return
        }
        val band = bands[index]
        // An untuned band gets the device's spread starting frequency;
        // a band with real settings keeps them.
        val hz = if (band.tenthsDb == 0) defaultBandFreq(index, maxBands).coerceIn(range) else band.hz
        editBand(index, band.copy(enabled = true, hz = hz))
        select(index)
    }

    /** Switches a band off and selects another. DACs have a fixed number of bands, so it stays in the list. */
    fun disableBand(index: Int) {
        editBand(index, bands[index].copy(enabled = false))
        select(bands.indexOfFirst { it.enabled }.coerceAtLeast(0))
    }

    fun isBuiltIn(curve: Curve): Boolean = curve.name in builtinCurveNames

    /** Replace the document (profile, DAC read, AutoEQ result, restore). */
    fun load(loaded: List<Band>, preamp: Int, name: String?, markBaseline: Boolean = false) {
        record()
        bands = loaded
        preampTenths = preamp
        profileName = name
        selected = 0
        if (markBaseline) baseline = snapshot()
        persistDraft()
    }

    fun loadReading(reading: Reading) = load(reading.bands, reading.preampTenths, null, markBaseline = true)

    /**
     * The DAC stored [written] and reported [verified]. Edits made while it
     * was writing stay, as unsaved changes; values the DAC adjusted are shown.
     */
    fun markWritten(dac: Dac, written: EditorSnapshot, verified: Reading) {
        lastEqReading = verified
        when {
            snapshot() != written -> baseline = written
            dac.holds(verified, bands, preampTenths) -> markSaved(profileName)
            else -> loadReading(verified)
        }
    }

    fun markSaved(name: String?) {
        baseline = snapshot()
        profileName = name
        prefs.edit().remove("draft_json").remove("draft_name").remove("working_draft_json").remove("working_draft_name").apply()
        pendingDraft = null
        pendingDraftName = null
    }

    fun resetAll(flat: List<Band>) {
        record()
        bands = flat
        preampTenths = 0
        selected = 0
        profileName = null
        persistDraft()
    }

    fun undo() {
        val previous = undoStack.removeLastOrNull() ?: return
        redoStack.addLast(snapshot())
        bands = previous.bands
        preampTenths = previous.preampTenths
        selected = minOf(selected, bands.lastIndex)
        syncHistory()
        persistDraft()
    }

    fun redo() {
        val next = redoStack.removeLastOrNull() ?: return
        undoStack.addLast(snapshot())
        bands = next.bands
        preampTenths = next.preampTenths
        selected = minOf(selected, bands.lastIndex)
        syncHistory()
        persistDraft()
    }

    fun restorePendingDraft() {
        val draft = pendingDraft ?: return
        load(draft.bands, draft.preampTenths, pendingDraftName)
        pendingDraft = null
        pendingDraftName = null
        prefs.edit().remove("draft_json").remove("draft_name").remove("working_draft_json").remove("working_draft_name").apply()
        message = "Draft restored."
    }

    fun discardPendingDraft() {
        pendingDraft = null
        pendingDraftName = null
        prefs.edit().remove("draft_json").remove("draft_name").remove("working_draft_json").remove("working_draft_name").apply()
    }

    private fun persistCurves() {
        val user = curves.filter { it.name !in builtinCurveNames }.takeLast(2000)
        val arr = org.json.JSONArray()
        user.forEach { curve ->
            val stride = if (curve.points.size > 2000) curve.points.size / 2000 + 1 else 1
            val pa = org.json.JSONArray()
            curve.points.filterIndexed { i, _ -> i % stride == 0 }
                .filter { it.first.isFinite() && it.second.isFinite() }
                .forEach { (f, db) -> pa.put(org.json.JSONArray().put(f).put(db)) }
            arr.put(
                org.json.JSONObject()
                    .put("name", curve.name)
                    .put("kind", curve.kind.name)
                    .put("points", pa)
                    .put("visible", curve.visible)
                    .put("colorIndex", curve.colorIndex),
            )
        }
        prefs.edit().putString("curves_json", arr.toString()).apply()
    }

    fun addCurve(curve: Curve) {
        var index = curve.colorIndex
        if (curves.any { it.colorIndex == index }) {
            index = 0
            while (curves.any { it.colorIndex == index }) index++
        }
        curves = curves + curve.copy(colorIndex = index)
        persistCurves()
    }

    fun setCurveVisible(index: Int, visible: Boolean) {
        curves = curves.mapIndexed { i, curve -> if (i == index) curve.copy(visible = visible) else curve }
        persistCurves()
    }

    fun removeCurve(index: Int) {
        curves = curves.filterIndexed { i, _ -> i != index }
        persistCurves()
    }

    fun toJson(): String = bandsToJson(bands, preampTenths).toString()
    fun autoEqText(): String = AppStores.core.autoEqText(bands, preampTenths)
}

internal fun mutableIntStateOfCompat(initial: Int) =
    androidx.compose.runtime.mutableIntStateOf(initial)
