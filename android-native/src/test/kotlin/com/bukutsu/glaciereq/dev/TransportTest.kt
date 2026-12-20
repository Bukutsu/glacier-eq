package com.bukutsu.glaciereq.dev

import org.junit.Assert.*
import org.junit.Test
import com.bukutsu.glaciereq.dev.hid.outputReport

class TransportTest {
    @Test fun blackPearlPadsOnlyShortNumberedReports() {
        val bytes = byteArrayOf(1, 2)
        assertArrayEquals(bytes, outputReport(0x3302, 0x43E8, 0, bytes))
        val report = byteArrayOf(0x4B, 1, 2)
        assertArrayEquals(report, outputReport(0x3302, 0x43E6, 0x4B, bytes))
        assertArrayEquals(report.copyOf(64), outputReport(0x3302, 0x43E8, 0x4B, bytes))
        assertEquals(65, outputReport(0x3302, 0x43E8, 0x4B, ByteArray(64)).size)
    }
}
