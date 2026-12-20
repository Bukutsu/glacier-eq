package com.bukutsu.glaciereq.dev

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONObject
import java.io.File

/**
 * One-time import of the shipping Tauri app's data.
 *
 * Release builds share its application id, so after an in-place upgrade the
 * old files are still in this app's private storage. They are only read, never
 * modified, and the import runs once (guarded by a preference). Drafts and
 * curves lived in the WebView's storage, which this does not touch.
 */
internal object LegacyMigration {
    private const val MARKER = "legacy_migrated"

    private fun candidateDirs(context: Context): List<File> = listOf(
        context.filesDir,
        File(context.dataDir, "files"),
        context.dataDir,
        File(context.filesDir, "com.bukutsu.glaciereq"),
    ).distinct().filter { it.isDirectory }

    private fun find(context: Context, name: String): File? =
        candidateDirs(context).map { File(it, name) }.firstOrNull { it.exists() }

    /** Migrates settings and profiles. Returns a short summary, or null when there was nothing to do. */
    fun run(context: Context, prefs: SharedPreferences, profiles: ProfileStore, core: Core): String? {
        if (prefs.getBoolean(MARKER, false)) return null
        val settingsFile = find(context, "settings.json")
        val profilesDir = candidateDirs(context).map { File(it, "profiles") }.firstOrNull { it.isDirectory }
        if (settingsFile == null && profilesDir == null) return null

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

        edit.putBoolean(MARKER, true).apply()
        if (done.isEmpty()) return null
        return "Imported " + done.joinToString(", ") + " from the previous app."
    }
}
