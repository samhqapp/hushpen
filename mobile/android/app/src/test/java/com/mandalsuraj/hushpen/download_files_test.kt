package com.mandalsuraj.hushpen

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DownloadFilesTest {
    @Test fun cleanupCannotDeleteActiveFilesEvenDuringVerification() = runTest {
        val files = DownloadFiles()
        files.begin("base")
        files.report("base", DownloadState("base", verifying = true))
        files.begin("second")
        files.finish("second")
        for (id in listOf("cache:downloads", "model:base", "voice:base")) {
            val failure = runCatching { files.delete(listOf("cache:logs", id)) { throw AssertionError("Deleted $id") } }
            assertTrue(failure.exceptionOrNull() is IllegalStateException)
        }
        val removed = mutableListOf<String>()
        files.delete(listOf("model:other")) { removed += "other" }
        files.finish("base")
        files.delete(listOf("cache:downloads")) { removed += "cache" }
        assertEquals(listOf("other", "cache"), removed)
    }

    @Test fun aDownloadWaitsForCleanupAlreadyInProgress() = runTest {
        val files = DownloadFiles()
        val finish = CompletableDeferred<Unit>()
        launch(start = CoroutineStart.UNDISPATCHED) {
            files.delete(listOf("cache:downloads")) { finish.await() }
        }
        val start = launch(start = CoroutineStart.UNDISPATCHED) { files.begin("base") }
        assertFalse(start.isCompleted)
        finish.complete(Unit)
        start.join()
        assertEquals("base", files.progress.value["base"]?.modelId)
    }
}
