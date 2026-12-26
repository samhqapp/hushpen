package com.mandalsuraj.hushpen

import com.mandalsuraj.hushpen.data.StorageScanner
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

data class DownloadState(val modelId: String? = null, val done: ULong = 0u, val total: ULong = 0u, val verifying: Boolean = false)

/** Reserve the files before starting a transfer. Cleanup holds the same lock until it finishes deleting. */
internal class DownloadFiles {
    val progress = MutableStateFlow(DownloadState())
    private val files = Mutex()

    suspend fun begin(id: String) = files.withLock {
        check(progress.compareAndSet(DownloadState(), DownloadState(modelId = id))) {
            "A model download is already running."
        }
    }

    suspend fun delete(ids: List<String>, remove: suspend () -> Unit) = files.withLock {
        val active = progress.value.modelId
        if (active != null) {
            check("cache:downloads" !in ids && StorageScanner.ModelPrefix + active !in ids && StorageScanner.VoicePrefix + active !in ids) {
                "Wait for the model download to finish or cancel it first."
            }
        }
        remove()
    }
}
