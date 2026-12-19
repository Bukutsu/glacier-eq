package com.bukutsu.glaciereq.dev

import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class EditorModelTest {
    private fun model(): EditorModel {
        val app = RuntimeEnvironment.getApplication()
        AppStores.init(app)
        app.getSharedPreferences("glacier", 0).edit().clear().commit()
        val factory = viewModelFactory { initializer { EditorModel(app) } }
        return ViewModelProvider.create(ViewModelStore(), factory)[EditorModel::class]
    }

    @Test fun undoRedoAddRemoveAndPreamp() {
        val editor = model()
        assertFalse(editor.dirty)
        val added = editor.addBand(Band(5000, 0, 100))
        assertEquals(editor.bands.lastIndex, added)
        editor.editBand(added, Band(5000, 30, 100))
        editor.setPreamp(-40)
        assertTrue(editor.dirty)
        editor.undo()
        assertEquals(0, editor.preampTenths)
        editor.undo()
        assertEquals(0, editor.bands[added].tenthsDb)
        editor.undo()
        assertEquals(5, editor.bands.size)
        assertTrue(editor.canRedo)
        editor.redo()
        assertEquals(6, editor.bands.size)
        editor.removeBand(added)
        assertEquals(5, editor.bands.size)
        assertFalse(editor.canRedo)
    }

    @Test fun loadReadingBecomesBaseline() {
        val editor = model()
        val reading = Reading(
            org.json.JSONObject(
                """{"eq":{"filters":[{"index":0,"enabled":true,"freq":100,"gain":1.0,"q":1.0,"type":"PK"}],"globalGain":-2.0},"warnings":[]}""",
            ),
        )
        editor.loadReading(reading)
        assertFalse(editor.dirty)
        editor.editBand(0, reading.bands[0].copy(tenthsDb = 20))
        assertTrue(editor.dirty)
        editor.undo()
        assertFalse(editor.dirty)
    }
}
