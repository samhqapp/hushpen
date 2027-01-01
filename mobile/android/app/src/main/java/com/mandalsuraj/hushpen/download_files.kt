package com.mandalsuraj.hushpen

import com.mandalsuraj.hushpen.data.StorageScanner
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

data class DownloadState(val modelId: String? = null, val done: ULong = 0u, val total: ULong = 0u, val verifying: Boolean = false, val queued: Boolean = false)

/** Reserve the files before starting a transfer. Cleanup holds the same lock until it finishes deleting. */
internal class DownloadFiles {
    val progress = MutableStateFlow<Map<String, DownloadState>>(emptyMap())
    private val files = Mutex()

    suspend fun begin(id: String) = files.withLock {
        check(id !in progress.value) { "This model download is already running." }
        report(id, DownloadState(id))
    }

    fun report(id: String, state: DownloadState) = progress.update { it + (id to state) }
    fun finish(id: String) = progress.update { it - id }

    suspend fun delete(ids: List<String>, remove: suspend () -> Unit) = files.withLock {
        for (active in progress.value.keys) {
            check("cache:downloads" !in ids && StorageScanner.ModelPrefix + active !in ids && StorageScanner.VoicePrefix + active !in ids) {
                "Wait for the model download to finish or cancel it first."
            }
        }
        remove()
    }
}
