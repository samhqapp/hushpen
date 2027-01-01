package com.mandalsuraj.hushpen.download

import com.mandalsuraj.hushpen.MainActivity
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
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
        runner.download("base-q5_1")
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
        runner.download("bad")
        runner.download("good")
        assertEquals(listOf("bad", "good"), fetched)
        assertEquals(DownloadFailure("bad", "MODEL_HASH_MISMATCH: file changed"), status.value.failure)
        assertEquals(null, status.value.modelId)
    }

    @Test fun aRefusedTokenIsNotTriedAgain() = runTest {
        val status = MutableStateFlow(DownloadStatus())
        var tries = 0
        val runner = DownloadRunner(status, fetch = { tries++; error("detail=MODEL_ACCESS_NEEDED: Hugging Face did not accept the token.") }, online = { true }, sleep = { })
        runner.download("neutts-mini-1-q8_0")
        assertEquals(1, tries)
        assertEquals(true, status.value.failure?.needsAccess)
        assertFalse(DownloadFailure("base", "DOWNLOAD_FAILED: timeout").needsAccess)
    }

    @Test fun startingTheSameModelAgainClearsItsOldFailure() = runTest {
        val status = MutableStateFlow(DownloadStatus().failed(DownloadFailure("base", "DOWNLOAD_FAILED: offline")))
        val runner = DownloadRunner(status, fetch = { }, online = { true }, sleep = { })
        runner.download("base")
        assertEquals(null, status.value.failure)
    }

    @Test fun retriesStopAfterTheLastAttempt() = runTest {
        val status = MutableStateFlow(DownloadStatus())
        var tries = 0
        val runner = DownloadRunner(status, fetch = { tries++; error("DOWNLOAD_FAILED: timeout") }, online = { true }, sleep = { })
        runner.download("base")
        assertEquals(DownloadRetry.ATTEMPTS, tries)
        assertEquals("base", status.value.failure?.modelId)
        assertEquals(60_000L, DownloadRetry.delayMs(20))
    }

    @Test fun threeAtOnceCancelOneFailOneAndFinishTheOther() = runTest {
        val status = MutableStateFlow(DownloadStatus())
        val finish = CompletableDeferred<Unit>()
        val runner = DownloadRunner(status, { id ->
            finish.await()
            if (id == "bad") error("MODEL_HASH_MISMATCH")
        }, { true })
        val jobs = listOf("cancel", "bad", "good").map { id ->
            launch(start = CoroutineStart.UNDISPATCHED) { runner.download(id) }
        }
        assertEquals(3, status.value.active.size)
        jobs.first().cancel()
        jobs.first().join()
        assertEquals(setOf("bad", "good"), status.value.active.keys)
        finish.complete(Unit)
        jobs.forEach { it.join() }
        assertFalse(status.value.busy)
        assertEquals(setOf("bad"), status.value.failures.keys)
    }

    @Test fun downloadNotificationsOpenThePageThatShowsEachModel() {
        assertEquals(MainActivity.OPEN_READ_ALOUD, DownloadService.pageActionFor(voice = true))
        assertEquals(DownloadService.OPEN_MODELS, DownloadService.pageActionFor(voice = false))
    }
}
