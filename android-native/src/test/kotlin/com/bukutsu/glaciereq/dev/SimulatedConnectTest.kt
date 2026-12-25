package com.bukutsu.glaciereq.dev

import android.os.Looper
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import org.junit.After
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.util.concurrent.PausedExecutorService
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class SimulatedConnectTest {
    private val store = ViewModelStore()
    private val worker = PausedExecutorService()

    @After fun cleanup() {
        store.clear()
        worker.runAll()
    }

    private fun drain() {
        do {
            shadowOf(Looper.getMainLooper()).idle()
        } while (worker.runAll() > 0)
    }

    @Test fun simulatedReadEditSaveVerifies() {
        val app = RuntimeEnvironment.getApplication()
        AppStores.init(app)
        val factory = viewModelFactory { initializer { UsbModel(app, worker) } }
        val usb = ViewModelProvider.create(store, factory)[UsbModel::class]
        AppStores.settingsOrNull()?.updateVerifyWrites(true)
        usb.connectSimulated(seedDemo = false)
        drain()
        val session = checkNotNull(usb.current) { "no session: ${usb.notice}" }
        assertTrue(session.dac.simulated)
        val reading = checkNotNull(session.reading) { "no reading: ${session.status}" }
        assertEquals(10, reading.bands.size)
        val edited = reading.bands.toMutableList()
        edited[1] = edited[1].copy(tenthsDb = -35)
        usb.save(session, reading, edited, reading.preampTenths - 10, -1)
        drain()
        assertEquals(edited, session.reading!!.bands)
        assertEquals(reading.preampTenths - 10, session.reading!!.preampTenths)
        assertTrue(session.status, session.status.contains("verified", ignoreCase = true))
        assertEquals(1, session.simIo!!.commits)
    }

    @Test fun readbackKeepsRemovedBandsAndLaterEdits() {
        val app = RuntimeEnvironment.getApplication()
        AppStores.init(app)
        val usb = ViewModelProvider.create(store, viewModelFactory { initializer { UsbModel(app, worker) } })[UsbModel::class]
        usb.connectSimulated()
        drain()
        val session = checkNotNull(usb.current)
        val editor = EditorModel(app)
        editor.preampLimits = session.dac.preamp
        editor.integerPreamp = session.dac.integerPreamp
        editor.loadReading(session.reading!!)

        // This DAC has no per-band enable, so it reports a removed band as 0 dB.
        editor.disableBand(1)
        val written = EditorSnapshot(editor.bands, editor.preampTenths)
        fun write(whileWriting: () -> Unit) {
            usb.save(session, session.reading!!, written.bands, written.preampTenths, -1) {
                editor.markWritten(session.dac, written, it)
            }
            whileWriting()
            drain()
        }
        write {}
        assertFalse(editor.bands[1].enabled)
        assertFalse(editor.dirty)
        assertTrue(session.dac.holds(session.reading!!, editor.bands, editor.preampTenths))

        write { editor.disableBand(2) }
        assertFalse(editor.bands[2].enabled)
        assertTrue(editor.dirty)
        assertFalse(session.dac.holds(session.reading!!, editor.bands, editor.preampTenths))
    }
}
