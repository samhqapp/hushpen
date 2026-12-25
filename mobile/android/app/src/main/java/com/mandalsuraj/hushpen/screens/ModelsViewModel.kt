package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelDetails
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.data.StorageScanner
import com.mandalsuraj.hushpen.download.DownloadControl
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

interface ModelsData {
    val models: StateFlow<List<Model>>
    val selectedModel: StateFlow<String>
    val selectedCleanupModel: StateFlow<String>
    val download: StateFlow<DownloadState>
    suspend fun initialize()
    suspend fun refresh()
    suspend fun download(id: String)
    suspend fun verify(id: String): Boolean
    suspend fun selectModel(id: String)
    fun cancelDownload()

    /** What the catalog says about a model, or nothing before it is read. */
    fun details(id: String): ModelDetails?
}

class ModelsViewModel(private val repository: ModelsData, private val downloads: DownloadControl) : ViewModel() {
    val models = repository.models
    val selectedModel = repository.selectedModel
    val selectedCleanupModel = repository.selectedCleanupModel
    val download = repository.download
    val status = downloads.status
    private val mutableNotice = MutableStateFlow<String?>(null)
    val notice: StateFlow<String?> = mutableNotice

    fun details(id: String) = repository.details(id)
    fun refresh() = run { repository.refresh() }
    fun download(id: String) {
        mutableNotice.value = null
        downloads.start(id)
    }
    fun verify(id: String) = run {
        if (!repository.verify(id)) mutableNotice.value = "The model did not pass verification."
    }
    fun select(id: String) = run { repository.selectModel(id) }

    /** The storage page's own delete, which leaves a model that is at work. */
    fun delete(id: String) = run {
        // shortcut: works with the app's own repository only, add a delete to ModelsData once PhoneRepository.kt can change (#196)
        (repository as? PhoneRepository)?.deleteStorage(listOf(StorageScanner.ModelPrefix + id))
        check(models.value.none { it.id == id && it.status != ModelStatus.MISSING }) { "The model is in use right now. Try again in a moment." }
    }
    fun cancelDownload() = downloads.cancel()
    fun dismissFailure() = downloads.dismiss()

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
