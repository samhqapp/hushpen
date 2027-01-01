package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.core.DictionaryEntry
import com.mandalsuraj.hushpen.data.CleanupPreset
import com.mandalsuraj.hushpen.data.HistoryPrefs
import com.mandalsuraj.hushpen.core.LargeModel
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.download.DownloadControl
import com.mandalsuraj.hushpen.download.DownloadFailure
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.ime.HapticStrength
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.MicSettings
import com.mandalsuraj.hushpen.ime.languageList
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ScreenViewModelsTest {
    private val dispatcher = StandardTestDispatcher()

    @Before fun before() { Dispatchers.setMain(dispatcher) }
    @After fun after() { Dispatchers.resetMain() }

    @Test fun onlyCompletedScansReachPairing() = runTest(dispatcher) {
        val sent = mutableListOf<String>()
        pairFromScan(true, "cancelled") { sent.add(it) }
        val failed = runCatching { pairFromScan(false, null) { sent.add(it) } }
        assertTrue(failed.exceptionOrNull()?.message.orEmpty().contains("code and address"))
        pairFromScan(false, "pairing payload") { sent.add(it) }
        assertEquals(listOf("pairing payload"), sent)
    }

    @Test fun onboardingFactsCanChangeAfterReturningFromSettings() {
        val model = OnboardingViewModel()
        assertEquals(OnboardingState(), model.state.value)
        model.update(true, true, false)
        assertEquals(OnboardingState(true, true, false), model.state.value)
        model.update(false, false, false)
        assertEquals(OnboardingState(), model.state.value)
    }

    @Test fun modelIntentsReachTheRepositoryAndDownloadsGoToTheService() = runTest(dispatcher) {
        val data = FakeModels()
        val downloads = FakeDownloads()
        val model = ModelsViewModel(data, downloads)
        model.refresh()
        advanceUntilIdle()
        model.download("base-q5_1")
        model.select("base-q5_1")
        advanceUntilIdle()
        model.cancelDownload()
        assertEquals(listOf("refresh", "select:base-q5_1"), data.actions)
        assertEquals(listOf("start:base-q5_1", "cancel"), downloads.actions)
        assertEquals("base-q5_1", model.selectedModel.value)
    }

    @Test fun aDownloadFailureBelongsToItsModelAndClearsOnRetryOrDismiss() = runTest(dispatcher) {
        val downloads = FakeDownloads()
        val model = ModelsViewModel(FakeModels(), downloads)
        downloads.status.value = DownloadStatus(failure = DownloadFailure("base-q5_1", "DOWNLOAD_FAILED: offline"))
        assertEquals("DOWNLOAD_FAILED: offline", model.status.value.failureFor("base-q5_1")?.message)
        assertEquals(null, model.status.value.failureFor("small-q5_1"))
        model.download("base-q5_1")
        assertEquals(null, model.status.value.failure)
        downloads.status.value = DownloadStatus(failure = DownloadFailure("base-q5_1", "DOWNLOAD_FAILED: offline"))
        model.dismissFailure()
        assertEquals(null, model.status.value.failure)
    }

    @Test fun aNoticeIsNotReplayedAfterReturningToTheScreen() = runTest(dispatcher) {
        val data = FakeModels()
        val model = ModelsViewModel(data, FakeDownloads())
        model.verify("base-q5_1")
        advanceUntilIdle()
        assertEquals("The model did not pass verification.", model.notice.value)
        model.refresh()
        advanceUntilIdle()
        assertEquals(null, model.notice.value)
    }

    @Test fun failedVerificationLeavesAnActionableNotice() = runTest(dispatcher) {
        val data = FakeModels()
        val model = ModelsViewModel(data, FakeDownloads())
        advanceUntilIdle()
        model.verify("base-q5_1")
        advanceUntilIdle()
        assertEquals("The model did not pass verification.", model.notice.value)
    }

    @Test fun modelFailureKeepsTheSelectionAndCanRecover() = runTest(dispatcher) {
        val data = FakeModels()
        val model = ModelsViewModel(data, FakeDownloads())
        advanceUntilIdle()
        data.fail = true
        model.select("missing")
        advanceUntilIdle()
        assertEquals("base-q5_1", model.selectedModel.value)
        assertEquals("Model unavailable", model.notice.value)
        data.fail = false
        model.refresh()
        advanceUntilIdle()
        assertEquals(null, model.notice.value)
    }

    @Test fun settingsIntentsUseRepositoryState() = runTest(dispatcher) {
        val data = FakeSettings()
        val model = SettingsViewModel(data)
        model.setCleanup(true)
        model.updateHistory { it.copy(keepDays = 30) }
        advanceUntilIdle()
        assertTrue(model.cleanupEnabled.value)
        assertEquals(30, model.historyPrefs.value.keepDays)
    }

    @Test fun aMicrophoneTestSavesItsResultAndSaysSo() = runTest(dispatcher) {
        val data = FakeSettings()
        val model = SettingsViewModel(data)
        model.testMicrophone()
        assertTrue(model.micTest.value.running)
        advanceUntilIdle()
        assertEquals(MicTest("No speech was heard. Nothing changed."), model.micTest.value)
        assertEquals(KeyboardPrefs(), model.keyboardPrefs.value)
        data.heard = MicSettings(noiseSuppressor = true, autoGain = false, echoCanceler = false, gain = 150)
        model.testMicrophone()
        advanceUntilIdle()
        assertEquals(MicTest("The best settings are on."), model.micTest.value)
        assertEquals(KeyboardPrefs(noiseSuppressor = true, inputGain = 150), model.keyboardPrefs.value)
    }

    @Test fun settingsShowStorageAndPresets() = runTest(dispatcher) {
        val model = SettingsViewModel(FakeSettings())
        assertEquals(0L, model.storageBytes.value)
        model.refresh()
        advanceUntilIdle()
        assertEquals(2_000_000_000L, model.storageBytes.value)
        assertEquals("Email", model.presets.value.single().name)
    }

    @Test fun keyboardOptionsSaveTogether() = runTest(dispatcher) {
        val data = FakeSettings()
        val model = SettingsViewModel(data)
        model.updateKeyboard { it.copy(sound = true, hapticStrength = HapticStrength.Strong, warmMinutes = 15) }
        model.updateKeyboard { it.copy(haptics = false) }
        advanceUntilIdle()
        assertEquals(KeyboardPrefs(sound = true, haptics = false, hapticStrength = HapticStrength.Strong, warmMinutes = 15), model.keyboardPrefs.value)
    }

    @Test fun dictationOptionsSaveTogetherAndRememberRecentLanguages() = runTest(dispatcher) {
        val data = FakeSettings()
        val model = SettingsViewModel(data)
        model.updateDictation { it.withLanguage("de").copy(rules = false, profile = "email", threads = 4) }
        advanceUntilIdle()
        model.updateDictation { it.withLanguage("hi") }
        advanceUntilIdle()
        model.updateDictation { it.withLanguage(DictationPrefs.AUTO) }
        advanceUntilIdle()
        assertEquals(DictationPrefs("auto", listOf("hi", "de"), rules = false, profile = "email", threads = 4), model.dictationPrefs.value)
        assertEquals(listOf("auto", "hi", "de", "en"), languageList(model.speechLanguages.value, listOf("hi", "ja", "de")).map { it.code })
        assertEquals((1..7).map { "l$it" }.takeLast(5).reversed(), (1..7).fold(DictationPrefs()) { prefs, index -> prefs.withLanguage("l$index") }.recentLanguages)
        data.fail = true
        model.updateDictation { it.copy(threads = 6) }
        advanceUntilIdle()
        assertEquals(4, model.dictationPrefs.value.threads)
        assertEquals("Storage full", model.notice.value)
    }

    @Test fun dictionaryWordsAreAddedEditedAndDeleted() = runTest(dispatcher) {
        val data = FakeDictionary()
        val model = DictionaryViewModel(data)
        model.save(null, "Hushpen", " hush pen ")
        model.save(null, "Gurugram", "  ")
        advanceUntilIdle()
        assertEquals(listOf(DictionaryEntry(1, "Hushpen", "hush pen"), DictionaryEntry(2, "Gurugram", null)), model.words.value)
        model.save(2, "Gurgaon", "gurugram")
        model.delete(1)
        advanceUntilIdle()
        assertEquals(listOf(DictionaryEntry(2, "Gurgaon", "gurugram")), model.words.value)
        data.fail = true
        model.save(null, " ", "")
        advanceUntilIdle()
        assertEquals("Enter the word or phrase to write.", model.notice.value)
    }

    @Test fun settingsSaveFailureKeepsTheOldValue() = runTest(dispatcher) {
        val data = FakeSettings().also { it.fail = true }
        val model = SettingsViewModel(data)
        model.setCleanup(true)
        advanceUntilIdle()
        assertFalse(model.cleanupEnabled.value)
        assertEquals("Storage full", model.notice.value)
    }

    internal class FakeModels : ModelsData {
        override val models = MutableStateFlow<List<Model>>(emptyList())
        override val tooLarge = MutableStateFlow<List<LargeModel>>(emptyList())
        override val selectedModel = MutableStateFlow("base-q5_1")
        override val selectedCleanupModel = MutableStateFlow("s1-mini")
        override val download = MutableStateFlow(DownloadState())
        override val modelNotice = MutableStateFlow<String?>(null)
        override fun seenModelNotice() { modelNotice.value = null }
        val actions = mutableListOf<String>()
        var fail = false
        override suspend fun initialize() = Unit
        override suspend fun refresh() { actions += "refresh" }
        override suspend fun download(id: String) { actions += "download:$id" }
        override suspend fun verify(id: String) = false
        override suspend fun selectModel(id: String) {
            check(!fail) { "Model unavailable" }
            actions += "select:$id"
            selectedModel.value = id
        }
        override suspend fun delete(id: String) { actions += "delete:$id" }
        override fun cancelDownload() { actions += "cancel" }
        override fun details(id: String) = null
        override fun languages(id: String) = if (id == "tinyasr-hi") listOf("Hindi", "Marathi", "Urdu") else listOf("French", "German")
    }

    internal class FakeDownloads : DownloadControl {
        override val status = MutableStateFlow(DownloadStatus())
        val actions = mutableListOf<String>()
        override fun start(id: String) {
            actions += "start:$id"
            status.value = status.value.copy(failure = status.value.failure?.takeIf { it.modelId != id })
        }
        override fun cancel() { actions += "cancel" }
        override fun dismiss() { status.value = status.value.copy(failure = null) }
    }

    internal class FakeSettings : SettingsData {
        override val cleanupEnabled = MutableStateFlow(false)
        override val systemAvailable = MutableStateFlow(false)
        override val keyboardPrefs = MutableStateFlow(KeyboardPrefs())
        override val dictationPrefs = MutableStateFlow(DictationPrefs())
        override val historyPrefs = MutableStateFlow(HistoryPrefs())
        override val speechLanguages = MutableStateFlow(listOf(SpeechLanguage("en", "English"), SpeechLanguage("de", "German"), SpeechLanguage("hi", "Hindi")))
        override val models = MutableStateFlow<List<Model>>(emptyList())
        override val selectedModel = MutableStateFlow("base-q5_1")
        override val presets = MutableStateFlow(listOf(CleanupPreset("email", "Email", "", true)))
        override val recentEmoji = MutableStateFlow<List<String>>(emptyList())
        override val needsCleanupModel = MutableStateFlow(false)
        override val remoteSpeech = MutableStateFlow(false)
        var fail = false
        var heard: MicSettings? = null
        override suspend fun setCleanup(enabled: Boolean) {
            check(!fail) { "Storage full" }
            cleanupEnabled.value = enabled
        }
        override suspend fun updateKeyboard(change: (KeyboardPrefs) -> KeyboardPrefs) = keyboardPrefs.update(change)
        override suspend fun updateDictation(change: (DictationPrefs) -> DictationPrefs) {
            check(!fail) { "Storage full" }
            dictationPrefs.update(change)
        }
        override suspend fun updateHistory(change: (HistoryPrefs) -> HistoryPrefs) = historyPrefs.update(change)
        override suspend fun tuneMicrophone(onStep: (Int, Int) -> Unit) = heard
        override suspend fun clearHistory() = Unit
        override suspend fun clearClipboard() = Unit
        override suspend fun clearRecentEmoji() = Unit
        override suspend fun storageBytes() = 2_000_000_000L
    }

    private class FakeDictionary : DictionaryData {
        override val words = MutableStateFlow<List<DictionaryEntry>>(emptyList())
        override val ignoredBy = MutableStateFlow<String?>(null)
        var fail = false
        override suspend fun initialize() = Unit
        override suspend fun addWord(phrase: String, heardAs: String?) {
            check(!fail) { "Enter the word or phrase to write." }
            words.value += DictionaryEntry(words.value.size + 1L, phrase, heardAs)
        }
        override suspend fun updateWord(id: Long, phrase: String, heardAs: String?) {
            words.value = words.value.map { if (it.id == id) DictionaryEntry(id, phrase, heardAs) else it }
        }
        override suspend fun deleteWord(id: Long) { words.value = words.value.filter { it.id != id } }
    }
}
