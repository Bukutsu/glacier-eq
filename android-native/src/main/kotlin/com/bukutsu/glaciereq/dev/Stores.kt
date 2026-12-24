package com.bukutsu.glaciereq.dev

import android.app.Application
import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

internal class GlacierApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        // Before the stores read their preferences: the release build upgrades
        // the previous Android app in place, and its data is imported once.
        runCatching {
            LegacyMigration.run(
                this,
                getSharedPreferences("glacier", MODE_PRIVATE),
                ProfileStore(filesDir),
                AppStores.core,
            )?.let { AppStores.log("info", "migration", it) }
        }
        AppStores.init(this)
    }
}

/** App-wide stores, initialized from the Application so ViewModels can share them. */
internal object AppStores {
    private var prefs: SharedPreferences? = null
    private var filesDir: File? = null

    var settings: SettingsStore? = null
        private set
    val logs = LogStore()
    val core by lazy { Core() }

    @Synchronized
    fun init(context: Context) {
        if (prefs != null) return
        val app = context.applicationContext
        prefs = app.getSharedPreferences("glacier", Context.MODE_PRIVATE)
        filesDir = app.filesDir
        settings = SettingsStore(prefs!!)
    }

    fun settingsOrNull(): SettingsStore? = settings

    fun profiles(): ProfileStore = ProfileStore(checkNotNull(filesDir) { "App storage unavailable" })

    fun log(level: String, source: String, message: String) {
        logs.add(level, source, message)
    }
}

internal data class LanguageOption(val tag: String, val label: String)

internal val languageOptions = listOf(
    LanguageOption("system", "System"),
    LanguageOption("en", "English"),
    LanguageOption("de", "Deutsch"),
    LanguageOption("es", "Español"),
    LanguageOption("fr", "Français"),
    LanguageOption("ja", "日本語"),
    LanguageOption("pt-BR", "Português (Brasil)"),
    LanguageOption("th", "ไทย"),
    LanguageOption("zh-CN", "简体中文"),
)

internal class SettingsStore(private val prefs: SharedPreferences) {
    private val autoReadState = mutableStateOf(prefs.getBoolean("auto_read", true))
    private val verifyState = mutableStateOf(prefs.getBoolean("verify_writes", true))
    private val liveApplyState = mutableStateOf(prefs.getBoolean("live_apply", true))
    private val snapIsoState = mutableStateOf(prefs.getBoolean("snap_iso", true))
    private val showGraphState = mutableStateOf(prefs.getBoolean("show_graph", true))
    private val themeState = mutableStateOf(run {
        val stored = prefs.getString("theme", null)
        val migrated = prefs.getBoolean("theme_migrated_system_default", false)
        if (stored == null) {
            "system"
        } else if (!migrated && (stored == "tokyo-night" || stored == "auto")) {
            // One-time: installs that picked up the old Tokyo Night default
            // now follow the system (Material You) palette; an explicit
            // later choice is respected.
            prefs.edit()
                .putString("theme", "system")
                .putBoolean("theme_migrated_system_default", true)
                .apply()
            "system"
        } else {
            stored
        }
    })
    private val graphModeState = mutableStateOf(prefs.getString("graph_mode", "shape") ?: "shape")
    private val openOnAttachState = mutableStateOf(prefs.getBoolean("open_on_attach", false))
    private val languageState = mutableStateOf(prefs.getString("language", "system") ?: "system")
    private val autoPreampState = mutableStateOf(prefs.getBoolean("auto_preamp", true))
    private val autoSaveState = mutableStateOf(prefs.getBoolean("auto_save", true))
    private val customThemeState = mutableStateOf(
        CustomThemeData.fromJsonString(prefs.getString("custom_theme_json", null)),
    )

    var autoRead by autoReadState
        private set
    var verifyWrites by verifyState
        private set
    var liveApply by liveApplyState
        private set
    var snapIso by snapIsoState
        private set
    var showGraph by showGraphState
        private set
    var theme by themeState
        private set
    var graphMode by graphModeState
        private set
    var openOnAttach by openOnAttachState
    var language by languageState
    var autoPreamp by autoPreampState
    var autoSave by autoSaveState
        private set
    var customTheme by customThemeState
        private set

    fun updateAutoRead(value: Boolean) { autoReadState.value = value; prefs.edit().putBoolean("auto_read", value).apply() }
    fun updateVerifyWrites(value: Boolean) { verifyState.value = value; prefs.edit().putBoolean("verify_writes", value).apply() }
    fun updateLiveApply(value: Boolean) { liveApplyState.value = value; prefs.edit().putBoolean("live_apply", value).apply() }
    fun updateSnapIso(value: Boolean) { snapIsoState.value = value; prefs.edit().putBoolean("snap_iso", value).apply() }
    fun updateShowGraph(value: Boolean) { showGraphState.value = value; prefs.edit().putBoolean("show_graph", value).apply() }
    fun updateTheme(value: String) { themeState.value = value; prefs.edit().putString("theme", value).apply() }
    fun updateGraphMode(value: String) { graphModeState.value = value; prefs.edit().putString("graph_mode", value).apply() }
    fun updateOpenOnAttach(value: Boolean) { openOnAttachState.value = value; prefs.edit().putBoolean("open_on_attach", value).apply() }
    fun updateLanguage(value: String) { languageState.value = value; prefs.edit().putString("language", value).apply() }
    fun updateAutoPreamp(value: Boolean) { autoPreampState.value = value; prefs.edit().putBoolean("auto_preamp", value).apply() }
    fun updateAutoSave(value: Boolean) { autoSaveState.value = value; prefs.edit().putBoolean("auto_save", value).apply() }
    fun updateCustomTheme(value: CustomThemeData?) {
        customThemeState.value = value
        if (value == null) prefs.edit().remove("custom_theme_json").apply()
        else prefs.edit().putString("custom_theme_json", value.toJsonString()).apply()
    }
}

internal data class LogEntry(val time: Long, val level: String, val source: String, val message: String)

internal class LogStore {
    val entries = mutableStateListOf<LogEntry>()
    private var prefs: SharedPreferences? = null

    fun attach(prefs: SharedPreferences) {
        this.prefs = prefs
        runCatching {
            val arr = org.json.JSONArray(prefs.getString("diag_log", "[]") ?: "[]")
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                entries.add(LogEntry(o.getLong("t"), o.getString("l"), o.getString("s"), o.getString("m")))
            }
            while (entries.size > 300) entries.removeAt(0)
        }
    }

    fun add(level: String, source: String, message: String) {
        entries.add(LogEntry(System.currentTimeMillis(), level, source, message))
        while (entries.size > 500) entries.removeAt(0)
        persist()
    }

    fun clear() {
        entries.clear()
        prefs?.edit()?.remove("diag_log")?.apply()
    }

    private fun persist() {
        val p = prefs ?: return
        val arr = org.json.JSONArray()
        entries.takeLast(300).forEach { e ->
            arr.put(org.json.JSONObject().put("t", e.time).put("l", e.level).put("s", e.source).put("m", e.message))
        }
        p.edit().putString("diag_log", arr.toString()).apply()
    }

    fun report(deviceName: String?, deviceId: String?, protocol: String?, transport: String?): String {
        val lines = mutableListOf(
            "Glacier EQ Dev diagnostic report",
            "Generated: ${java.time.Instant.now()}",
            "App: 0.1-dev",
            "Runtime: Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})",
            "Platform: Android (${Build.SUPPORTED_ABIS.firstOrNull() ?: "unknown"})",
            "Device: ${if (deviceName != null) deviceName + (deviceId?.let { " ($it)" } ?: "") else "Not connected"}",
        )
        protocol?.let { lines.add("Protocol: $it") }
        transport?.let { lines.add("Transport: $it") }
        lines.add("")
        lines.add("Events (${entries.size}):")
        lines.add("----------------------------------------")
        entries.forEach { e ->
            lines.add("${java.time.Instant.ofEpochMilli(e.time)} [${e.level.uppercase()}] [${e.source}] ${e.message}")
        }
        return lines.joinToString("\n")
    }
}

internal data class StoredProfile(val name: String, val modified: Long, val json: String)

internal class ProfileStore(private val dir: File) {
    init {
        dir.mkdirs()
    }

    private val file get() = File(dir, "profiles.json")

    /** True when the stored file could not be read in full. */
    private var unreadable = false

    fun load(): List<StoredProfile> {
        if (!file.exists()) return emptyList()
        val array = try {
            JSONArray(file.readText())
        } catch (e: Exception) {
            AppStores.log("error", "profiles", "Could not read the profile file: " + e.message)
            unreadable = true
            return emptyList()
        }
        val profiles = mutableListOf<StoredProfile>()
        for (index in 0 until array.length()) {
            // One bad entry must not hide the others, and must never let the
            // next save rewrite the file without a copy of the original.
            try {
                val item = array.getJSONObject(index)
                profiles += StoredProfile(
                    item.getString("name"), item.optLong("modified"), item.getJSONObject("data").toString(),
                )
            } catch (e: Exception) {
                AppStores.log("error", "profiles", "Skipped an unreadable profile: " + e.message)
                unreadable = true
            }
        }
        return profiles.sortedByDescending { it.modified }
    }

    private fun write(profiles: List<StoredProfile>) {
        val array = JSONArray()
        profiles.forEach { profile ->
            array.put(
                JSONObject()
                    .put("name", profile.name)
                    .put("modified", profile.modified)
                    .put("data", JSONObject(profile.json)),
            )
        }
        if (unreadable && file.exists()) {
            val backup = File(dir, "profiles.unreadable.json")
            runCatching { file.copyTo(backup, overwrite = true) }
            AppStores.log("info", "profiles", "Kept a copy of the unreadable profile file as " + backup.name)
        }
        // Write to a temporary file first: a crash mid-write must not leave a
        // half-written profile library.
        val temp = File(dir, "profiles.json.tmp")
        temp.writeText(array.toString())
        if (!temp.renameTo(file)) {
            file.writeText(array.toString())
            temp.delete()
        }
        unreadable = false
    }

    fun exists(name: String): Boolean = load().any { it.name.equals(name, ignoreCase = true) }

    fun save(name: String, json: String): StoredProfile {
        val profiles = load().filterNot { it.name.equals(name, ignoreCase = true) }
        val saved = StoredProfile(name, System.currentTimeMillis(), json)
        write(listOf(saved) + profiles)
        return saved
    }

    fun delete(name: String) {
        write(load().filterNot { it.name.equals(name, ignoreCase = true) })
    }

    fun rename(oldName: String, newName: String): StoredProfile {
        val profiles = load().toMutableList()
        val index = profiles.indexOfFirst { it.name.equals(oldName, ignoreCase = true) }
        require(index >= 0) { "Profile not found" }
        require(profiles.none { it.name.equals(newName, ignoreCase = true) }) {
            "\"$newName\" already exists"
        }
        val renamed = profiles[index].copy(name = newName, modified = System.currentTimeMillis())
        profiles[index] = renamed
        write(profiles)
        return renamed
    }
}
