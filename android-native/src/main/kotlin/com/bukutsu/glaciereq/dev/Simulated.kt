package com.bukutsu.glaciereq.dev

/**
 * In-memory Walkplay (Black Pearl family) device used by the simulated DAC.
 * Stores the filter packets the session writes so reads, commits and
 * readback behave like hardware, without any USB traffic.
 */
internal class SimulatedWalkplayIo : ReportIo {
    private val frequencies = listOf(31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000)
    private val filters = Array(frequencies.size) { index ->
        ByteArray(36).apply {
            this[27] = (frequencies[index] and 0xFF).toByte()
            this[28] = (frequencies[index] shr 8).toByte()
            this[30] = 1 // Q 1.00
            this[33] = 2 // Peak
        }
    }
    private var globalGain: Byte = 0
    private var reply = byteArrayOf()
    var commits = 0
        private set

    override fun read(timeout: Int): ByteArray = reply.also { reply = byteArrayOf() }

    override fun write(reportId: Int, payload: ByteArray) {
        check(reportId == 0x4B) { "Simulated DAC expects report 0x4B" }
        if (payload.isEmpty()) return
        if (payload[0] == 1.toByte()) {
            when (payload.getOrElse(1) { 0 }.toInt()) {
                9 -> filters[payload[4].toInt()] = payload.copyOf(36)
                3 -> globalGain = payload[4]
                1 -> commits++
                10 -> Unit
            }
        } else {
            val response = when (payload.getOrElse(1) { 0 }.toInt()) {
                9 -> filters[payload[4].toInt()].copyOf().also { payload.copyInto(it, endIndex = 5) }
                3 -> payload.copyOf(6).also { if (it.size > 4) it[4] = globalGain }
                else -> return
            }
            reply = byteArrayOf(0x4B) + response
        }
    }
}
