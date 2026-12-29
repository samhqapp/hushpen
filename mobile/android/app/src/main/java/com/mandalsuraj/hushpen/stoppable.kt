package com.mandalsuraj.hushpen

import com.mandalsuraj.hushpen.core.CleanupResult
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicBoolean

/** Release the shared cancellation counters only after the last retry has finished. */
internal suspend fun <T> Mutex.runCleanup(stop: () -> Unit, work: suspend () -> T): T =
    withLock { stoppable(stop, work) }

/** A stop during one attempt must not start another request. */
internal suspend fun finishRewrite(
    local: CleanupResult,
    desktop: (() -> CleanupResult)?,
    online: (() -> CleanupResult)?,
): CleanupResult {
    if (local.outcome == "used") return local
    var result = local
    if (desktop != null) {
        currentCoroutineContext().ensureActive()
        try {
            result = desktop()
        } catch (problem: Exception) {
            currentCoroutineContext().ensureActive()
            if (online == null) throw problem
        }
    }
    if (result.outcome == "used" || online == null) return result
    currentCoroutineContext().ensureActive()
    return online()
}

/**
 * Runs [work] in the core, and calls [stop] when this job is cancelled. The core does not see the end of a job, and it
 * forgets a stop that comes before its work began. So the stop is repeated for a second, or until the work ended.
 */
internal suspend fun <T> stoppable(stop: () -> Unit, work: suspend () -> T): T = coroutineScope {
    val ended = AtomicBoolean()
    val watch = launch(Dispatchers.Default, CoroutineStart.UNDISPATCHED) {
        try {
            awaitCancellation()
        } finally {
            withContext(NonCancellable) {
                repeat(20) {
                    if (ended.get()) return@withContext
                    stop()
                    delay(50)
                }
            }
        }
    }
    try {
        ensureActive()
        work()
    } finally {
        ended.set(true)
        watch.cancel()
    }
}
