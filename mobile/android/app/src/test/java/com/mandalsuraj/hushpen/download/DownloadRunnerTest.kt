package com.mandalsuraj.hushpen.download

import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.SPEAKER_LABELS
import com.mandalsuraj.hushpen.notes.RecordingService
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DownloadRunnerTest {
    @Test fun aNetworkDropRetriesWithBackoffAndWaitsForTheNetwork() = runTest {
        val status = MutableStateFlow(DownloadStatus())
        val sleeps = mutableListOf<Long>()
        var tries = 0
        var onlineChecks = 0
        val runner = DownloadRunner(
            status,
            fetch = { if (++tries < 3) throw IllegalStateException("DOWNLOAD_FAILED: connection reset") },
            online = { ++onlineChecks > 2 },
            sleep = { sleeps += it },
        )
        runner.enqueue("base-q5_1")
        runner.drain()
        assertEquals(3, tries)
        assertEquals(listOf(2_000L, 2_000L, 4_000L), sleeps)
        assertEquals(DownloadStatus(), status.value)
    }

    @Test fun aHashMismatchFailsAtOnceAndTheNextQueuedModelStillRuns() = runTest {
        val status = MutableStateFlow(DownloadStatus())
        val fetched = mutableListOf<String>()
        val runner = DownloadRunner(
            status,
            fetch = { id ->
                fetched += id
                if (id == "bad") throw IllegalStateException("MODEL_HASH_MISMATCH: file changed")
            },
            online = { true },
            sleep = { },
        )
        assertTrue(runner.enqueue("bad"))
        assertTrue(runner.enqueue("good"))
        assertFalse(runner.enqueue("good"))
        runner.drain()
        assertEquals(listOf("bad", "good"), fetched)
        assertEquals(DownloadFailure("bad", "MODEL_HASH_MISMATCH: file changed"), status.value.failure)
        assertEquals(null, status.value.modelId)
    }

    @Test fun aRefusedTokenIsNotTriedAgain() = runTest {
        val status = MutableStateFlow(DownloadStatus())
        var tries = 0
        val runner = DownloadRunner(status, fetch = { tries++; error("detail=MODEL_ACCESS_NEEDED: Hugging Face did not accept the token.") }, online = { true }, sleep = { })
        runner.enqueue("neutts-mini-1-q8_0")
        runner.drain()
        assertEquals(1, tries)
        assertEquals(true, status.value.failure?.needsAccess)
        assertFalse(DownloadFailure("base", "DOWNLOAD_FAILED: timeout").needsAccess)
    }

    @Test fun startingTheSameModelAgainClearsItsOldFailure() = runTest {
        val status = MutableStateFlow(DownloadStatus(failure = DownloadFailure("base", "DOWNLOAD_FAILED: offline")))
        val runner = DownloadRunner(status, fetch = { }, online = { true }, sleep = { })
        runner.enqueue("base")
        runner.drain()
        assertEquals(null, status.value.failure)
    }

    @Test fun retriesStopAfterTheLastAttempt() = runTest {
        val status = MutableStateFlow(DownloadStatus())
        var tries = 0
        val runner = DownloadRunner(status, fetch = { tries++; error("DOWNLOAD_FAILED: timeout") }, online = { true }, sleep = { })
        runner.enqueue("base")
        runner.drain()
        assertEquals(DownloadRetry.ATTEMPTS, tries)
        assertEquals("base", status.value.failure?.modelId)
        assertEquals(60_000L, DownloadRetry.delayMs(20))
    }

    @Test fun downloadNotificationsOpenThePageThatShowsEachModel() {
        assertEquals(RecordingService.OPEN_NOTES, DownloadService.pageActionFor(SPEAKER_LABELS, voice = false))
        assertEquals(MainActivity.OPEN_READ_ALOUD, DownloadService.pageActionFor("kokoro", voice = true))
        assertEquals(DownloadService.OPEN_MODELS, DownloadService.pageActionFor("base-q5_1", voice = false))
        assertEquals(DownloadService.OPEN_MODELS, DownloadService.pageActionFor(null, voice = false))
    }
}
