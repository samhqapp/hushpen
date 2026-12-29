package com.mandalsuraj.hushpen

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicInteger

class StoppableTest {
    private val stops = AtomicInteger()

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
