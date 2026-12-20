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
    private val liveApplyState = mutableStateOf(prefs.getBoolean("live_apply", false))
    private val snapIsoState = mutableStateOf(prefs.getBoolean("snap_iso", true))
    private val showGraphState = mutableStateOf(prefs.getBoolean("show_graph", true))
    private val themeState = mutableStateOf(prefs.getString("theme", "tokyo-night") ?: "tokyo-night")
    private val graphModeState = mutableStateOf(prefs.getString("graph_mode", "shape") ?: "shape")
    private val openOnAttachState = mutableStateOf(prefs.getBoolean("open_on_attach", false))
    private val languageState = mutableStateOf(prefs.getString("language", "system") ?: "system")
    private val autoPreampState = mutableStateOf(prefs.getBoolean("auto_preamp", true))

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
}

internal data class LogEntry(val time: Long, val level: String, val source: String, val message: String)

internal class LogStore {
    val entries = mutableStateListOf<LogEntry>()

    fun add(level: String, source: String, message: String) {
        entries.add(LogEntry(System.currentTimeMillis(), level, source, message))
        while (entries.size > 500) entries.removeAt(0)
    }

    fun clear() = entries.clear()

    fun report(device: String?): String {
        val time = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US)
        val lines = mutableListOf(
            "Glacier EQ Dev diagnostic report",
            "Generated: ${time.format(Date())}",
            "App: 0.1-dev (Android ${Build.VERSION.RELEASE}, API ${Build.VERSION.SDK_INT})",
            "Device: ${device ?: "none"}",
            "",
        )
        entries.forEach { lines.add("${time.format(Date(it.time))} ${it.level} ${it.source}: ${it.message}") }
        return lines.joinToString("\n")
    }
}

internal data class StoredProfile(val name: String, val modified: Long, val json: String)

internal class ProfileStore(private val dir: File) {
    private val file get() = File(dir, "profiles.json")

    fun load(): List<StoredProfile> {
        if (!file.exists()) return emptyList()
        return try {
            val array = JSONArray(file.readText())
            List(array.length()) { index ->
                val item = array.getJSONObject(index)
                StoredProfile(item.getString("name"), item.optLong("modified"), item.getJSONObject("data").toString())
            }.sortedByDescending { it.modified }
        } catch (e: Exception) {
            AppStores.log("error", "profiles", "Could not load profiles: ${e.message}")
            emptyList()
        }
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
        file.writeText(array.toString())
    }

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
        val renamed = profiles[index].copy(name = newName, modified = System.currentTimeMillis())
        profiles[index] = renamed
        write(profiles)
        return renamed
    }
}
