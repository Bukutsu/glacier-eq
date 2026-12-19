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
}
