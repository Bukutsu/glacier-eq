package com.bukutsu.glaciereq.dev

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DemoTest {
    @Test fun everyDisplayValueRoundTrips() {
        for (parameter in Parameter.entries) {
            for (tick in parameter.range) {
                assertEquals(tick, parameter.parse(parameter.format(tick)))
            }
            assertNull(parameter.parse(parameter.format(parameter.range.first - 1)))
            assertNull(parameter.parse(parameter.format(parameter.range.last + 1)))
        }
    }

    @Test fun acceptsDecimalCommaAndRejectsRoundingOrOverflow() {
        assertEquals(-23, Parameter.Gain.parse("-2,3"))
        assertEquals(75, Parameter.Quality.parse(".75"))
        assertNull(Parameter.Quality.parse("0.755"))
        assertNull(Parameter.Frequency.parse("123.5"))
        for (input in listOf("", "-", "NaN", "1e1", "4294967297", "1.0.0")) {
            assertNull(Parameter.Gain.parse(input))
        }
    }

    @Test fun defaultBandFrequenciesMatchTheOriginalApp() {
        // peq.ts: spread tables for 5 and 8 bands, the 10-band ISO defaults
        // otherwise, and 1000 Hz past the end of the table.
        assertEquals(listOf(31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000),
            (0 until 10).map { defaultBandFreq(it, 10) })
        assertEquals(listOf(63, 250, 1000, 4000, 12500), (0 until 5).map { defaultBandFreq(it, 5) })
        assertEquals(listOf(31, 80, 200, 500, 1250, 3150, 8000, 16000), (0 until 8).map { defaultBandFreq(it, 8) })
        assertEquals(1000, defaultBandFreq(12, 10))
    }
}
