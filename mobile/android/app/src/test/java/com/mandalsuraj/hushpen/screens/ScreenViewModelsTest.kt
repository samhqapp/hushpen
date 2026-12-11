package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.core.DictionaryEntry
import com.mandalsuraj.hushpen.data.CleanupPreset
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.HostUnloadRule
import com.mandalsuraj.hushpen.core.PairedDesktop
import com.mandalsuraj.hushpen.core.PairingState
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.download.DownloadControl
import com.mandalsuraj.hushpen.download.DownloadFailure
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.ime.HapticStrength
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.server.ServerState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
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
        model.setHaptics(false)
        advanceUntilIdle()
        assertTrue(model.cleanupEnabled.value)
        assertFalse(model.hapticsEnabled.value)
    }

    @Test fun settingsSummaryShowsStorageAndPresets() = runTest(dispatcher) {
        val summary = object : SettingsSummary {
            override val models = MutableStateFlow<List<Model>>(emptyList())
            override val selectedModel = MutableStateFlow("base-q5_1")
            override val presets = MutableStateFlow(listOf(CleanupPreset("email", "Email", "", true)))
            override suspend fun storageBytes() = 2_000_000_000L
        }
        val model = SettingsViewModel(FakeSettings(), summary)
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
        advanceUntilIdle()
        model.setHaptics(false)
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
        assertEquals(listOf("auto", "hi", "de", "en"), languageChoices(model.speechLanguages.value, listOf("hi", "ja", "de")).map { it.code })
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

    @Test fun scannerForwardsTheWholeOfferToRustWithoutParsingIt() = runTest(dispatcher) {
        val data = FakeDevices()
        val model = DevicesViewModel(data)
        model.scan()
        assertTrue(model.scannerOpen.value)
        val offer = "{\"version\":2,\"host\":\"100.64.0.1\",\"port\":7342,\"key\":\"test-key\",\"token\":\"test-token\",\"expires\":1800000000}"
        model.scanned(offer)
        advanceUntilIdle()
        assertFalse(model.scannerOpen.value)
        assertEquals(listOf("pair:$offer"), data.actions)
    }

    @Test fun aTypedCodeGoesToRustAndAFailureKeepsTheSheetOpen() = runTest(dispatcher) {
        val data = FakeDevices()
        val model = DevicesViewModel(data)
        model.typeCode()
        assertTrue(model.typing.value)
        data.failure = "The code was wrong."
        model.pairCode("1234 5678", "")
        advanceUntilIdle()
        assertTrue(model.typing.value)
        assertEquals("The code was wrong.", model.codeError.value)
        data.failure = null
        model.pairCode("1234 5678", "mac.local:7000")
        advanceUntilIdle()
        assertFalse(model.typing.value)
        assertEquals("Studio Mac paired.", model.notice.value)
        assertEquals(listOf("code:1234 5678@", "code:1234 5678@mac.local:7000"), data.actions)
    }

    @Test fun theNearbyWindowOpensWithTheScreenShowsTheNumberAndClosesWithTheScreen() = runTest(dispatcher) {
        val data = FakeDevices()
        val model = DevicesViewModel(data)
        data.serverState.value = ServerState(true, 7342)
        runCurrent()
        model.watch()
        advanceTimeBy(50)
        assertEquals(listOf("open"), data.actions)
        data.state = PairingState.Comparing("482913")
        advanceTimeBy(500)
        assertEquals("482913", model.comparing.value)
        model.answer("482913", true)
        runCurrent()
        assertEquals(null, model.comparing.value)
        assertEquals("answer:482913:true", data.actions.last())
        model.unwatch()
        runCurrent()
        assertEquals("close", data.actions.last())
    }

    @Test fun theNearbyWindowStaysClosedAfterAPairingUntilThePersonAsksAgain() = runTest(dispatcher) {
        val data = FakeDevices()
        val model = DevicesViewModel(data)
        data.serverState.value = ServerState(true, 7342)
        runCurrent()
        model.watch()
        advanceTimeBy(50)
        data.state = PairingState.Paired
        advanceTimeBy(2_000)
        assertEquals(listOf("open"), data.actions)
        assertEquals("Computer paired.", model.notice.value)
        assertFalse(model.listening.value)
        data.state = PairingState.Failed("The numbers did not match.")
        advanceTimeBy(500)
        data.state = PairingState.Closed
        advanceTimeBy(2_000)
        assertEquals(listOf("open"), data.actions)
        model.reopenPairing()
        runCurrent()
        assertEquals(listOf("open", "open"), data.actions)
        model.unwatch()
        runCurrent()
    }

    @Test fun devicesFollowServerStateAndForwardServingAndForgetIntents() = runTest(dispatcher) {
        val data = FakeDevices()
        val model = DevicesViewModel(data)
        advanceUntilIdle()
        data.serverState.value = ServerState(true, 7342)
        advanceUntilIdle()
        assertTrue(model.server.value.running)
        model.setServing(false)
        model.forget("desktop")
        advanceUntilIdle()
        assertEquals(listOf("stop", "forget:desktop"), data.actions)
    }

    @Test fun invalidIdleInputDoesNotReachTheHost() = runTest(dispatcher) {
        val data = FakeDevices()
        val model = DevicesViewModel(data)
        model.setIdleMinutes("-1")
        model.applyIdleMinutes()
        advanceUntilIdle()
        assertEquals("Enter idle minutes as a whole number.", model.notice.value)
        assertTrue(data.actions.isEmpty())
    }

    private class FakeModels : ModelsData {
        override val models = MutableStateFlow<List<Model>>(emptyList())
        override val selectedModel = MutableStateFlow("base-q5_1")
        override val selectedCleanupModel = MutableStateFlow("s1-mini")
        override val download = MutableStateFlow(DownloadState())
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
        override fun cancelDownload() { actions += "cancel" }
    }

    private class FakeDownloads : DownloadControl {
        override val status = MutableStateFlow(DownloadStatus())
        val actions = mutableListOf<String>()
        override fun start(id: String) {
            actions += "start:$id"
            status.value = status.value.copy(failure = status.value.failure?.takeIf { it.modelId != id })
        }
        override fun cancel() { actions += "cancel" }
        override fun dismiss() { status.value = status.value.copy(failure = null) }
    }

    private class FakeSettings : SettingsData {
        override val cleanupEnabled = MutableStateFlow(false)
        override val hapticsEnabled = MutableStateFlow(true)
        override val systemAvailable = MutableStateFlow(false)
        override val keyboardPrefs = MutableStateFlow(KeyboardPrefs())
        override val dictationPrefs = MutableStateFlow(DictationPrefs())
        override val speechLanguages = MutableStateFlow(listOf(SpeechLanguage("en", "English"), SpeechLanguage("de", "German"), SpeechLanguage("hi", "Hindi")))
        var fail = false
        override suspend fun setCleanup(enabled: Boolean) {
            check(!fail) { "Storage full" }
            cleanupEnabled.value = enabled
        }
        override suspend fun setHaptics(enabled: Boolean) { setKeyboardPrefs(keyboardPrefs.value.copy(haptics = enabled)) }
        override suspend fun setKeyboardPrefs(prefs: KeyboardPrefs) {
            keyboardPrefs.value = prefs
            hapticsEnabled.value = prefs.haptics
        }
        override suspend fun setDictationPrefs(prefs: DictationPrefs) {
            check(!fail) { "Storage full" }
            dictationPrefs.value = prefs
        }
    }

    private class FakeDictionary : DictionaryData {
        override val words = MutableStateFlow<List<DictionaryEntry>>(emptyList())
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

    private class FakeDevices : DevicesData {
        override val pairedClients = MutableStateFlow(listOf(PairedDesktop("desktop", "Desktop desktop")))
        override val allowedRules = MutableStateFlow<List<HostUnloadRule>>(emptyList())
        override val unloadRule = MutableStateFlow<HostUnloadRule>(HostUnloadRule.KeepLoaded)
        override val serverState = MutableStateFlow(ServerState())
        val actions = mutableListOf<String>()
        override suspend fun initialize() = Unit
        override suspend fun refresh() = Unit
        var failure: String? = null
        var state: PairingState = PairingState.Closed
        override suspend fun pair(payload: String): String { actions += "pair:$payload"; return "Studio Mac" }
        override suspend fun pairCode(code: String, address: String): String {
            actions += "code:$code@$address"
            failure?.let { throw IllegalStateException(it) }
            return "Studio Mac"
        }
        override suspend fun openPairing() { actions += "open"; state = PairingState.Listening }
        override suspend fun closePairing() { actions += "close" }
        override suspend fun pairingState() = state
        override suspend fun answerPairing(number: String, approve: Boolean) { actions += "answer:$number:$approve" }
        override suspend fun forget(id: String) { actions += "forget:$id" }
        override suspend fun setUnloadRule(rule: HostUnloadRule) { unloadRule.value = rule }
        override fun startServing() { actions += "start" }
        override fun stopServing() { actions += "stop" }
    }
}
