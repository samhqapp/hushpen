package com.mandalsuraj.hushpen.download

import android.content.Context
import androidx.compose.runtime.Immutable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

@Immutable
data class DownloadFailure(val modelId: String, val message: String) {
    /** Hugging Face wants a token, or another one. */
    val needsAccess get() = ACCESS_NEEDED in message
}

private const val ACCESS_NEEDED = "MODEL_ACCESS_NEEDED"

enum class Attempt { Running, Retrying, Offline }

@Immutable
data class DownloadStatus(
    val active: Map<String, Attempt> = emptyMap(),
    val failures: Map<String, DownloadFailure> = emptyMap(),
) {
    val busy get() = active.isNotEmpty()
    val modelId get() = active.keys.firstOrNull()
    val failure get() = failures.values.lastOrNull()
    fun failureFor(id: String) = failures[id]
    fun clear(id: String) = copy(failures = failures - id)
    fun failed(problem: DownloadFailure) = copy(failures = failures + (problem.modelId to problem))
}

interface DownloadControl {
    val status: StateFlow<DownloadStatus>
    fun start(id: String)
    fun cancel(id: String)
    fun dismiss(id: String)
}

class Downloads(private val context: Context) : DownloadControl {
    internal val mutableStatus = MutableStateFlow(DownloadStatus())
    override val status: StateFlow<DownloadStatus> = mutableStatus.asStateFlow()

    override fun start(id: String) {
        dismiss(id)
        context.startForegroundService(DownloadService.startIntent(context, id))
    }

    override fun cancel(id: String) {
        if (id in mutableStatus.value.active) context.startService(DownloadService.startIntent(context, id).setAction(DownloadService.CANCEL))
    }

    override fun dismiss(id: String) = mutableStatus.update { it.clear(id) }
}

object DownloadRetry {
    const val ATTEMPTS = 6
    private val final = listOf("MODEL_HASH_MISMATCH", "MODEL_HOST_BLOCKED", "MODEL_NO_SPACE", ACCESS_NEEDED, "already running", "unknown model")

    fun retryable(message: String?): Boolean = message == null || final.none { message.contains(it, ignoreCase = true) }

    fun delayMs(attempt: Int): Long = (2_000L shl (attempt - 1).coerceIn(0, 5)).coerceAtMost(60_000L)
}

class DownloadRunner(
    private val status: MutableStateFlow<DownloadStatus>,
    private val fetch: suspend (String) -> Unit,
    private val online: suspend () -> Boolean,
    private val sleep: suspend (Long) -> Unit = { delay(it) },
) {
    private fun mark(id: String, attempt: Attempt) {
        status.update { it.clear(id).copy(active = it.active + (id to attempt)) }
    }

    suspend fun download(id: String) {
        mark(id, Attempt.Running)
        try {
            run(id)
        } finally {
            status.update { it.copy(active = it.active - id) }
        }
    }

    private suspend fun run(id: String) {
        var attempt = 1
        while (true) {
            try {
                fetch(id)
                return
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: Exception) {
                val message = problem.message
                if (!DownloadRetry.retryable(message) || attempt >= DownloadRetry.ATTEMPTS) {
                    status.update { it.failed(DownloadFailure(id, message ?: "The download failed.")) }
                    return
                }
                val wait = DownloadRetry.delayMs(attempt)
                mark(id, Attempt.Retrying)
                sleep(wait)
                if (!online()) {
                    mark(id, Attempt.Offline)
                    while (!online()) sleep(2_000)
                }
                mark(id, Attempt.Running)
                attempt += 1
            }
        }
    }
}
