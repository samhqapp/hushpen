package com.mandalsuraj.hushpen

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CleanupCancelTest {
    @Test fun cancellingBeforeDispatchSkipsTheModel() = runBlocking {
        var entered = false
        val job = launch(start = CoroutineStart.LAZY) { nativeCleanup({}) { entered = true } }
        job.cancelAndJoin()
        assertEquals(false, entered)
    }

    @Test fun aStopBeforeTheNativeSnapshotIsRepeatedUntilTheCallEnds() = runBlocking {
        val entered = CountDownLatch(1)
        val released = CountDownLatch(1)
        val signals = AtomicInteger()
        val job = launch(Dispatchers.Default) {
            nativeCleanup({
                if (signals.incrementAndGet() == 2) released.countDown()
            }) {
                entered.countDown()
                released.await(5, TimeUnit.SECONDS)
            }
        }
        assertTrue(entered.await(2, TimeUnit.SECONDS))
        withTimeout(2_000) { job.cancelAndJoin() }
        assertEquals(0L, released.count)
        assertEquals("next", nativeCleanup({}) { "next" })
    }
}
