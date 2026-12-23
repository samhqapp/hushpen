package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.core.DictionaryEntry
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

interface DictionaryData {
    val words: StateFlow<List<DictionaryEntry>>
    suspend fun initialize()
    suspend fun addWord(phrase: String, heardAs: String?)
    suspend fun updateWord(id: Long, phrase: String, heardAs: String?)
    suspend fun deleteWord(id: Long)
}

class DictionaryViewModel(private val repository: DictionaryData) : ViewModel() {
    val words = repository.words
    private val mutableNotice = MutableStateFlow<String?>(null)
    val notice: StateFlow<String?> = mutableNotice

    init { run { } }

    fun save(id: Long?, phrase: String, heardAs: String) = run {
        val heard = heardAs.trim().ifEmpty { null }
        if (id == null) repository.addWord(phrase, heard) else repository.updateWord(id, phrase, heard)
    }

    fun delete(id: Long) = run { repository.deleteWord(id) }

    private fun run(action: suspend () -> Unit) = viewModelScope.launch {
        mutableNotice.value = null
        try {
            repository.initialize()
            action()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            mutableNotice.value = problem.message ?: "The dictionary could not be saved."
        }
    }
}
