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
        // Auto preamp (on by default): peak demo gain is +4.5 dB, so undo
        // restores the auto-computed -4.5 dB preamp, not the manual -4.0 dB.
        assertEquals(-45, editor.preampTenths)
        editor.undo()
        assertEquals(0, editor.bands[added].tenthsDb)
        editor.undo()
        assertEquals(5, editor.bands.size)
        assertTrue(editor.canRedo)
        editor.redo()
        assertEquals(6, editor.bands.size)
        editor.disableBand(added)
        assertFalse(editor.canRedo)
    }

    @Test fun removedBandsKeepTheirPlaceAndComeBackFirst() {
        val editor = model()
        editor.select(1)
        val band = editor.bands[1]
        editor.disableBand(1)
        assertEquals(5, editor.bands.size)
        assertFalse(editor.bands[1].enabled)
        assertEquals(0, editor.selected)
        editor.addNextBand(10, null)
        assertEquals(band, editor.bands[1])
        assertEquals(1, editor.selected)
        editor.addNextBand(10, null)
        assertEquals(6, editor.bands.size)
        editor.addNextBand(6, null)
        assertEquals(6, editor.bands.size)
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
    @Test fun autoPreampFollowsPeakGain() {
        val editor = model()
        // Demo bands peak at +4.5 dB; a stronger edit pulls the preamp down.
        editor.editBand(0, Band(60, 80, 70))
        assertEquals(-80, editor.preampTenths)
        // Disabling auto keeps the manual value stable across edits.
        AppStores.settingsOrNull()?.updateAutoPreamp(false)
        editor.editBand(0, Band(60, 100, 70))
        assertEquals(-80, editor.preampTenths)
        // Re-enabling snaps the preamp back to minus the new peak.
        AppStores.settingsOrNull()?.updateAutoPreamp(true)
        editor.applyAutoPreamp()
        assertEquals(-100, editor.preampTenths)
    }

    @Test fun userCurvesPersistAcrossModelInstances() {
        val editor = model()
        editor.addCurve(
            Curve("My Measurement", CurveKind.MEASUREMENT, listOf(20.0 to 1.0, 1000.0 to 2.0, 20000.0 to 0.0)),
        )
        // A fresh model over the same prefs restores the user curve (and only it).
        val app = RuntimeEnvironment.getApplication()
        val factory = viewModelFactory { initializer { EditorModel(app) } }
        val restored = ViewModelProvider.create(ViewModelStore(), factory)[EditorModel::class]
        val mine = restored.curves.filter { it.kind == CurveKind.MEASUREMENT }
        assertEquals(1, mine.size)
        assertEquals("My Measurement", mine[0].name)
        assertEquals(3, mine[0].points.size)
        restored.removeCurve(restored.curves.indexOfFirst { it.name == "My Measurement" })
        val again = ViewModelProvider.create(ViewModelStore(), factory)[EditorModel::class]
        assertTrue(again.curves.none { it.name == "My Measurement" })
    }

}
