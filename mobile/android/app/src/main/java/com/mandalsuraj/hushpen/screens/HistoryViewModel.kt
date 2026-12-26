package com.mandalsuraj.hushpen.screens

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.data.HistoryItem
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

interface HistoryData {
    suspend fun history(query: String, limit: Int, offset: Int): List<HistoryItem>
    suspend fun item(id: String): HistoryItem?
    suspend fun deleteHistory(ids: List<String>)
    suspend fun exportHistory(format: String): File
}

@Immutable
data class Exported(val file: File, val format: String)

@Immutable
data class HistoryState(
    val query: String = "",
    val items: List<HistoryItem> = emptyList(),
    val loading: Boolean = false,
    /** The first page is read, so an empty list really means no dictations. */
    val loaded: Boolean = false,
    val end: Boolean = false,
    /** A tap marks a dictation instead of opening it. */
    val selecting: Boolean = false,
    val selected: Set<String> = emptySet(),
    val notice: String? = null,
    val exported: Exported? = null,
) {
    fun selectedItems() = items.filter { it.id in selected }
}

class HistoryViewModel(private val data: HistoryData, private val pageSize: Int = PAGE) : ViewModel() {
    private val mutableState = MutableStateFlow(HistoryState())
    val state: StateFlow<HistoryState> = mutableState
    private var loadJob: Job? = null
    private var exportJob: Job? = null

    fun refresh() {
        mutableState.update { it.copy(notice = null) }
        reload(delayMs = 0, keep = mutableState.value.items.size)
    }

    fun search(query: String) {
        if (query == mutableState.value.query) return
        mutableState.update { it.copy(query = query, selected = emptySet()) }
        reload(delayMs = 250, keep = 0)
    }

    fun loadMore() {
        val current = mutableState.value
        if (current.loading || current.end || loadJob?.isActive == true) return
        loadJob = viewModelScope.launch {
            mutableState.update { it.copy(loading = true) }
            attempt {
                val page = data.history(current.query, pageSize, current.items.size)
                mutableState.update { state ->
                    state.copy(items = (state.items + page).distinctBy { it.id }, end = page.size < pageSize)
                }
            }
            mutableState.update { it.copy(loading = false) }
        }
    }

    private fun reload(delayMs: Long, keep: Int) {
        loadJob?.cancel()
        loadJob = viewModelScope.launch {
            if (delayMs > 0) delay(delayMs)
            mutableState.update { it.copy(loading = true) }
            val limit = maxOf(pageSize, keep)
            attempt {
                val page = data.history(mutableState.value.query, limit, 0)
                mutableState.update { state ->
                    val ids = page.map { it.id }.toSet()
                    state.copy(items = page, loaded = true, end = page.size < limit, selected = state.selected intersect ids)
                }
            }
            mutableState.update { it.copy(loading = false) }
        }
    }

    fun select() = mutableState.update { it.copy(selecting = true) }

    fun toggle(id: String) = mutableState.update { it.copy(selecting = true, selected = if (id in it.selected) it.selected - id else it.selected + id) }

    fun selectAll() = mutableState.update { state -> state.copy(selecting = true, selected = if (state.selected.size == state.items.size) emptySet() else state.items.map { it.id }.toSet()) }

    fun clearSelection() = mutableState.update { it.copy(selecting = false, selected = emptySet()) }

    fun delete(ids: Collection<String>) {
        if (ids.isEmpty()) return
        viewModelScope.launch {
            attempt {
                data.deleteHistory(ids.toList())
                val keep = mutableState.value.items.size
                mutableState.update { state -> state.copy(items = state.items.filterNot { it.id in ids }, selecting = false, selected = emptySet()) }
                // A pending page may still contain deleted rows or use an offset from before the deletion.
                if (loadJob?.isActive == true) reload(delayMs = 0, keep = keep)
            }
        }
    }

    fun deleteSelected() = delete(mutableState.value.selected)

    /** One dictation for its own page. It can be older than the loaded pages. */
    suspend fun item(id: String): HistoryItem? {
        var found = mutableState.value.items.firstOrNull { it.id == id }
        if (found == null) attempt { found = data.item(id) }
        return found
    }

    fun export(format: String) {
        // Each export clears the shared directory. Keep the current file until the share sheet opens.
        if (exportJob?.isActive == true || mutableState.value.exported != null) return
        exportJob = viewModelScope.launch {
            attempt {
                val file = data.exportHistory(format)
                mutableState.update { it.copy(exported = Exported(file, format)) }
            }
        }
    }

    fun exportHandled() = mutableState.update { it.copy(exported = null) }

    private suspend fun attempt(action: suspend () -> Unit) {
        try {
            action()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            mutableState.update { it.copy(notice = problem.message ?: "History could not be loaded.") }
        }
    }

    companion object {
        const val PAGE = 50
        val Formats = listOf("txt" to "Text", "csv" to "CSV", "json" to "JSON")
    }
}
