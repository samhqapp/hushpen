package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertEquals
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder

class MicrophoneTest {
    @Test fun wavHeaderMatchesMono16BitPcm() {
        val bytes = Microphone.wavHeader(32_000)
        assertEquals(44, bytes.size)
        val header = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        assertEquals("RIFF", String(bytes, 0, 4, Charsets.US_ASCII))
        assertEquals(32_036, header.getInt(4))
        assertEquals("WAVEfmt ", String(bytes, 8, 8, Charsets.US_ASCII))
        assertEquals(1.toShort(), header.getShort(20))
        assertEquals(1.toShort(), header.getShort(22))
        assertEquals(16_000, header.getInt(24))
        assertEquals(32_000, header.getInt(28))
        assertEquals(2.toShort(), header.getShort(32))
        assertEquals(16.toShort(), header.getShort(34))
        assertEquals(32_000, header.getInt(40))
    }

    private fun pcm(vararg samples: Int) = ByteBuffer.allocate(samples.size * 2).order(ByteOrder.LITTLE_ENDIAN)
        .apply { samples.forEach { putShort(it.toShort()) } }.array()

    @Test fun onlyALongRunOfZerosIsNoSound() {
        val piece = ByteArray(1_280)
        val silence = Silence()
        repeat(37) { assertEquals("after ${(it + 1) * 40} ms", false, silence.hears(piece, piece.size)) }
        assertEquals(true, silence.hears(piece, piece.size))
        assertEquals("a quiet room is not zero", false, silence.hears(pcm(0, 1, 0), 6))
        assertEquals(false, silence.hears(piece, piece.size))
    }

    @Test fun soundGoesToTheDiskEveryTenSeconds() {
        val unsaved = Unsaved()
        val second = Microphone.SAMPLE_RATE * 2
        val due = (1..30).filter { unsaved.due(second) }
        assertEquals(listOf(10, 20, 30), due)
    }

    @Test fun aCallFlushesEarlierAudioOnceAndRecordingContinuesAfterIt() {
        val unsaved = Unsaved()
        val second = Microphone.SAMPLE_RATE * 2
        val flushes = (1..22).filter { unsaved.due(second, silent = it in 3..5 || it in 12..14) }
        assertEquals(listOf(3, 12, 22), flushes)
    }

    @Test fun loudnessReadsSignedSamples() {
        assertEquals(0f, Microphone.loudness(pcm(0, 0, 0), 6), 0f)
        assertEquals(0f, Microphone.loudness(ByteArray(0), 0), 0f)
        assertEquals(0f, Microphone.loudness(pcm(3277), 1), 0f)
        assertEquals(.778f, Microphone.loudness(pcm(3277, -3277), 4), .001f)
        assertEquals(1f, Microphone.loudness(pcm(32767, -32767), 4), 0f)
        assertEquals(Microphone.loudness(pcm(3277), 2), Microphone.loudness(pcm(3277, 32767), 3), 0f)
        assertEquals(0f, Microphone.loudness(pcm(5, -5), 4), 0f)
    }
}
