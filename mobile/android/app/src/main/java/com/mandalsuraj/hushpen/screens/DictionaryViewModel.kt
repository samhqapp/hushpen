package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.DictionaryEntry
import com.mandalsuraj.hushpen.data.speechEndpoint
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn

interface DictionaryData {
    val words: StateFlow<List<DictionaryEntry>>
    suspend fun initialize()
    suspend fun addWord(phrase: String, heardAs: String?)
    suspend fun updateWord(id: Long, phrase: String, heardAs: String?)
    suspend fun deleteWord(id: Long)
}

class DictionaryViewModel(private val repository: DictionaryData) : ViewModel() {
    val words = repository.words

    /**
     * The name of the chosen speech model when it reads no words, so only "Heard As" works with it. Whisper reads them, and so may a server.
     * shortcut: asks the app's own repository and stays null for any other, move it into DictionaryData once PhoneRepository.kt can change (#196)
     */
    val ignoredBy: StateFlow<String?> = (repository as? PhoneRepository)?.let { phone ->
        combine(phone.models, phone.selectedModel, phone.online) { models, chosen, online ->
            models.firstOrNull { it.id == chosen }?.name?.takeIf { online.speechEndpoint() == null && !it.startsWith("Whisper", ignoreCase = true) }
        }.stateIn(viewModelScope, SharingStarted.Eagerly, null)
    } ?: MutableStateFlow(null)
    private val mutableNotice = MutableStateFlow<String?>(null)
    val notice: StateFlow<String?> = mutableNotice

    init { run { } }

    fun save(id: Long?, phrase: String, heardAs: String) = run {
        val heard = heardAs.trim().ifEmpty { null }
        if (id == null) repository.addWord(phrase, heard) else repository.updateWord(id, phrase, heard)
    }

    fun delete(id: Long) = run { repository.deleteWord(id) }

    /** Gives true when the change is saved. */
    private fun run(action: suspend () -> Unit): Deferred<Boolean> = viewModelScope.async {
        mutableNotice.value = null
        try {
            repository.initialize()
            action()
            true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            mutableNotice.value = problem.message ?: "The dictionary could not be saved."
            false
        }
    }
}
