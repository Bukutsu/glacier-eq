package com.bukutsu.glaciereq.dev

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LegacyWebviewMigrationTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val prefs get() = context.getSharedPreferences("migration-webview-test", Context.MODE_PRIVATE)

    private fun point(freq: Int, db: Int) = JSONObject().put("freq", freq).put("db", db)

    private fun writeHandoff() {
        val draft = JSONObject()
            .put("version", 1)
            .put("name", "Work in progress")
            .put(
                "peq",
                JSONObject()
                    .put("global_gain", -2.5)
                    .put(
                        "filters",
                        JSONArray().put(
                            JSONObject()
                                .put("index", 0)
                                .put("enabled", true)
                                .put("filter_type", "HighShelf")
                                .put("freq", 1000)
                                .put("gain", -3)
                                .put("q", 1.4),
                        ),
                    ),
            )
        val measurement = JSONObject()
            .put("id", "m1")
            .put("name", "HD 600 (mine)")
            .put("color", "var(--sea)")
            .put("visible", false)
            .put("points", JSONArray().put(point(1000, 0)).put(point(20, 3)).put(point(1000, 9)))
        val target = JSONObject()
            .put("id", "t1")
            .put("name", "My target")
            .put("color", "var(--orange)")
            .put("builtIn", false)
            .put("points", JSONArray().put(point(20, 1)).put(point(1000, 0)))
        val keys = JSONObject()
            .put("glacier-editor-draft", draft.toString())
            .put("glacier-measurements", JSONArray().put(measurement).toString())
            .put("glacier-user-targets", JSONArray().put(target).toString())
            .put("glacier-active-targets", JSONArray(listOf("t1", "builtin-target:diffuse-field")).toString())
            .put("glacier.language", "de")
            .put("glacier-graph-view-mode", "level")
            .put("glacier-boot-theme", "nord")
        File(context.filesDir, "legacy-webview.json")
            .writeText(JSONObject().put("version", 1).put("keys", keys).toString())
    }

    @Test fun importsDraftTracesAndTargetsAfterSettings() {
        File(context.filesDir, "settings.json")
            .writeText("""{"theme":"dracula"}""")
        val store = ProfileStore(File(context.filesDir, "native-webview"))

        val first = LegacyMigration.run(context, prefs, store, AppStores.core)
        assertNotNull(first)
        assertEquals("dracula", prefs.getString("theme", null))

        // The transitional legacy export lands after the native app already ran.
        writeHandoff()
        val second = LegacyMigration.run(context, prefs, store, AppStores.core)

        assertNotNull(second)
        assertTrue(second!!.contains("draft"))
        assertTrue(second.contains("measurement"))
        assertEquals("de", prefs.getString("language", null))
        assertEquals("level", prefs.getString("graph_mode", null))
        assertEquals("dracula", prefs.getString("theme", null))

        val draftJson = JSONObject(prefs.getString("draft_json", null)!!)
        assertEquals("HSQ", draftJson.getJSONArray("filters").getJSONObject(0).getString("type"))
        assertEquals(-2.5, draftJson.getDouble("globalGain"), 0.001)
        assertEquals("Work in progress", prefs.getString("draft_name", null))

        val curves = JSONArray(prefs.getString("curves_json", "[]"))
        assertEquals(2, curves.length())
        val measurement = curves.getJSONObject(0)
        assertEquals("HD 600 (mine)", measurement.getString("name"))
        assertEquals("MEASUREMENT", measurement.getString("kind"))
        assertEquals(false, measurement.getBoolean("visible"))
        assertEquals(2, measurement.getJSONArray("points").length())
        assertEquals(20.0, measurement.getJSONArray("points").getJSONArray(0).getDouble(0), 0.001)
        val target = curves.getJSONObject(1)
        assertEquals("TARGET", target.getString("kind"))
        assertEquals(true, target.getBoolean("visible"))

        val activeBuiltins = JSONArray(prefs.getString("legacy_active_target_names", "[]"))
        assertEquals("Diffuse Field", activeBuiltins.getString(0))

        assertNull(LegacyMigration.run(context, prefs, store, AppStores.core))
    }

    @Test fun malformedHandoffIsMarkedOnceAndKeepsGoing() {
        File(context.filesDir, "legacy-webview.json").writeText("""{"version":99,"keys":{}}""")
        val store = ProfileStore(File(context.filesDir, "native-bad"))
        val summary = LegacyMigration.run(context, prefs, store, AppStores.core)
        assertEquals(null, summary)
        assertEquals(true, prefs.getBoolean("legacy_webview_migrated", false))
        assertNull(LegacyMigration.run(context, prefs, store, AppStores.core))
    }
}
