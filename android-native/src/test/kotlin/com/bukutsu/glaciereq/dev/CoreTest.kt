package com.bukutsu.glaciereq.dev

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], shadows = [PermissionUsbManager::class])
class CoreTest {
    // Loop back written Walkplay payloads with the request nonce and interrupt-IN report ID.
    private class Fixture : ReportIo {
        val filters = Array(10) {
            ByteArray(36).apply {
                this[27] = 100 // 100 Hz, Q 1, gain +1, peak
                this[30] = 1
                this[32] = 1
                this[33] = 2
            }
        }
        var reply = byteArrayOf()
        var commits = 0
        var unplugged = false
        var ignoreWrites = false

        override fun read(timeout: Int) = reply.also { reply = byteArrayOf() }

        override fun write(reportId: Int, payload: ByteArray) {
            check(!unplugged) { "Fixture unplugged" }
            check(reportId == 0x4B)
            if (payload[0] == 1.toByte()) {
                when (payload[1].toInt()) {
                    9 -> if (!ignoreWrites) filters[payload[4].toInt()] = payload
                    1 -> commits++
                }
            } else {
                val response = when (payload[1].toInt()) {
                    9 -> filters[payload[4].toInt()].copyOf().also { payload.copyInto(it, endIndex = 5) }
                    3 -> payload.copyOf(6)
                    else -> return
                }
                reply = byteArrayOf(0x4B) + response
            }
        }
    }

    @Test fun readEditCommitVerifyAndRejectLostWrite() {
        val core = Core()
        val io = Fixture()
        fun exchange(draft: String?) = Reading(JSONObject(core.exchange(0x3302, 0x43E8, "", io, draft, -1, false)!!))
        assertEquals("", core.exchange(0, 0, "", null, null, -1, false))
        val profile = JSONObject(core.exchange(0x3302, 0x43E8, "", null, null, -1, false)!!)
        assertEquals("TRN Black Pearl", profile.getJSONObject("device").getString("name"))
        val first = exchange(null)
        assertEquals(10, first.bands.size)
        val nonce = core.nonce
        val edited = first.bands.toMutableList()
        edited[2] = edited[2].copy(tenthsDb = -25)
        val verified = exchange(first.encode(edited))
        assertEquals(edited, verified.bands)
        assertNotEquals(nonce, core.nonce)
        assertEquals(1, io.commits)
        io.ignoreWrites = true
        val mismatch = assertThrows(IllegalStateException::class.java) {
            exchange(verified.encode(first.bands))
        }
        assertTrue(mismatch.message, mismatch.message!!.contains("verification", ignoreCase = true))
        io.unplugged = true
        val error = assertThrows(IllegalStateException::class.java) { exchange(null) }
        assertTrue(error.message, error.message!!.contains("Fixture unplugged"))
    }

    @Test fun autoEqAndTextParsing() {
        val core = Core()
        val measurement = core.parseCurvePoints("20,0\n100,3\n1000,0\n20000,0")
        val target = core.parseCurvePoints("20,0\n1000,0\n20000,0")
        assertEquals(4, measurement.size)
        val generated = core.autoEq(null, measurement, target, 3, 500, "None", 48000.0)
        assertEquals(3, generated.bands.size)
        assertTrue(generated.bands.all { it.hz in 20..20000 })
        val (parsed, name, warnings) = core.parseAutoEqText(
            "Preamp: -2 dB\nFilter 1: ON PK Fc 1000 Hz Gain -3 dB Q 1.4",
        )
        assertEquals(-20, parsed.preampTenths)
        assertEquals(1, parsed.bands.size)
        assertEquals(-30, parsed.bands[0].tenthsDb)
        assertTrue(warnings.isEmpty())
        assertNull(name)
    }
    @Test fun autoEqTextExportRoundTrips() {
        val core = Core()
        val text = core.autoEqText(demoBands, -25)
        assertTrue(text.contains("Preamp:"))
        assertTrue(text.contains("Filter 1:"))
        val (reading, _, _) = core.parseAutoEqText(text)
        assertEquals(demoBands.size, reading.bands.size)
        assertEquals(-25, reading.preampTenths)
        demoBands.zip(reading.bands).forEach { (expected, actual) ->
            assertEquals(expected.hz, actual.hz)
            assertEquals(expected.tenthsDb, actual.tenthsDb)
        }
    }

}
