package com.bukutsu.glaciereq.dev

import android.app.Application
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import org.json.JSONObject

internal enum class CurveKind { MEASUREMENT, TARGET }

internal data class Curve(
    val name: String,
    val kind: CurveKind,
    val points: List<Pair<Double, Double>>,
    val visible: Boolean = true,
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
    var bypassed by mutableStateOf(false)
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

    init {
        val draft = prefs.getString("draft_json", null)
        if (draft != null) {
            try {
                val parsed = bandsFromJson(JSONObject(draft))
                pendingDraft = EditorSnapshot(parsed.first, parsed.second)
                pendingDraftName = prefs.getString("draft_name", null)
            } catch (_: Exception) {
                prefs.edit().remove("draft_json").apply()
            }
        }
    }

    fun updateMessage(text: String) { message = text }

    fun select(index: Int) {
        selected = index.coerceIn(0, (bands.size - 1).coerceAtLeast(0))
    }

    fun updateBypassed(value: Boolean) { bypassed = value }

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
        prefs.edit()
            .putString("draft_json", bandsToJson(bands, preampTenths).toString())
            .putString("draft_name", profileName)
            .apply()
    }

    fun editBand(index: Int, band: Band) {
        if (bands[index] == band) return
        record()
        bands = bands.toMutableList().apply { set(index, band) }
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
    }

    /** Finish a graph drag as a single undo step. */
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
        persistDraft()
        return index
    }

    fun removeBand(index: Int) {
        if (bands.size <= 1) return
        record()
        bands = bands.filterIndexed { i, _ -> i != index }
        selected = minOf(selected, bands.lastIndex)
        persistDraft()
    }

    fun resetBand(index: Int) {
        val original = baseline.bands.getOrNull(index) ?: Band(bands[index].hz, 0, 100)
        editBand(index, original.copy(tenthsDb = 0, enabled = true))
    }

    /** Replace the document (profile, DAC read, AutoEQ result, restore). */
    fun load(loaded: List<Band>, preamp: Int, name: String?, markBaseline: Boolean = false) {
        record()
        bands = loaded
        preampTenths = preamp
        profileName = name
        selected = 0
        if (markBaseline) baseline = EditorSnapshot(loaded, preamp)
        persistDraft()
    }

    fun loadReading(reading: Reading) = load(reading.bands, reading.preampTenths, null, markBaseline = true)

    fun markSaved(name: String?) {
        baseline = snapshot()
        profileName = name
        persistDraft()
    }

    fun resetAll(flat: List<Band>) {
        record()
        bands = flat
        preampTenths = 0
        selected = 0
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
        prefs.edit().remove("draft_json").apply()
        message = "Draft restored."
    }

    fun discardPendingDraft() {
        pendingDraft = null
        pendingDraftName = null
        prefs.edit().remove("draft_json").apply()
    }

    fun addCurve(curve: Curve) { curves = curves + curve }

    fun setCurveVisible(index: Int, visible: Boolean) {
        curves = curves.mapIndexed { i, curve -> if (i == index) curve.copy(visible = visible) else curve }
    }

    fun removeCurve(index: Int) {
        curves = curves.filterIndexed { i, _ -> i != index }
    }

    fun toJson(): String = bandsToJson(bands, preampTenths).toString()
}

internal fun mutableIntStateOfCompat(initial: Int) =
    androidx.compose.runtime.mutableIntStateOf(initial)
