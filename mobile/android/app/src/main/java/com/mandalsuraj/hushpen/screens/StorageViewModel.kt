package com.mandalsuraj.hushpen.screens

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.data.StorageItem
import com.mandalsuraj.hushpen.data.StorageUsage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

interface StorageData {
    suspend fun storage(): StorageUsage
    suspend fun storageItems(): List<StorageItem>
    suspend fun deleteStorage(ids: List<String>)
}

enum class StorageSort(val label: String) { Size("Size"), Name("Name"), LastUsed("Last used") }

@Immutable
data class StorageState(
    val usage: StorageUsage? = null,
    val items: List<StorageItem> = emptyList(),
    val sort: StorageSort = StorageSort.Size,
    val kinds: Set<String> = emptySet(),
    val selected: Set<String> = emptySet(),
    val loading: Boolean = true,
    val deleting: Boolean = false,
    val notice: String? = null,
) {
    val presentKinds get() = items.map { it.kind }.distinct().sortedBy { KindOrder.indexOf(it).let { index -> if (index < 0) KindOrder.size else index } }

    val visible get() = items.filter { kinds.isEmpty() || it.kind in kinds }.let { list ->
        when (sort) {
            StorageSort.Size -> list.sortedByDescending { it.bytes }
            StorageSort.Name -> list.sortedBy { it.name.lowercase() }
            StorageSort.LastUsed -> list.sortedByDescending { it.lastUsedMs }
        }
    }

    val selectedBytes get() = items.filter { it.id in selected }.sumOf { it.bytes }

    val allVisibleSelected get() = visible.isNotEmpty() && visible.all { it.id in selected }

    companion object {
        val KindOrder = listOf("model", "voice", "history", "audio", "cache", "clipboard")
    }
}

class StorageViewModel(private val data: StorageData) : ViewModel() {
    private val mutableState = MutableStateFlow(StorageState())
    val state: StateFlow<StorageState> = mutableState

    fun refresh() = viewModelScope.launch {
        mutableState.update { it.copy(notice = null) }
        load()
    }

    private suspend fun load() {
        attempt {
            val items = data.storageItems()
            val usage = data.storage()
            mutableState.update { state ->
                val ids = items.map { it.id }.toSet()
                state.copy(usage = usage, items = items, selected = state.selected intersect ids, kinds = state.kinds intersect items.map { it.kind }.toSet(), loading = false)
            }
        }
        mutableState.update { it.copy(loading = false) }
    }

    fun sort(sort: StorageSort) = mutableState.update { it.copy(sort = sort) }

    fun toggleKind(kind: String) = mutableState.update { state ->
        val kinds = if (kind in state.kinds) state.kinds - kind else state.kinds + kind
        val visible = state.copy(kinds = kinds).visible.map { it.id }.toSet()
        state.copy(kinds = kinds, selected = state.selected intersect visible)
    }

    fun toggle(id: String) = mutableState.update { it.copy(selected = if (id in it.selected) it.selected - id else it.selected + id) }

    fun toggleAll() = mutableState.update { state ->
        state.copy(selected = if (state.allVisibleSelected) emptySet() else state.visible.map { it.id }.toSet())
    }

    fun clearSelection() = mutableState.update { it.copy(selected = emptySet()) }

    fun deleteSelected() {
        val ids = mutableState.value.selected.toList()
        if (ids.isEmpty() || mutableState.value.deleting) return
        viewModelScope.launch {
            mutableState.update { it.copy(deleting = true, notice = null) }
            attempt {
                data.deleteStorage(ids)
                mutableState.update { it.copy(selected = emptySet()) }
            }
            mutableState.update { it.copy(deleting = false) }
            load()
        }
    }

    private suspend fun attempt(action: suspend () -> Unit) {
        try {
            action()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            mutableState.update { it.copy(notice = problem.message ?: "Storage could not be read.") }
        }
    }
}
