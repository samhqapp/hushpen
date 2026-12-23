package com.mandalsuraj.hushpen.share

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

interface ShareData {
    val models: StateFlow<List<Model>>
    val selectedModel: StateFlow<String>
    suspend fun initialize()
    suspend fun transcribeFile(uri: String, modelId: String?): String
}

enum class JobState { Waiting, Working, Done, Failed }

@Immutable
data class ShareJob(val uri: String, val name: String, val state: JobState = JobState.Waiting, val text: String = "", val error: String? = null)

@Immutable
data class ShareState(
    val jobs: List<ShareJob> = emptyList(),
    val modelId: String? = null,
    val started: Boolean = false,
    val loading: Boolean = true,
    val notice: String? = null,
) {
    val running get() = jobs.any { it.state == JobState.Working || (started && it.state == JobState.Waiting) }
    val results get() = jobs.filter { it.state == JobState.Done }
}

class ShareViewModel(private val data: ShareData) : ViewModel() {
    private val mutableState = MutableStateFlow(ShareState())
    val state: StateFlow<ShareState> = mutableState
    val models = data.models
    private var work: Job? = null

    init {
        viewModelScope.launch {
            try {
                data.initialize()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: Exception) {
                mutableState.update { it.copy(notice = problem.message ?: "Hushpen could not load its models.") }
            }
            mutableState.update { state -> state.copy(loading = false, modelId = state.modelId ?: defaultModel()) }
        }
    }

    fun add(files: List<Pair<String, String>>) = mutableState.update { state ->
        val known = state.jobs.map { it.uri }.toSet()
        state.copy(jobs = state.jobs + files.distinctBy { it.first }.filter { it.first !in known }.map { (uri, name) -> ShareJob(uri, name) })
    }

    fun choose(id: String) = mutableState.update { it.copy(modelId = id) }

    fun start() {
        if (work?.isActive == true) return
        mutableState.update { state -> state.copy(started = true, jobs = state.jobs.map { if (it.state == JobState.Failed) it.copy(state = JobState.Waiting, error = null) else it }) }
        work = viewModelScope.launch {
            while (true) {
                val next = mutableState.value.jobs.firstOrNull { it.state == JobState.Waiting } ?: break
                set(next.uri) { it.copy(state = JobState.Working) }
                try {
                    val text = data.transcribeFile(next.uri, mutableState.value.modelId)
                    set(next.uri) { it.copy(state = JobState.Done, text = text.trim()) }
                } catch (cancelled: CancellationException) {
                    set(next.uri) { it.copy(state = JobState.Waiting) }
                    throw cancelled
                } catch (problem: Exception) {
                    set(next.uri) { it.copy(state = JobState.Failed, error = problem.message ?: "The file could not be transcribed.") }
                }
            }
        }
    }

    private fun set(uri: String, change: (ShareJob) -> ShareJob) = mutableState.update { state ->
        state.copy(jobs = state.jobs.map { if (it.uri == uri) change(it) else it })
    }

    private fun defaultModel(): String? {
        val ready = readySpeech(data.models.value)
        return ready.firstOrNull { it.id == data.selectedModel.value }?.id ?: ready.firstOrNull()?.id
    }

    companion object {
        fun readySpeech(models: List<Model>) = models.filter { it.kind == ModelKind.SPEECH && it.status == ModelStatus.READY }
    }
}
