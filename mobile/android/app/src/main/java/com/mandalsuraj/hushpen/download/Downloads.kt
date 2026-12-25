package com.mandalsuraj.hushpen.download

import android.content.Context
import android.content.Intent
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

@Immutable
data class DownloadStatus(
    val modelId: String? = null,
    val queued: List<String> = emptyList(),
    val attempt: Int = 0,
    val retryInMs: Long = 0,
    val waitingForNetwork: Boolean = false,
    val failure: DownloadFailure? = null,
) {
    val busy get() = modelId != null
    fun failureFor(id: String) = failure?.takeIf { it.modelId == id }
}

interface DownloadControl {
    val status: StateFlow<DownloadStatus>
    fun start(id: String)
    fun cancel()
    fun dismiss()
}

class Downloads(private val context: Context) : DownloadControl {
    internal val mutableStatus = MutableStateFlow(DownloadStatus())
    override val status: StateFlow<DownloadStatus> = mutableStatus.asStateFlow()

    override fun start(id: String) {
        mutableStatus.update { if (it.failure?.modelId == id) it.copy(failure = null) else it }
        context.startForegroundService(DownloadService.startIntent(context, id))
    }

    override fun cancel() {
        if (mutableStatus.value.busy) context.startService(Intent(context, DownloadService::class.java).setAction(DownloadService.CANCEL))
    }

    override fun dismiss() = mutableStatus.update { it.copy(failure = null) }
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
    private val queue = ArrayDeque<String>()

    @Synchronized
    fun enqueue(id: String): Boolean {
        if (id == status.value.modelId || id in queue) return false
        queue.addLast(id)
        status.update { it.copy(queued = queue.toList()) }
        return true
    }

    @Synchronized
    fun clear() {
        queue.clear()
        status.update { it.copy(queued = emptyList()) }
    }

    @Synchronized
    private fun next(): String? = queue.removeFirstOrNull()?.also { id ->
        status.update { DownloadStatus(modelId = id, queued = queue.toList(), failure = it.failure?.takeIf { failure -> failure.modelId != id }) }
    }

    suspend fun drain() {
        try {
            while (true) run(next() ?: break)
        } finally {
            status.update { it.copy(modelId = null, queued = emptyList(), attempt = 0, retryInMs = 0, waitingForNetwork = false) }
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
                    status.update { it.copy(failure = DownloadFailure(id, message ?: "The download failed.")) }
                    return
                }
                val wait = DownloadRetry.delayMs(attempt)
                status.update { it.copy(attempt = attempt, retryInMs = wait) }
                sleep(wait)
                if (!online()) {
                    status.update { it.copy(waitingForNetwork = true) }
                    while (!online()) sleep(2_000)
                }
                status.update { it.copy(retryInMs = 0, waitingForNetwork = false) }
                attempt += 1
            }
        }
    }
}
