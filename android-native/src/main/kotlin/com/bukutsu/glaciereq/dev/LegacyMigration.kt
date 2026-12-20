package com.bukutsu.glaciereq.dev

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * One-time import of the previous Android app's data.
 *
 * Release builds share its application id, so after an in-place upgrade the
 * old files are still in this app's private storage. They are only read, never
 * modified. Settings/profiles come from the app-data files; the draft, trace
 * library and curves come from the transitional legacy export
 * (legacy-webview.json), because those lived only in the previous app's private storage.
 * Each source is guarded by its own marker, so an export produced after the
 * native app already ran is still picked up once.
 */
internal object LegacyMigration {
    private const val MARKER = "legacy_migrated"
    private const val WEBVIEW_MARKER = "legacy_webview_migrated"
    private const val DRAFT_KEY = "glacier-editor-draft"
    private const val MEASUREMENTS_KEY = "glacier-measurements"
    private const val TARGETS_KEY = "glacier-user-targets"
    private const val ACTIVE_TARGETS_KEY = "glacier-active-targets"
    private const val LANGUAGE_KEY = "glacier.language"
    private const val GRAPH_MODE_KEY = "glacier-graph-view-mode"
    private const val BOOT_THEME_KEY = "glacier-boot-theme"
    private const val MAX_DRAFT_CHARS = 65_536
    private const val MAX_POINTS = 100_000
    private const val MAX_STORED_POINTS = 2_000

    private fun candidateDirs(context: Context): List<File> = listOf(
        context.filesDir,
        File(context.dataDir, "files"),
        context.dataDir,
        File(context.filesDir, "com.bukutsu.glaciereq"),
    ).distinct().filter { it.isDirectory }

    private fun find(context: Context, name: String): File? =
        candidateDirs(context).map { File(it, name) }.firstOrNull { it.exists() }

    /** Imports whatever legacy sources exist. Null when there was nothing new to do. */
    fun run(context: Context, prefs: SharedPreferences, profiles: ProfileStore, core: Core): String? {
        val settingsDone = prefs.getBoolean(MARKER, false)
        val webDone = prefs.getBoolean(WEBVIEW_MARKER, false)
        if (settingsDone && webDone) return null

        val settingsFile = if (settingsDone) null else find(context, "settings.json")
        val profilesDir = if (settingsDone) {
            null
        } else {
            candidateDirs(context).map { File(it, "profiles") }.firstOrNull { it.isDirectory }
        }
        val handoffFile = if (webDone) null else find(context, "legacy-webview.json")
        if (settingsFile == null && profilesDir == null && handoffFile == null) return null

        val done = mutableListOf<String>()
        val edit = prefs.edit()

        if (settingsFile != null) {
            runCatching {
                val settings = JSONObject(settingsFile.readText())
                val mapping = mapOf(
                    "theme" to "theme",
                    "live_apply" to "live_apply",
                    "snap_to_iso_frequencies" to "snap_iso",
                    "auto_pull_on_connect" to "auto_read",
                )
                mapping.forEach { (from, to) ->
                    if (!settings.has(from)) return@forEach
                    when (val value = settings.get(from)) {
                        is Boolean -> edit.putBoolean(to, value)
                        is String -> edit.putString(to, value)
                    }
                }
                if (settings.has("skip_push_verification")) {
                    edit.putBoolean("verify_writes", !settings.getBoolean("skip_push_verification"))
                }
                done += "settings"
            }.onFailure { AppStores.log("error", "migration", "Settings import failed: " + it.message) }
        }

        if (profilesDir != null) {
            var imported = 0
            profilesDir.listFiles { file -> file.isFile && file.name.endsWith(".txt") }?.forEach { file ->
                val name = file.name.removeSuffix(".txt")
                if (name.isBlank() || profiles.exists(name)) return@forEach
                runCatching {
                    val (reading, parsedName, _) = core.parseAutoEqText(file.readText())
                    profiles.save(parsedName?.takeIf { it.isNotBlank() } ?: name,
                        bandsToJson(reading.bands, reading.preampTenths).toString())
                    imported++
                }.onFailure {
                    AppStores.log("error", "migration", "Could not import " + file.name + ": " + it.message)
                }
            }
            if (imported > 0) done += imported.toString() + " profile(s)"
        }
        if (!settingsDone) edit.putBoolean(MARKER, true)

        if (handoffFile != null) {
            runCatching {
                done += importWebviewData(context, prefs, edit, handoffFile)
            }.onFailure {
                AppStores.log("error", "migration", "WebView import failed: " + it.message)
            }
            edit.putBoolean(WEBVIEW_MARKER, true)
        }

        edit.apply()
        if (done.isEmpty()) return null
        return "Imported " + done.joinToString(", ") + " from the previous app."
    }

    private fun storedValue(keys: JSONObject, key: String): String? {
        val value = keys.opt(key) ?: return null
        return if (value == JSONObject.NULL) null else value.toString()
    }

    private fun importWebviewData(
        context: Context,
        prefs: SharedPreferences,
        edit: SharedPreferences.Editor,
        file: File,
    ): List<String> {
        val root = JSONObject(file.readText())
        require(root.optInt("version") == 1) { "Unsupported legacy export version" }
        val keys = root.optJSONObject("keys") ?: error("Legacy export has no keys")
        val done = mutableListOf<String>()

        storedValue(keys, LANGUAGE_KEY)?.trim()?.takeIf { tag ->
            languageOptions.any { it.tag == tag }
        }?.let { edit.putString("language", it); done += "language" }

        val graphMode = storedValue(keys, GRAPH_MODE_KEY)?.trim()
        if (graphMode == "shape" || graphMode == "level") {
            edit.putString("graph_mode", graphMode)
            done += "graph mode"
        }
        if (prefs.getString("theme", null) == null) {
            storedValue(keys, BOOT_THEME_KEY)?.trim()?.takeIf { id ->
                themeOptions.any { it.id == id }
            }?.let { edit.putString("theme", it); done += "theme" }
        }

        if (importDraft(prefs, edit, storedValue(keys, DRAFT_KEY))) done += "draft"

        val activeIds = parseActiveTargetIds(storedValue(keys, ACTIVE_TARGETS_KEY))
        val counts = importCurves(context, prefs, edit, keys, activeIds)
        if (counts.first > 0) done += counts.first.toString() + " measurement(s)"
        if (counts.second > 0) done += counts.second.toString() + " target(s)"
        return done
    }

    private fun importDraft(
        prefs: SharedPreferences,
        edit: SharedPreferences.Editor,
        raw: String?,
    ): Boolean {
        if (raw.isNullOrBlank() || raw == "null") return false
        if (prefs.getString("draft_json", null) != null ||
            prefs.getString("working_draft_json", null) != null
        ) return false
        require(raw.length <= MAX_DRAFT_CHARS) { "Legacy draft is too large" }
        val draft = JSONObject(raw)
        require(draft.optInt("version") == 1) { "Unsupported legacy draft version" }
        val name = draft.optString("name").take(256)
        val peq = draft.optJSONObject("peq") ?: error("Legacy draft has no EQ")
        val filters = peq.optJSONArray("filters") ?: error("Legacy draft has no filters")
        require(filters.length() in 1..32) { "Legacy draft filter count is unusable" }

        val converted = JSONArray()
        for (index in 0 until filters.length()) {
            val filter = filters.optJSONObject(index) ?: error("Legacy draft filter is malformed")
            require(filter.optInt("index") == index) { "Legacy draft filter order is malformed" }
            require(filter.has("enabled") && filter.get("enabled") is Boolean) {
                "Legacy draft filter is malformed"
            }
            val freq = filter.optDouble("freq")
            val gain = filter.optDouble("gain")
            val q = filter.optDouble("q")
            require(freq.isFinite() && freq == Math.floor(freq) && freq in 1.0..65_535.0) {
                "Legacy draft frequency is unusable"
            }
            require(gain.isFinite() && q.isFinite() && q > 0.0) { "Legacy draft values are unusable" }
            converted.put(
                JSONObject()
                    .put("index", index)
                    .put("enabled", filter.getBoolean("enabled"))
                    .put("freq", freq.toInt())
                    .put("gain", gain)
                    .put("q", q)
                    .put("type", filterTypeCode(canonicalFilterType(filter.optString("filter_type")))),
            )
        }
        val gain = if (peq.has("global_gain")) peq.optDouble("global_gain") else peq.optDouble("globalGain")
        require(gain.isFinite()) { "Legacy draft preamp is unusable" }
        val native = JSONObject().put("filters", converted).put("globalGain", gain)
        bandsFromJson(native)
        edit.putString("draft_json", native.toString()).putString("draft_name", name)
        return true
    }

    private fun canonicalFilterType(raw: String): String {
        val normalized = raw.replace(Regex("\\s+"), "").lowercase()
        return when (normalized) {
            "lsq", "lsc", "ls", "lowshelf" -> "LowShelf"
            "hsq", "hsc", "hs", "highshelf" -> "HighShelf"
            "hp", "hpf", "highpass" -> "HighPass"
            "lp", "lpf", "lowpass" -> "LowPass"
            "pk", "peak" -> "Peak"
            else -> error("Unknown legacy filter type: " + raw)
        }
    }

    private fun parseActiveTargetIds(raw: String?): Set<String> {
        if (raw.isNullOrBlank()) return emptySet()
        return runCatching {
            val array = JSONArray(raw)
            (0 until array.length()).mapNotNull { i ->
                array.optString(i).takeIf { it.isNotBlank() }
            }.toSet()
        }.getOrElse {
            AppStores.log("error", "migration", "Active target list is unreadable: " + it.message)
            emptySet()
        }
    }

    private fun legacyPoints(rawArray: JSONArray?): List<Pair<Double, Double>> {
        if (rawArray == null || rawArray.length() > MAX_POINTS) return emptyList()
        val parsed = mutableListOf<Pair<Double, Double>>()
        for (i in 0 until rawArray.length()) {
            val point = rawArray.optJSONObject(i) ?: return emptyList()
            if (!point.has("freq") || !point.has("db")) return emptyList()
            val freq = point.optDouble("freq")
            val db = point.optDouble("db")
            if (!freq.isFinite() || !db.isFinite() || freq <= 0.0) return emptyList()
            parsed += freq to db
        }
        val sorted = parsed.sortedBy { it.first }
        val deduped = mutableListOf<Pair<Double, Double>>()
        for (point in sorted) {
            if (deduped.lastOrNull()?.first != point.first) deduped += point
        }
        if (deduped.size <= MAX_STORED_POINTS) return deduped
        val stride = deduped.size / MAX_STORED_POINTS + 1
        return deduped.filterIndexed { i, _ -> i % stride == 0 }
    }

    private fun legacyColorOrdinal(color: String): Int {
        val name = color.removePrefix("var(").removeSuffix(")").trim().substringAfterLast('-')
        return when (name) {
            "steel" -> 0
            "orange" -> 1
            "sea" -> 2
            "purple" -> 3
            "crimson" -> 4
            "yellow" -> 5
            else -> 6
        }
    }

    /** Imports measurements and user targets; returns measurement and target counts. */
    private fun importCurves(
        context: Context,
        prefs: SharedPreferences,
        edit: SharedPreferences.Editor,
        keys: JSONObject,
        activeTargetIds: Set<String>,
    ): Pair<Int, Int> {
        val existing = runCatching {
            JSONArray(prefs.getString("curves_json", "[]") ?: "[]")
        }.getOrElse {
            AppStores.log("error", "migration", "Existing curves are unreadable; skipping curve import: " + it.message)
            return 0 to 0
        }
        val existingKeys = mutableSetOf<String>()
        var nextColor = 0
        for (i in 0 until existing.length()) {
            val curve = existing.optJSONObject(i) ?: continue
            existingKeys += curve.optString("name") + "|" + curve.optString("kind")
            nextColor = maxOf(nextColor, curve.optInt("colorIndex", -1) + 1)
        }

        var measurements = 0
        var targets = 0
        fun importList(key: String, kind: CurveKind) {
            val raw = storedValue(keys, key) ?: return
            val array = runCatching { JSONArray(raw) }.getOrElse {
                AppStores.log("error", "migration", "Legacy " + kind.name.lowercase() + " list is unreadable: " + it.message)
                return
            }
            for (i in 0 until array.length()) {
                val trace = array.optJSONObject(i) ?: continue
                val id = trace.optString("id")
                val name = trace.optString("name")
                val color = trace.optString("color")
                if (id.isBlank() || name.isBlank() || color.isBlank()) continue
                val points = legacyPoints(trace.optJSONArray("points"))
                if (points.size < 2) continue
                val identity = name + "|" + kind.name
                if (!existingKeys.add(identity)) continue
                val visible = if (kind == CurveKind.MEASUREMENT) {
                    trace.optBoolean("visible", true)
                } else {
                    id in activeTargetIds
                }
                val pointsArray = JSONArray()
                points.forEach { (freq, db) -> pointsArray.put(JSONArray().put(freq).put(db)) }
                existing.put(
                    JSONObject()
                        .put("name", name)
                        .put("kind", kind.name)
                        .put("points", pointsArray)
                        .put("visible", visible)
                        .put("colorIndex", nextColor + legacyColorOrdinal(color)),
                )
                if (kind == CurveKind.MEASUREMENT) measurements++ else targets++
            }
        }
        importList(MEASUREMENTS_KEY, CurveKind.MEASUREMENT)
        importList(TARGETS_KEY, CurveKind.TARGET)

        if (measurements + targets > 0) edit.putString("curves_json", existing.toString())

        val builtinNames = runCatching {
            (context.assets.list("targets") ?: emptyArray())
                .filter { it.endsWith(".txt") }
                .map { it.removeSuffix(".txt") }
        }.getOrDefault(emptyList())
        val activeBuiltins = activeTargetIds.mapNotNull { id ->
            val slug = id.removePrefix("builtin-target:")
            if (slug == id) null else builtinNames.firstOrNull { name ->
                name.lowercase().replace(Regex("\\s+"), "-") == slug
            }
        }
        if (activeBuiltins.isNotEmpty()) {
            edit.putString("legacy_active_target_names", JSONArray(activeBuiltins).toString())
        }
        return measurements to targets
    }
}
