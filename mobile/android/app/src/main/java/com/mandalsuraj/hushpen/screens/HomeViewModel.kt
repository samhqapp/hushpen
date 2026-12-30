package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.data.StorageUsage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

interface HomeData {
    suspend fun activity(): List<Activity>
    suspend fun recent(): List<HistoryItem>
    suspend fun storage(): StorageUsage
}

/** What Home and Stats count and show. Null until it is read, so an empty history never flashes by. */
class HomeViewModel(private val data: HomeData) : ViewModel() {
    private val mutableActivity = MutableStateFlow<List<Activity>?>(null)
    val activity: StateFlow<List<Activity>?> = mutableActivity
    private val mutableRecent = MutableStateFlow<List<HistoryItem>?>(null)
    val recent: StateFlow<List<HistoryItem>?> = mutableRecent
    private val mutableStorage = MutableStateFlow<StorageUsage?>(null)
    val storage: StateFlow<StorageUsage?> = mutableStorage
    private val mutableLoaded = MutableStateFlow(false)

    /** The history was read, or could not be. */
    val loaded: StateFlow<Boolean> = mutableLoaded

    fun refresh() = viewModelScope.launch {
        quietly { mutableActivity.value = data.activity() }
        quietly { mutableRecent.value = data.recent() }
        mutableLoaded.value = true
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
        /** What Home reads at most. It shows the last two days of it, and the History tab has the rest. */
        const val RECENT = 30
        const val STORAGE_CARD_BYTES = 1_000_000_000L

        fun showsStorage(usage: StorageUsage?) = usage != null && usage.total > STORAGE_CARD_BYTES
    }
}
