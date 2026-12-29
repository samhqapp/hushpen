package com.mandalsuraj.hushpen

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicBoolean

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
