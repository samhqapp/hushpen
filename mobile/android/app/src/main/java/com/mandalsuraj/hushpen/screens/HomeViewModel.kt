package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.data.HistoryStats
import com.mandalsuraj.hushpen.data.StorageUsage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

interface HomeData {
    suspend fun historyStats(sinceMs: Long): HistoryStats
    suspend fun storage(): StorageUsage
}

class HomeViewModel(private val data: HomeData, private val now: () -> Long = System::currentTimeMillis) : ViewModel() {
    private val mutableStats = MutableStateFlow<HistoryStats?>(null)
    val stats: StateFlow<HistoryStats?> = mutableStats
    private val mutableWeek = MutableStateFlow<HistoryStats?>(null)
    val week: StateFlow<HistoryStats?> = mutableWeek
    private val mutableStorage = MutableStateFlow<StorageUsage?>(null)
    val storage: StateFlow<StorageUsage?> = mutableStorage

    fun refresh() = viewModelScope.launch {
        quietly { mutableStats.value = data.historyStats(0) }
        quietly { mutableWeek.value = data.historyStats(now() - WEEK_MS) }
        quietly { mutableStorage.value = data.storage() }
    }

    private suspend fun quietly(action: suspend () -> Unit) {
        try {
            action()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
        }
    }

    companion object {
        const val WEEK_MS = 7L * 24 * 60 * 60 * 1000
        const val STORAGE_CARD_BYTES = 1_000_000_000L

        fun showsStorage(usage: StorageUsage?) = usage != null && usage.total > STORAGE_CARD_BYTES
    }
}
