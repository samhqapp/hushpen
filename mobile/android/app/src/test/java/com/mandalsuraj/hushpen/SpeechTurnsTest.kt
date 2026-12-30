package com.mandalsuraj.hushpen

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SpeechTurnsTest {
    private val log = mutableListOf<String>()
    private var end = CompletableDeferred<Unit>()
    private val turns = SpeechTurns {
        log += "stop"
        end.complete(Unit)
    }

    /** Takes a second, and fails when it is stopped before, as the engine does. */
    private suspend fun recording(): String {
        log += "recording"
        end = CompletableDeferred()
        check(withTimeoutOrNull(1_000) { end.await() } == null) { "Cancelled." }
        return "words"
    }

    @Test fun aDictationGoesFirstAndTheRecordingIsReadAgainBehindIt() = runTest {
        val reading = async { turns.read(again = true) { recording() } }
        runCurrent()
        turns.use { log += "dictation" }
        assertEquals("words", reading.await())
        assertEquals(listOf("recording", "stop", "dictation", "recording"), log)
    }

    @Test fun aRecordingWhoseModelIsStillLoadingWaitsForTheDictationToo() = runTest {
        val reading = async { turns.read(again = true, prepare = { delay(500) }) { recording() } }
        runCurrent()
        turns.use { log += "dictation" }
        assertEquals("words", reading.await())
        assertEquals(listOf("stop", "dictation", "recording"), log)
    }

    @Test fun aLiveDictationHoldsARecordingBackUntilItsEnd() = runTest {
        turns.use { turns.live(true) }
        val reading = async { turns.read(again = true) { recording() } }
        advanceTimeBy(60_000)
        assertEquals(emptyList<String>(), log)
        turns.live(false)
        assertEquals("words", reading.await())
    }

    @Test fun theEndOfADictationLeavesTheRecordingAlone() = runTest {
        val reading = async { turns.read(again = true) { recording() } }
        runCurrent()
        turns.cancel()
        assertEquals("words", reading.await())
        assertEquals(listOf("recording"), log)
        turns.cancel()
        assertEquals("nothing is read, so the engine works for the dictation", listOf("recording", "stop"), log)
    }

    @Test fun aRecordingThatCannotStartAgainIsNotStopped() = runTest {
        val reading = async { turns.read(again = false) { recording() } }
        runCurrent()
        turns.use { log += "dictation" }
        assertEquals("words", reading.await())
        assertEquals(listOf("recording", "dictation"), log)
    }

    @Test fun aFailureOfItsOwnEndsTheReadingAndFreesTheEngine() = runTest {
        val problem = runCatching { turns.read<String>(again = true) { error("No speech model.") } }.exceptionOrNull()
        assertEquals("No speech model.", problem?.message)
        turns.use { log += "dictation" }
        assertEquals(listOf("dictation"), log)
    }

    @Test fun speechLoadWaitsUntilACancelledOnDeviceCleanupReleasesTheEngine() = runTest {
        val unloaded = CompletableDeferred<Unit>()
        val cleanup = launch {
            turns.first {
                turns.engine.withLock {
                    log += "cleanup-start"
                    try {
                        CompletableDeferred<Unit>().await()
                    } finally {
                        withContext(NonCancellable) { unloaded.await() }
                        log += "cleanup-unloaded"
                    }
                }
            }
        }
        runCurrent()
        cleanup.cancel()
        val warm = launch { turns.use { log += "speech-loaded" } }
        runCurrent()
        assertEquals(listOf("cleanup-start"), log)
        unloaded.complete(Unit)
        cleanup.join()
        warm.join()
        assertEquals(listOf("cleanup-start", "cleanup-unloaded", "speech-loaded"), log)
    }
}
