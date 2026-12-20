package com.bukutsu.glaciereq.dev

import android.content.Context
import androidx.test.core.app.ApplicationProvider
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
class LegacyMigrationTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val prefs get() = context.getSharedPreferences("migration-test", Context.MODE_PRIVATE)

    private fun legacyFile(name: String): File = File(context.filesDir, name).also { it.parentFile?.mkdirs() }

    @Test fun importsSettingsAndProfilesOnce() {
        legacyFile("settings.json").writeText(
            """{"theme":"nord","live_apply":false,"snap_to_iso_frequencies":false,
               "auto_pull_on_connect":false,"skip_push_verification":true}""",
        )
        val profileDir = File(context.filesDir, "profiles").also { it.mkdirs() }
        File(profileDir, "HD 600.txt").writeText("Preamp: -2 dB\nFilter 1: ON PK Fc 1000 Hz Gain -3 dB Q 1.4")
        val store = ProfileStore(File(context.filesDir, "native"))

        val summary = LegacyMigration.run(context, prefs, store, AppStores.core)

        assertNotNull(summary)
        assertEquals("nord", prefs.getString("theme", null))
        assertEquals(false, prefs.getBoolean("live_apply", true))
        assertEquals(false, prefs.getBoolean("snap_iso", true))
        assertEquals(false, prefs.getBoolean("auto_read", true))
        assertEquals(false, prefs.getBoolean("verify_writes", true))
        val imported = store.load()
        assertEquals(listOf("HD 600"), imported.map { it.name })
        assertTrue(imported.single().json.contains("filters"))

        // The originals are untouched and the import does not run twice.
        assertTrue(legacyFile("settings.json").exists())
        assertTrue(File(profileDir, "HD 600.txt").exists())
        assertNull(LegacyMigration.run(context, prefs, store, AppStores.core))
    }

    @Test fun doesNothingWithoutLegacyData() {
        assertNull(LegacyMigration.run(context, prefs, ProfileStore(File(context.filesDir, "none")), AppStores.core))
    }
}
