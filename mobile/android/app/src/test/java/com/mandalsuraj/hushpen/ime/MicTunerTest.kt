package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.sin

class MicTunerTest {
    private fun clip(noise: Int, speech: Int): ShortArray = ShortArray(Microphone.SAMPLE_RATE * 2) { index ->
        val level = if (index > Microphone.SAMPLE_RATE / 2) speech else noise
        (level * sin(2 * PI * 440 * index / Microphone.SAMPLE_RATE)).toInt().toShort()
    }

    private fun pcm(vararg samples: Short): ByteArray = ByteBuffer.allocate(samples.size * 2).order(ByteOrder.LITTLE_ENDIAN)
        .apply { samples.forEach(::putShort) }.array()

    @Test fun levelsSeparateSpeechFromTheNoiseFloor() {
        val levels = MicTuner.analyze(clip(noise = 100, speech = 6000))
        assertTrue(levels.noise < 0.01)
        assertTrue(levels.speech > 0.1)
        assertEquals(0.0, levels.clipped, 0.0)
        assertTrue(levels.signalToNoise > 30)
        assertEquals(MicLevels(0.0, 0.0, 0.0), MicTuner.analyze(ShortArray(10)))
    }

    @Test fun theCleanestTrialWinsAndSetsTheGain() {
        val noisy = MicTrial(MicSettings(), MicTuner.analyze(clip(noise = 1500, speech = 6000)))
        val clean = MicTrial(MicSettings(noiseSuppressor = true), MicTuner.analyze(clip(noise = 60, speech = 1500)))
        val best = MicTuner.best(listOf(noisy, clean))!!
        assertTrue(best.noiseSuppressor)
        assertFalse(best.autoGain)
        assertEquals(300, best.gain)
        assertTrue(MicTuner.heard(listOf(noisy, clean)))
        assertNull(MicTuner.best(emptyList()))
    }

    @Test fun silenceAndClippingNeverRaiseTheGain() {
        val silent = MicTuner.analyze(ShortArray(Microphone.SAMPLE_RATE))
        assertEquals(100, MicTuner.gain(silent))
        assertFalse(MicTuner.heard(listOf(MicTrial(MicSettings(), silent))))
        val clipped = MicTuner.analyze(clip(noise = 100, speech = 32767))
        assertTrue(clipped.clipped > 0)
        assertTrue(MicTuner.gain(clipped) <= 100)
        assertTrue(MicTuner.score(clipped) < MicTuner.score(MicTuner.analyze(clip(noise = 100, speech = 8000))))
    }

    @Test fun gainScalesSamplesAndClampsAtFullScale() {
        val buffer = pcm(1000, -1000, 30000, -30000, 7)
        Microphone.amplify(buffer, buffer.size, 200)
        assertArrayEquals(pcm(2000, -2000, 32767, -32768, 14), buffer)
        val half = pcm(1000, -1000)
        Microphone.amplify(half, 2, 50)
        assertArrayEquals(pcm(500, -1000), half)
    }

    @Test fun settingsFollowThePrefs() {
        val prefs = KeyboardPrefs(noiseSuppressor = true, echoCanceler = true, inputGain = 150)
        assertEquals(MicSettings(noiseSuppressor = true, autoGain = false, echoCanceler = true, gain = 150), MicSettings.of(prefs))
    }
}
