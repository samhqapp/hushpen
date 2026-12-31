package com.mandalsuraj.hushpen.data

import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class AudioSessionTest {
    @Test fun aSecondRequestCannotReplaceTheFirstStopAction() {
        val session = PlaybackSession()
        val started = CountDownLatch(1)
        val stopped = CountDownLatch(1)
        val first = FutureTask {
            session.play(stop = { stopped.countDown() }) {
                started.countDown()
                assertTrue(stopped.await(5, TimeUnit.SECONDS))
            }
        }
        Thread(first).start()
        try {
            assertTrue(started.await(5, TimeUnit.SECONDS))
            assertThrows(IllegalStateException::class.java) { session.play(stop = {}) {} }
            assertTrue(session.busy)
        } finally {
            session.stop()
            first.get(5, TimeUnit.SECONDS)
        }
        assertFalse(session.busy)
    }

    @Test fun aStopWhileTheNextVoiceStillGetsReadyIsNotLost() {
        val session = PlaybackSession()
        val turn = session.stop()
        // The person taps Stop while the voices are looked up, before anything plays.
        session.stop()
        var played = false
        session.play(turn = turn, stop = {}) { played = true }
        assertFalse(played)
        assertFalse(session.busy)
        session.play(turn = session.stop(), stop = {}) { played = true }
        assertTrue(played)
    }

    @Test fun failedPlaybackReleasesItsSlotAndStopCallback() {
        val session = PlaybackSession()
        var stops = 0
        assertThrows(IllegalStateException::class.java) {
            session.play(stop = { stops++ }) { error("Audio output failed") }
        }
        session.stop()
        assertEquals(0, stops)
        session.play(stop = { stops++ }) { session.stop() }
        assertEquals(1, stops)
    }

    @Test fun invalidAudioCannotStartANonAdvancingResampler() {
        for (invalid in listOf(0, -1)) {
            assertThrows(IllegalArgumentException::class.java) { MonoResampler(invalid, 1) }
            assertThrows(IllegalArgumentException::class.java) { MonoResampler(16_000, invalid) }
        }
        val samples = mutableListOf<Short>()
        MonoResampler(16_000, 1).push(floatArrayOf(0f, 1f), 2) { samples += it }
        assertEquals(listOf<Short>(0, Short.MAX_VALUE), samples)
    }
}
