package com.mandalsuraj.hushpen.data

import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class PcmPlayerTest {
    /** Android starts to play only when its buffer is full. One short word does not fill it. */
    @Test fun aShortWordComesToItsEnd() {
        val heard = CountDownLatch(1)
        val ended = CountDownLatch(1)
        val player = PcmPlayer(heard::countDown) { true }
        thread {
            player.audio(24_000u, ByteArray(24_000 / 5 * 2))
            player.finish()
            ended.countDown()
        }
        try {
            assertTrue("The player did not say that it started.", heard.await(5, TimeUnit.SECONDS))
            assertTrue("A word of 0.2 s never came to its end.", ended.await(5, TimeUnit.SECONDS))
        } finally {
            player.stop()
            player.release()
        }
    }
}
