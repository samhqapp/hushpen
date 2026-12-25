package com.mandalsuraj.hushpen.notes

import com.mandalsuraj.hushpen.ime.Microphone
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class WavTest {
    @get:Rule val folder = TemporaryFolder()

    /** Each millisecond holds its own number, so a cut shows where it was made. */
    private fun recording(ms: Int, said: Int = 0) = folder.newFile().apply {
        val sound = ByteBuffer.allocate(ms * 32).order(ByteOrder.LITTLE_ENDIAN)
        repeat(ms) { at -> repeat(16) { sound.putShort(at.toShort()) } }
        writeBytes(Microphone.wavHeader(said) + sound.array())
    }

    private fun length(bytes: ByteArray) = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).getInt(40)

    @Test fun aRecordingThatEndedWithTheAppGetsItsLengthBack() {
        val wav = recording(1_500)
        wav.appendBytes(byteArrayOf(1))
        Wav.repair(wav)
        assertEquals(48_000, length(wav.readBytes()))
        assertEquals(1_500, Wav.durationMs(wav))
        assertEquals(44L + 48_000, wav.length())
    }

    @Test fun aCutHoldsExactlyItsStretch() {
        val target = folder.newFile()
        Wav.cut(recording(1_000), 250, 400, target)
        val bytes = target.readBytes()
        assertEquals(150 * 32, length(bytes))
        assertEquals(44 + 150 * 32, bytes.size)
        assertArrayEquals(shortArrayOf(250, 399), ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).let { shortArrayOf(it.getShort(44), it.getShort(bytes.size - 2)) })
    }

    @Test fun aPauseIsTheQuietestMoment() {
        val sound = ByteBuffer.allocate(3_000 * 32).order(ByteOrder.LITTLE_ENDIAN)
        repeat(3_000 * 16) { at -> sound.putShort(if (at / 16 in 1_700..1_999) 10 else if (at % 2 == 0) 9_000 else -9_000) }
        val wav = folder.newFile().apply { writeBytes(Microphone.wavHeader(0) + sound.array()) }
        assertEquals(1_800L, Wav.pause(wav, 1_000, 3_000))
    }

    @Test fun aCutPastTheEndStopsAtTheEnd() {
        val target = folder.newFile()
        Wav.cut(recording(100), 50, 900, target)
        assertEquals(50, Wav.durationMs(target))
        Wav.cut(recording(100), 500, 900, target)
        assertEquals(0, Wav.durationMs(target))
    }
}
