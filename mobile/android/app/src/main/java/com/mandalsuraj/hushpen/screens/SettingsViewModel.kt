package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.data.CleanupPreset
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

interface SettingsData {
    val cleanupEnabled: StateFlow<Boolean>
    val hapticsEnabled: StateFlow<Boolean>
    val systemAvailable: StateFlow<Boolean>
    val keyboardPrefs: StateFlow<KeyboardPrefs>
    val dictationPrefs: StateFlow<DictationPrefs>
    val speechLanguages: StateFlow<List<SpeechLanguage>>
    suspend fun setCleanup(enabled: Boolean)
    suspend fun setHaptics(enabled: Boolean)
    suspend fun setKeyboardPrefs(prefs: KeyboardPrefs)
    suspend fun setDictationPrefs(prefs: DictationPrefs)
}

interface SettingsSummary {
    val models: StateFlow<List<Model>>
    val selectedModel: StateFlow<String>
    val presets: StateFlow<List<CleanupPreset>>
    suspend fun storageBytes(): Long
}

object EmptySummary : SettingsSummary {
    override val models: StateFlow<List<Model>> = MutableStateFlow(emptyList())
    override val selectedModel: StateFlow<String> = MutableStateFlow("")
    override val presets: StateFlow<List<CleanupPreset>> = MutableStateFlow(emptyList())
    override suspend fun storageBytes() = 0L
}

class SettingsViewModel(private val repository: SettingsData, private val summary: SettingsSummary = EmptySummary) : ViewModel() {
    val cleanupEnabled = repository.cleanupEnabled
    val hapticsEnabled = repository.hapticsEnabled
    val systemAvailable = repository.systemAvailable
    val keyboardPrefs = repository.keyboardPrefs
    val dictationPrefs = repository.dictationPrefs
    val speechLanguages = repository.speechLanguages
    val models = summary.models
    val selectedModel = summary.selectedModel
    val presets = summary.presets
    private val mutableStorage = MutableStateFlow(0L)
    val storageBytes: StateFlow<Long> = mutableStorage
    private val mutableNotice = MutableStateFlow<String?>(null)
    val notice: StateFlow<String?> = mutableNotice

    fun refresh() = viewModelScope.launch {
        try {
            mutableStorage.value = summary.storageBytes()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
        }
    }

    fun setCleanup(enabled: Boolean) = run { repository.setCleanup(enabled) }
    fun setHaptics(enabled: Boolean) = run { repository.setHaptics(enabled) }
    fun updateDictation(change: (DictationPrefs) -> DictationPrefs) = run { repository.setDictationPrefs(change(repository.dictationPrefs.value)) }
    fun updateKeyboard(change: (KeyboardPrefs) -> KeyboardPrefs) = run { repository.setKeyboardPrefs(change(repository.keyboardPrefs.value)) }

    private fun run(action: suspend () -> Unit) = viewModelScope.launch {
        mutableNotice.value = null
        try {
            action()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            mutableNotice.value = problem.message ?: "The setting could not be saved."
        }
    }
}
