package com.bukutsu.glaciereq.dev

import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.nio.file.Files

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ProfileStoreTest {
    @Test fun saveLoadRenameDelete() {
        val dir = Files.createTempDirectory("glacier-profiles").toFile()
        val store = ProfileStore(dir)
        assertTrue(store.load().isEmpty())
        val json = bandsToJson(listOf(Band(100, 15, 120), Band(1000, -20, 90)), -30).toString()
        store.save("Vocal", json)
        store.save("Bass", json)
        assertEquals(listOf("Bass", "Vocal"), store.load().map { it.name })
        store.save("Vocal", bandsToJson(listOf(Band(60, 0, 100)), 0).toString())
        assertEquals(2, store.load().size)
        val (bands, preamp) = bandsFromJson(org.json.JSONObject(store.load().first { it.name == "Vocal" }.json))
        assertEquals(listOf(Band(60, 0, 100)), bands)
        assertEquals(0, preamp)
        store.rename("Bass", "Sub")
        assertEquals(setOf("Vocal", "Sub"), store.load().map { it.name }.toSet())
        store.delete("Vocal")
        assertEquals(listOf("Sub"), store.load().map { it.name })
    }
}
