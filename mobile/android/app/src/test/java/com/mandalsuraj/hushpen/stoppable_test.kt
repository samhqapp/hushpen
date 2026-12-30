package com.mandalsuraj.hushpen

import com.mandalsuraj.hushpen.core.CleanupResult
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.cancel
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicInteger

class RewriteTest {
    @Test fun aDesktopErrorSurvivesWithoutOnlineFallback() = runBlocking {
        val local = CleanupResult("hello", "unavailable")
        val failure = runCatching { finishRewrite(local, { error("Desktop disconnected") }, null) }
        assertEquals("Desktop disconnected", failure.exceptionOrNull()?.message)
    }

    @Test fun cancellationDuringDesktopRewriteSkipsOnline() = runBlocking {
        var sent = false
        val local = CleanupResult("hello", "unavailable")
        launch {
            finishRewrite(local, { cancel(); local }, { sent = true; local })
        }.join()
        assertTrue(!sent)
    }
}

class StoppableTest {
    private val stops = AtomicInteger()

    @Test fun theLastStopCannotReachTheNextCleanup() = runBlocking {
        val turns = Mutex()
        val entered = CompletableDeferred<Unit>()
        val old = launch(Dispatchers.IO) {
            turns.runCleanup({ stops.incrementAndGet() }) {
                entered.complete(Unit)
                Thread.sleep(300)
            }
        }
        entered.await()
        old.cancel()
        turns.runCleanup({ stops.incrementAndGet() }) {
            assertTrue(stops.get() > 0)
            val before = stops.get()
            delay(150)
            assertEquals(before, stops.get())
        }
    }

    @Test fun workThatStartsToListenLateStillSeesTheStop() = runBlocking {
        var seen = false
        val job = launch(Dispatchers.IO) {
            stoppable({ stops.incrementAndGet() }) {
                Thread.sleep(300)
                val before = stops.get()
                val until = System.nanoTime() + 5_000_000_000
                while (stops.get() == before && System.nanoTime() < until) Thread.sleep(5)
                seen = stops.get() > before
            }
        }
        delay(100)
        job.cancel()
        job.join()
        assertTrue(seen)
        val last = stops.get()
        delay(200)
        assertEquals("Nothing is stopped after the end.", last, stops.get())
    }

    @Test fun finishedWorkIsNotStopped() = runBlocking {
        assertEquals("words", stoppable({ stops.incrementAndGet() }) { "words" })
        delay(100)
        assertEquals(0, stops.get())
    }
}
