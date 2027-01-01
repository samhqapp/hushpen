package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.core.LargeModel
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelDetails
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.download.DownloadControl
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

interface ModelsData {
    val models: StateFlow<List<Model>>

    /** The models this phone has too little memory for. */
    val tooLarge: StateFlow<List<LargeModel>>
    val selectedModel: StateFlow<String>
    val selectedCleanupModel: StateFlow<String>
    val download: StateFlow<Map<String, DownloadState>>

    /** Says that an update changed the speech model, until [seenModelNotice]. */
    val modelNotice: StateFlow<String?>
    fun seenModelNotice()
    suspend fun initialize()
    suspend fun refresh()
    suspend fun download(id: String)
    suspend fun verify(id: String): Boolean
    suspend fun selectModel(id: String)

    /** Leaves a model that is at work. */
    suspend fun delete(id: String)

    /** What the catalog says about a model, or nothing before it is read. */
    fun details(id: String): ModelDetails?

    /** The names of the languages a speech model hears. */
    fun languages(id: String): List<String>
}

class ModelsViewModel(private val repository: ModelsData, private val downloads: DownloadControl) : ViewModel() {
    val models = repository.models
    val tooLarge = repository.tooLarge
    val selectedModel = repository.selectedModel
    val selectedCleanupModel = repository.selectedCleanupModel
    val download = repository.download
    val status = downloads.status
    private val mutableNotice = MutableStateFlow<String?>(null)
    val notice: StateFlow<String?> = mutableNotice
    val moved = repository.modelNotice
    fun seenMoved() = repository.seenModelNotice()

    fun details(id: String) = repository.details(id)
    fun languages(id: String) = repository.languages(id)
    fun refresh() = run { repository.refresh() }
    fun download(id: String) {
        mutableNotice.value = null
        downloads.start(id)
    }
    fun verify(id: String) = run {
        if (!repository.verify(id)) mutableNotice.value = "The model did not pass verification."
    }
    fun select(id: String) = run { repository.selectModel(id) }

    fun delete(id: String) = run {
        repository.delete(id)
        check(models.value.none { it.id == id && it.status != ModelStatus.MISSING }) { "The model is in use right now. Try again in a moment." }
    }
    fun cancelDownload(id: String) = downloads.cancel(id)
    fun dismissFailure() = status.value.failure?.let { downloads.dismiss(it.modelId) }

    /** Gives true when [action] worked. */
    private fun run(action: suspend () -> Unit): Deferred<Boolean> = viewModelScope.async {
        mutableNotice.value = null
        try {
            repository.initialize()
            action()
            true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            mutableNotice.value = problem.message ?: "The model action failed."
            false
        }
    }
}
