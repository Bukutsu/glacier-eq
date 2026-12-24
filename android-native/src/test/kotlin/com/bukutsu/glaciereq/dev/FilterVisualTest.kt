package com.bukutsu.glaciereq.dev

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class FilterVisualTest {
    @Test fun minimumPhaseHasNoPreRinging() {
        val curve = filterTimeCurve("FAST-LL")
        assertEquals(181, curve.size)
        // Everything before -0.015 ms is exactly zero (peak normalized to 1 at t=0).
        for (i in 0..80) assertEquals(0f, curve[i], 0f)
        assertEquals(1f, curve[90], 0.001f)
    }

    @Test fun linearPhaseRingsBeforeTheImpulse() {
        val curve = filterTimeCurve("FAST-PC")
        assertTrue(curve.take(85).any { it != 0f })
        assertEquals(1f, curve[90], 0.001f)
    }

    @Test fun frequencyCurvesMatchModeCharacter() {
        val fast = filterFreqCurve("FAST-LL")
        assertEquals(0f, fast[0], 0f)
        assertEquals(-60f, fast[180], 0f)
        val nos = filterFreqCurve("NON-OS")
        assertTrue(nos[180] > -10f)
        val slow = filterFreqCurve("Slow-PC")
        assertEquals(0f, slow[64], 0f)
        assertTrue(slow[180] < -10f)
    }

    @Test fun lerpHitsMidpoint() {
        val mid = lerpCurve(floatArrayOf(0f, 2f), floatArrayOf(2f, 4f), 0.5f)
        assertEquals(1f, mid[0], 0.001f)
        assertEquals(3f, mid[1], 0.001f)
    }

    @Test fun unknownModeFallsBackToDefaultMeta() {
        assertEquals("Standard interpolation", filterModeMeta("???").name)
        assertEquals("Minimum phase", filterModeMeta("FAST-LL").sound)
    }
}
