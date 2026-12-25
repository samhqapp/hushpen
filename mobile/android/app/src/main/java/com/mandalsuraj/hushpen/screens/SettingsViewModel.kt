package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.data.CleanupPreset
import com.mandalsuraj.hushpen.data.HistoryPrefs
import com.mandalsuraj.hushpen.data.cleanupMissing
import com.mandalsuraj.hushpen.data.cleanupMissingChanges
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.MicSettings
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

interface SettingsData {
    val cleanupEnabled: StateFlow<Boolean>
    val systemAvailable: StateFlow<Boolean>
    val keyboardPrefs: StateFlow<KeyboardPrefs>
    val dictationPrefs: StateFlow<DictationPrefs>
    val historyPrefs: StateFlow<HistoryPrefs>
    val speechLanguages: StateFlow<List<SpeechLanguage>>
    val models: StateFlow<List<Model>>
    val selectedModel: StateFlow<String>
    val presets: StateFlow<List<CleanupPreset>>
    val recentEmoji: StateFlow<List<String>>
    suspend fun setCleanup(enabled: Boolean)
    suspend fun updateKeyboard(change: (KeyboardPrefs) -> KeyboardPrefs)
    suspend fun updateDictation(change: (DictationPrefs) -> DictationPrefs)
    suspend fun updateHistory(change: (HistoryPrefs) -> HistoryPrefs)
    suspend fun tuneMicrophone(onStep: (Int, Int) -> Unit): MicSettings?
    suspend fun clearHistory()
    suspend fun clearClipboard()
    suspend fun clearRecentEmoji()
    suspend fun storageBytes(): Long
}

/** The line under "Find Best Settings", and whether the test listens now. */
data class MicTest(val line: String = "Talk normally for about 7 seconds.", val running: Boolean = false)

class SettingsViewModel(private val repository: SettingsData) : ViewModel() {
    // shortcut: these two read the app's own repository and stay false for any other, move them into SettingsData once PhoneRepository.kt can change (#196)
    private val phone = repository as? PhoneRepository
    val needsCleanupModel: StateFlow<Boolean> = phone?.run { cleanupMissingChanges().stateIn(viewModelScope, SharingStarted.Eagerly, cleanupMissing()) } ?: MutableStateFlow(false)

    /** A computer or a server does speech, so Live Text has nothing to show. */
    val remoteSpeech: StateFlow<Boolean> = phone?.run { speechSources.map { it.remote }.stateIn(viewModelScope, SharingStarted.Eagerly, speechSource().remote) } ?: MutableStateFlow(false)
    val cleanupEnabled = repository.cleanupEnabled
    val systemAvailable = repository.systemAvailable
    val keyboardPrefs = repository.keyboardPrefs
    val dictationPrefs = repository.dictationPrefs
    val historyPrefs = repository.historyPrefs
    val speechLanguages = repository.speechLanguages
    val models = repository.models
    val selectedModel = repository.selectedModel
    val presets = repository.presets
    val recentEmoji = repository.recentEmoji
    private val mutableStorage = MutableStateFlow(0L)
    val storageBytes: StateFlow<Long> = mutableStorage
    private val mutableTest = MutableStateFlow(MicTest())
    val micTest: StateFlow<MicTest> = mutableTest
    private val mutableNotice = MutableStateFlow<String?>(null)
    val notice: StateFlow<String?> = mutableNotice

    /** The size of the storage only fills one reading, so a failure leaves it out and says nothing. */
    fun refresh() = viewModelScope.launch {
        try {
            mutableStorage.value = repository.storageBytes()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
        }
    }

    fun setCleanup(enabled: Boolean) = run { repository.setCleanup(enabled) }
    fun updateKeyboard(change: (KeyboardPrefs) -> KeyboardPrefs) = run { repository.updateKeyboard(change) }
    fun updateDictation(change: (DictationPrefs) -> DictationPrefs) = run { repository.updateDictation(change) }
    fun updateHistory(change: (HistoryPrefs) -> HistoryPrefs) = run { repository.updateHistory(change) }
    fun clearHistory() = run { repository.clearHistory() }
    fun clearClipboard() = run { repository.clearClipboard() }
    fun clearRecentEmoji() = run { repository.clearRecentEmoji() }

    fun testMicrophone() {
        if (mutableTest.value.running) return
        mutableTest.value = MicTest("Listening", running = true)
        run {
            var result = "The microphone test failed."
            try {
                val best = repository.tuneMicrophone { step, count -> mutableTest.value = MicTest("Keep talking. Test $step of $count.", running = true) }
                if (best != null) repository.updateKeyboard { it.copy(noiseSuppressor = best.noiseSuppressor, autoGain = best.autoGain, echoCanceler = best.echoCanceler, inputGain = best.gain) }
                result = if (best == null) "No speech was heard. Nothing changed." else "The best settings are on."
            } finally {
                mutableTest.value = MicTest(result)
            }
        }
    }

    /** Gives true when the change is saved. A failure becomes the page's notice. */
    private fun run(action: suspend () -> Unit): Deferred<Boolean> = viewModelScope.async {
        mutableNotice.value = null
        try {
            action()
            true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            mutableNotice.value = problem.message ?: "The setting could not be saved."
            false
        }
    }
}
