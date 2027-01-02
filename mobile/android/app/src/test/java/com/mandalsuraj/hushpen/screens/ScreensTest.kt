package com.mandalsuraj.hushpen.screens

import android.app.Application
import android.content.ClipboardManager
import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHasNoClickAction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.core.LargeModel
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.core.VoiceModel
import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.data.StorageUsage
import com.mandalsuraj.hushpen.download.DownloadFailure
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.download.Attempt
import com.mandalsuraj.hushpen.ui.AppFrame
import com.mandalsuraj.hushpen.ui.HushpenTheme
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.MainButton
import com.mandalsuraj.hushpen.ui.TabItem
import com.mandalsuraj.hushpen.ui.WithActions
import java.io.File
import java.io.FileOutputStream
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Home, the voices and the first launch on every kind of screen. The pictures go to `outputs/screens` of the build folder. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ScreensTest(private val room: String, private val qualifiers: String, private val dark: Boolean, private val fontScale: Float) {
    @get:Rule val compose = createComposeRule()

    private val upright = room.startsWith("tablet") && "-port" in qualifiers
    private val now = System.currentTimeMillis()
    private val models = ScreenViewModelsTest.FakeModels().apply { models.value = listOf(model(ModelStatus.READY)) }
    private val downloads = ScreenViewModelsTest.FakeDownloads()
    private val settings = ScreenViewModelsTest.FakeSettings().apply { models.value = this@ScreensTest.models.models.value }
    private val asked = mutableListOf<String>()
    private val actions = SetupActions({ asked += "microphone" }, { asked += "keyboard" }, { asked += "pick" }, { asked += "notice" })
    private val modelsPage by lazy { ModelsViewModel(models, downloads) }
    private val onboarding = OnboardingViewModel()

    private fun model(status: ModelStatus) = Model("base-q5_1", "Whisper Base", ModelKind.SPEECH, 59_707_625u, true, status)

    private fun show(page: @Composable () -> Unit) {
        RuntimeEnvironment.setQualifiers(qualifiers)
        compose.setContent {
            HushpenTheme(dark) {
                val density = LocalDensity.current
                CompositionLocalProvider(LocalDensity provides Density(density.density, fontScale)) {
                    Box(Modifier.fillMaxSize().background(LocalIos.current.page)) { page() }
                }
            }
        }
        compose.waitForIdle()
    }

    /** An open menu is a [root] of its own, over the page. */
    private fun picture(name: String, root: SemanticsNodeInteraction = compose.onRoot()) {
        compose.mainClock.advanceTimeBy(1_000)
        val folder = File(System.getProperty("hushpen.screens") ?: return).apply { mkdirs() }
        // Not captureToImage: it waits for a frame of a real screen, and there is none.
        val view = (root.fetchSemanticsNode().root as ViewRootForTest).view
        val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        compose.runOnUiThread { view.draw(Canvas(bitmap)) }
        FileOutputStream(File(folder, "$name-$room.png")).use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    private fun all(node: SemanticsNode): List<SemanticsNode> = listOf(node) + node.children.flatMap(::all)

    /** Nothing sticks out at a side, no line of text is cut off without its dots, and every button is large enough for a finger. */
    private fun checkLayout() {
        val root = compose.onRoot(useUnmergedTree = true).fetchSemanticsNode()
        val width = root.size.width
        val least = with(compose.density) { MIN_TOUCH.toInt() * density }
        all(root).forEach { node ->
            val name = node.config.getOrNull(SemanticsProperties.Text) ?: node.config.getOrNull(SemanticsProperties.ContentDescription) ?: node.config.getOrNull(SemanticsProperties.TestTag)
            val box = node.boundsInRoot
            assertTrue("$name is at ${box.left} to ${box.right} on a screen of $width", box.isEmpty || box.left >= -1 && box.right <= width + 1)
            val lines = mutableListOf<TextLayoutResult>()
            node.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action?.invoke(lines)
            lines.map { it.multiParagraph }.forEach { text ->
                assertTrue("$name has more lines than it shows", !text.didExceedMaxLines || lines.first().layoutInput.overflow == TextOverflow.Ellipsis)
                // The letters are lower than their line.
                assertTrue("$name needs a height of ${text.height} and has ${node.size.height}", text.height * .9f <= node.size.height)
            }
            if (SemanticsActions.OnClick in node.config && SemanticsProperties.Disabled !in node.config && !box.isEmpty) {
                val touch = node.touchBoundsInRoot
                assertTrue("$name is ${touch.width} x ${touch.height}, a finger needs $least", touch.width >= least - 1 && (touch.height >= least - 1 || node.boundsInRoot.height < node.size.height))
            }
        }
    }

    /** The newest first, as the history gives them. */
    private fun dictations() = listOf(
        "I will be there at five. Can you bring the keys and the blue folder from my desk?" to 0L,
        "Send the invoice to the printer." to 1L,
        "Please move the review to Thursday morning, because the pictures for the store page will only be ready on Wednesday evening." to 2L,
        "Buy lemons for the cake." to 86_400_000L,
        "Good morning. The build is ready, and I will test it on the tablet after lunch." to 86_400_001L,
        "Three days ago." to 3 * 86_400_000L,
    ).mapIndexed { index, (text, ago) -> HistoryItem("${index + 1}", text, "", now - ago, 4_000, null, words = text.split(' ').size) }

    private fun home(recent: List<HistoryItem> = dictations()) {
        val home = HomeViewModel(object : HomeData {
            override suspend fun activity() = (0..12).map { Activity(now - it * 86_400_000L, 120 + it * 30, 60_000) }
            override suspend fun recent() = recent
            override suspend fun storage() = StorageUsage(1_400_000_000, 1, 1, 1, 1)
        })
        home.refresh()
        val quick = SettingsViewModel(settings)
        val tabs = Tab.entries.map { TabItem(it.root.title, it.icon, it == Tab.Home) { } }
        val page = @Composable { HomeScreen(onboarding, home, modelsPage, quick, actions, { asked += it.name }, { asked += it.name }) { asked += it.id } }
        // The frame tells the page that it is on a tablet.
        show { if (room.startsWith("tablet")) AppFrame(tabs, tabBar = true, page) else page() }
    }

    private fun openQuickSettings() {
        compose.onNodeWithContentDescription("Quick Settings").performClick()
        compose.waitForIdle()
    }

    @Test fun homeStartsAtTheNewestDictationWithItsCopyButton() {
        onboarding.update(true, true, true)
        home()
        compose.onNodeWithTag("home.copy").assertIsDisplayed()
        compose.onAllNodesWithTag("home.setup").assertCountEquals(0)
        checkLayout()
        picture("home")
        compose.onNodeWithTag("home.copy").performClick()
        compose.waitForIdle()
        val clipboard = RuntimeEnvironment.getApplication().getSystemService(ClipboardManager::class.java)
        assertEquals(dictations().first().text, clipboard.primaryClip?.getItemAt(0)?.text?.toString())
        assertTrue("Copy does not open the dictation.", asked.isEmpty())
        val list = compose.onNode(hasScrollToNodeAction())
        list.performScrollToNode(hasTestTag("home.entry.2"))
        fun top(id: Int) = compose.onNodeWithTag("home.entry.$id").fetchSemanticsNode().positionInRoot.y
        assertTrue("The newest is the last.", compose.onAllNodesWithTag("home.entry.1").fetchSemanticsNodes().isEmpty() || top(1) > top(2))
        list.performScrollToNode(hasTestTag("home.all"))
        compose.onAllNodesWithTag("home.entry.6").assertCountEquals(0)
        compose.onNodeWithTag("home.all").performClick()
        assertEquals(listOf("History"), asked)
    }

    @Test fun anUprightTabletHasTheNumbersOpenAndNothingToFold() {
        assumeTrue(upright)
        onboarding.update(true, true, true)
        home()
        compose.onNodeWithTag("home.rings").assertIsDisplayed()
        compose.onNodeWithTag("home.numbers").assertHasNoClickAction()
        assertTrue(SemanticsProperties.StateDescription !in compose.onNodeWithTag("home.numbers").fetchSemanticsNode().config)
        compose.onNodeWithTag("home.copy").assertIsDisplayed()
        compose.onNodeWithText("Open Stats").performClick()
        assertEquals(listOf("Stats"), asked)
    }

    @Test fun theNumbersOpenInPlaceAndTheNewestDictationKeepsItsPlace() {
        assumeTrue(!upright)
        onboarding.update(true, true, true)
        home()
        fun place() = compose.onNodeWithTag("home.copy").fetchSemanticsNode().positionInRoot.y
        val before = place()
        compose.onAllNodesWithTag("home.rings").assertCountEquals(0)
        compose.onNodeWithTag("home.numbers").performClick()
        compose.waitForIdle()
        checkLayout()
        picture("home-numbers")
        assertEquals(before, place(), 1f)
        compose.onNodeWithText("Open Stats").performScrollTo().performClick()
        assertEquals(listOf("Stats"), asked)
        compose.onNodeWithTag("home.numbers").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onAllNodesWithTag("home.rings").assertCountEquals(0)
    }

    @Test fun quickSettingsHaveTheTestFieldAndTheStorage() {
        onboarding.update(true, true, true)
        home()
        openQuickSettings()
        picture("home-quick", compose.onAllNodes(isRoot()).onLast())
        compose.onNode(hasText("Live Text") and hasClickAction()).performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(false, settings.keyboardPrefs.value.livePreview)
        compose.onNodeWithTag("home.try").performScrollTo().performTextInput("hello")
        compose.onNodeWithText("Clear").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onAllNodes(hasText("hello")).assertCountEquals(0)
        compose.onNode(hasText("Storage") and hasClickAction()).performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf("Storage"), asked)
    }

    @Test fun quickSettingsSayWhatIsMissingAndWhatIsOff() {
        onboarding.update(true, true, true)
        settings.models.update { it + Model("s1-mini", "S1-mini", ModelKind.CLEANUP, 500_000_000u, true, ModelStatus.MISSING) }
        settings.needsCleanupModel.value = true
        settings.remoteSpeech.value = true
        home()
        openQuickSettings()
        compose.onNodeWithText("Needs a cleanup model").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Off while a computer or a server does speech").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Download a Cleanup Model").performScrollTo().performClick()
        assertEquals(listOf("Models"), asked)
    }

    @Test fun anEmptyHistoryOffersTheKeyboard() {
        val none = object : HistoryData {
            override suspend fun history(query: String, limit: Int, offset: Int) = emptyList<HistoryItem>()
            override suspend fun item(id: String) = null
            override suspend fun deleteHistory(ids: List<String>) = Unit
            override suspend fun exportHistory(format: String) = error("Nothing to export")
        }
        val history = HistoryViewModel(none).apply { refresh() }
        show { HistoryScreen(history, null, "Turn On the Keyboard" to actions.turnOnKeyboard) { } }
        checkLayout()
        picture("history-empty")
        compose.onNodeWithText("Turn On the Keyboard").performClick()
        assertEquals(listOf("keyboard"), asked)
    }

    @Test fun homeSaysWhatSetupIsMissing() {
        onboarding.update(microphoneGranted = false, keyboardEnabled = true, keyboardSelected = false)
        home()
        checkLayout()
        picture("home-setup")
        compose.onNodeWithText("Switch to Hushpen").performScrollTo().performClick()
        compose.onNodeWithText("Allow").performScrollTo().performClick()
        assertEquals(listOf("pick", "microphone"), asked)
    }

    @Test fun homeWithoutDictationsSaysWhereTheyWillBe() {
        onboarding.update(true, true, true)
        home(emptyList())
        checkLayout()
        picture("home-empty")
        compose.onNodeWithText("Dictations you make with the Hushpen keyboard appear here.", substring = true).assertIsDisplayed()
        compose.onAllNodesWithTag("home.all").assertCountEquals(0)
    }

    @Test fun theFirstLaunchTakesOneStepAtATimeAndEndsWithTheFirstWords() {
        models.models.value = listOf(model(ModelStatus.MISSING))
        show { WelcomeScreen(onboarding, modelsPage, actions) { asked += "done" } }
        fun next() {
            compose.waitForIdle()
            checkLayout()
            compose.onNodeWithTag("welcome.action").performClick()
        }
        compose.waitForIdle()
        picture("welcome")
        next()
        onboarding.update(true, false, false)
        next()
        onboarding.update(true, true, false)
        next()
        onboarding.update(true, true, true)
        next()
        assertEquals(listOf("microphone", "keyboard", "pick", "notice"), asked)
        assertEquals(listOf("start:base-q5_1"), downloads.actions)
        downloads.status.value = DownloadStatus(mapOf("base-q5_1" to Attempt.Running))
        models.download.value = mapOf("base-q5_1" to DownloadState(modelId = "base-q5_1", done = 30_000_000u, total = 60_000_000u))
        compose.waitForIdle()
        compose.onNodeWithText("Speech model: Downloading 50%").assertIsDisplayed()
        checkLayout()
        picture("welcome-try")
        compose.onNodeWithTag("welcome.try").performTextInput("hello")
        compose.onNodeWithText("Get Started").performClick()
        assertEquals("done", asked.last())
    }

    @Test fun theWholeSetupCanBeSkippedFromEveryStep() {
        models.models.value = listOf(model(ModelStatus.MISSING))
        show { WelcomeScreen(onboarding, modelsPage, actions) { asked += "done" } }
        val steps = listOf("microphone", "turn-on", "switch", "model", "try")
        val states = listOf(OnboardingState(), OnboardingState(true), OnboardingState(true, true), OnboardingState(true, true, true))
        steps.forEachIndexed { step, name ->
            states.getOrNull(step)?.let { onboarding.update(it.microphoneGranted, it.keyboardEnabled, it.keyboardSelected) } ?: compose.onNodeWithText("Skip").performClick()
            compose.waitForIdle()
            checkLayout()
            picture("welcome-${step + 1}-$name")
            compose.onNodeWithTag("welcome.skipAll").performClick()
        }
        assertEquals(List(steps.size) { "done" }, asked)
    }

    private fun pack(id: String, name: String, status: ModelStatus = ModelStatus.MISSING) = Model(id, name, ModelKind.SPEECH, 33_500_000u, id == "tinyasr-en", status)

    @Test fun theOtherLanguagePacksOpenInASheet() {
        models.selectedModel.value = "tinyasr-en"
        models.models.value = listOf(pack("tinyasr-en", "TinyASR English"), pack("tinyasr-fr", "TinyASR French"), pack("tinyasr-hi", "TinyASR Hindi", ModelStatus.READY), model(ModelStatus.READY).copy(recommended = false))
        val settingsPage = SettingsViewModel(settings)
        show { ModelsScreen(modelsPage, settingsPage, actions.beforeDownload) { } }
        checkLayout()
        picture("models")
        compose.onNodeWithTag("packs.tinyasr-fr").assertDoesNotExist()
        compose.onNodeWithTag("models.packs").performScrollTo().performClick()
        compose.mainClock.advanceTimeBy(1_000)
        compose.waitForIdle()
        picture("models-packs", compose.onNodeWithTag("packs.tinyasr-fr"))
        compose.onNodeWithText("Hindi, Marathi, Urdu").assertExists()
        compose.onNodeWithContentDescription("Delete TinyASR Hindi").assertExists()
        compose.onNodeWithContentDescription("Use TinyASR Hindi").performClick()
        compose.onNodeWithTag("packs.tinyasr-fr").assertExists()
        compose.onNodeWithContentDescription("Download TinyASR French").performClick()
        compose.waitForIdle()
        assertEquals(listOf("notice"), asked)
        assertEquals("tinyasr-hi", models.selectedModel.value)
    }

    @Test fun selectAnotherPackWhileThreeDownloadAndOneWaits() {
        models.selectedModel.value = "base-q5_1"
        val running = listOf("tinyasr-en", "tinyasr-fr", "tinyasr-es")
        models.models.value = listOf(
            model(ModelStatus.READY),
            pack("tinyasr-hi", "TinyASR Hindi", ModelStatus.READY),
            pack("tinyasr-en", "TinyASR English"),
            pack("tinyasr-fr", "TinyASR French"),
            pack("tinyasr-es", "TinyASR Spanish"),
            pack("tinyasr-it", "TinyASR Italian"),
        )
        models.download.value = running.mapIndexed { index, id ->
            id to DownloadState(id, (index + 1).toULong() * 1_000_000uL, 33_500_000u)
        }.toMap() + ("tinyasr-it" to DownloadState("tinyasr-it", queued = true))
        downloads.status.value = DownloadStatus(models.download.value.keys.associateWith { Attempt.Running })
        val settingsPage = SettingsViewModel(settings)
        show { ModelsScreen(modelsPage, settingsPage, actions.beforeDownload) { } }
        compose.onNodeWithTag("models.packs").performScrollTo().performClick()
        compose.mainClock.advanceTimeBy(1_000)
        compose.onNodeWithContentDescription("Use TinyASR Hindi").performClick()
        compose.waitForIdle()
        assertEquals("tinyasr-hi", models.selectedModel.value)
        val list = compose.onAllNodes(hasScrollToIndexAction()).onLast()
        for (mb in 1..3) list.performScrollToNode(hasText("Downloading $mb MB of 34 MB"))
        list.performScrollToNode(hasText("Queued"))
    }

    @Test fun aPackThatDownloadsShowsOnThePageAndAModelThatIsTooLargeSaysWhatItNeeds() {
        models.models.value = listOf(pack("tinyasr-en", "TinyASR English", ModelStatus.READY), pack("tinyasr-fr", "TinyASR French"))
        models.selectedModel.value = "tinyasr-en"
        models.tooLarge.value = listOf(LargeModel("unified", "Nemotron Unified", ModelKind.SPEECH, 1_300_000_000u, "Runs on this computer", 8u.toUByte()))
        models.download.value = mapOf("tinyasr-fr" to DownloadState("tinyasr-fr", 12_000_000u, 33_500_000u))
        downloads.status.value = DownloadStatus(mapOf("tinyasr-fr" to Attempt.Running))
        val settingsPage = SettingsViewModel(settings)
        show { ModelsScreen(modelsPage, settingsPage, actions.beforeDownload) { } }
        compose.onNodeWithText("French: Downloading 12 MB of 34 MB").assertExists()
        compose.onNodeWithText("GB of memory", substring = true).performScrollTo()
        compose.onNodeWithContentDescription("Download Nemotron Unified").assertDoesNotExist()
        checkLayout()
        picture("models-download")
    }

    @Test fun aFailedModelDownloadSaysWhyAndEveryStepCanWait() {
        models.models.value = listOf(model(ModelStatus.MISSING))
        downloads.status.value = DownloadStatus().failed(DownloadFailure("base-q5_1", "detail=MODEL_NO_SPACE: There is not enough free space for this download."))
        show { WelcomeScreen(onboarding, modelsPage, actions) { asked += "done" } }
        repeat(2) {
            compose.onNodeWithText("Skip").performClick()
            compose.waitForIdle()
        }
        compose.onNodeWithText("There is not enough free space for this download.").assertIsDisplayed()
        compose.onNodeWithText("Skip").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Skip").performClick()
        assertEquals(listOf("done"), asked)
    }

    private val phonon = VoiceModel("phonon-31m-en-q8", "Phonon 31M", "", 72_000_000u, ready = false, gated = false, sourcePage = "")
    private val neutts = VoiceModel("neutts-mini-1-q8_0", "NeuTTS Mini 1", "", 79_000_000u, ready = false, gated = true, sourcePage = "https://huggingface.co/neuphonic/neutts-mini-1")
    private val token = mutableStateOf("")
    private val chosen = mutableStateOf("Easton (American, male)")
    private val sample = mutableStateOf("This is a test of the voice.")

    /** The parts of the Read Aloud page that need no voice model behind them. */
    private fun voicePage() = show {
        val status = downloads.status.collectAsStateWithLifecycle()
        val download = models.download.collectAsStateWithLifecycle()
        val saved = remember { derivedStateOf { token.value.isNotEmpty() } }
        val loads = remember { VoiceDownloads(downloads, status, download, saved, { token.value = it }, actions.beforeDownload) }
        ListScreen("Read Aloud", { asked += "back" }) {
            ListGroup("Voice Model", if (loads.status.busy) DOWNLOAD_NOTE else null) { listOf(phonon, neutts).forEach { voiceModel(it, loads) } }
            ListGroup("Try It") { field("Text to read", sample.value, { sample.value = it }, grows = true, showLabel = false, modifier = Modifier.testTag("voice.sample")) }
            ListGroup { menu("Voice", listOf("Easton (American, male)", "Juniper (American, female)", "Elodie-Rose (British, female)"), chosen.value, { it }) { chosen.value = it } }
        }
        TokenSheet(loads, listOf(phonon, neutts))
    }

    private fun linesOf(text: String): Int {
        val found = mutableListOf<TextLayoutResult>()
        compose.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action?.invoke(found)
        return found.single().lineCount
    }

    @Test fun aGatedVoiceAsksForATokenFirst() {
        voicePage()
        checkLayout()
        compose.onNodeWithContentDescription("Download NeuTTS Mini 1").performClick()
        compose.waitForIdle()
        assertEquals("No download without a token.", emptyList<String>(), downloads.actions)
        compose.onNodeWithTag("token.field").performScrollTo().performTextInput("hf_test")
        compose.onNodeWithText("Save and Download").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals("hf_test", token.value)
        assertEquals(listOf("start:${neutts.id}"), downloads.actions)
        compose.onAllNodesWithTag("token.field").assertCountEquals(0)
        assertEquals(listOf("notice"), asked)
    }

    @Test fun aRefusedTokenOpensTheStepsAgainWithTheReason() {
        token.value = "hf_old"
        downloads.status.value = DownloadStatus().failed(DownloadFailure(neutts.id, "detail=MODEL_ACCESS_NEEDED: Hugging Face did not accept the token."))
        voicePage()
        compose.onNodeWithText("Hugging Face did not accept the token.").assertIsDisplayed()
        compose.onNodeWithText("Download with the Saved Token").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf("start:${neutts.id}"), downloads.actions)
        compose.onAllNodesWithTag("token.field").assertCountEquals(0)
    }

    @Test fun aVoiceDownloadSaysHowFarItIsAndThatItGoesOn() {
        downloads.status.value = DownloadStatus(mapOf(phonon.id to Attempt.Running))
        models.download.value = mapOf(phonon.id to DownloadState(phonon.id, 40_000_000u, 72_000_000u))
        voicePage()
        compose.onNodeWithText("Downloading 40 MB of 72 MB").assertIsDisplayed()
        compose.onNodeWithText(DOWNLOAD_NOTE).assertIsDisplayed()
        checkLayout()
        picture("voice-download")
        models.download.value = mapOf(phonon.id to DownloadState(phonon.id, 72_000_000u, 72_000_000u, verifying = true))
        compose.waitForIdle()
        compose.onNodeWithText(CHECKING_FILE).assertIsDisplayed()
        downloads.status.value = DownloadStatus()
        models.download.value = emptyMap()
        compose.waitForIdle()
        compose.onNodeWithText(DOWNLOAD_NOTE).assertDoesNotExist()
    }

    /** Twice as large text on a small phone may take a second line. It is never cut off. */
    @Test fun theSampleAndEveryVoiceNameTakeOneLine() {
        voicePage()
        fun check(text: String) = assertTrue("$text has ${linesOf(text)} lines", linesOf(text) == 1 || fontScale > 1f)
        listOf(sample.value, phonon.name, neutts.name, chosen.value).forEach(::check)
        val field = compose.onNodeWithTag("voice.sample")
        val low = field.fetchSemanticsNode().size.height
        sample.value = "A longer text shows in full. ".repeat(12)
        compose.waitForIdle()
        assertTrue(field.fetchSemanticsNode().size.height > low * 2)
        sample.value = "Short."
        compose.onNode(hasText("Voice") and hasClickAction()).performScrollTo().performClick()
        compose.waitForIdle()
        picture("voice-menu", compose.onAllNodes(isRoot()).onLast())
        listOf("Juniper (American, female)", "Elodie-Rose (British, female)").forEach(::check)
    }

    @Test fun aMenuWithAVeryLongLineStaysOnTheScreen() {
        val long = "A model from a computer with a name that is far too long for one line of a menu, on any phone and on any tablet that there is, in every direction"
        show { ListScreen("Models", {}) { ListGroup { menu("Model", listOf("Short", long), "Short", { it }) { } } } }
        compose.onNode(hasText("Model") and hasClickAction()).performScrollTo().performClick()
        compose.waitForIdle()
        val screen = compose.onAllNodes(isRoot()).onLast().getBoundsInRoot()
        val line = compose.onNode(hasText(long) and hasClickAction()).getBoundsInRoot()
        assertTrue("$line in $screen", line.left >= 7.5.dp && line.right <= screen.right - 7.5.dp)
        picture("long-menu", compose.onAllNodes(isRoot()).onLast())
    }

    @Test fun besideAListTheTabsStayUnderTheButtonsOfAPage() {
        val tabs = Tab.entries.map { TabItem(it.root.title, it.icon, it == Tab.History) { } }
        show { AppFrame(tabs, tabBar = false) { WithActions(true, { MainButton("Copy", Modifier.testTag("copy")) { } }) { ListScreen("Dictation", {}) { } } } }
        // A phone goes back from the page, and its tabs give the buttons their place.
        compose.onAllNodesWithText("Stats").assertCountEquals(if (room.startsWith("tablet")) 1 else 0)
        if (room.startsWith("tablet")) assertTrue(compose.onNodeWithTag("copy").getBoundsInRoot().bottom < compose.onNodeWithText("Stats").getBoundsInRoot().top)
        picture("actions")
    }

    @Test fun aNarrowPhoneShowsAllFourTabNamesInFull() {
        val chosen = mutableStateOf(Tab.Home)
        show {
            Box(Modifier.width(320.dp)) {
                AppFrame(Tab.entries.map { TabItem(it.root.title, it.icon, it == chosen.value) { } }, tabBar = true) { }
            }
        }
        // The name of the chosen tab is bolder, so it is wider.
        for (tab in Tab.entries) {
            chosen.value = tab
            compose.waitForIdle()
            checkLayout()
            for (name in Tab.entries.map { it.root.title }) assertEquals(name, 1, linesOf(name))
        }
        picture("tabs-narrow")
    }

    companion object {
        private const val MIN_TOUCH = 44f

        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun rooms(): List<Array<Any>> = listOf(
            arrayOf("phone-light", "w411dp-h923dp-port-420dpi", false, 1f),
            arrayOf("phone-dark", "w411dp-h923dp-port-night-420dpi", true, 1f),
            arrayOf("phone-small-large-text", "w360dp-h640dp-port-320dpi", false, 2f),
            arrayOf("phone-narrow", "w320dp-h640dp-port-320dpi", false, 1f),
            arrayOf("tablet-light", "sw800dp-w1316dp-h823dp-land-240dpi", false, 1f),
            arrayOf("tablet-dark", "sw800dp-w823dp-h1316dp-port-night-240dpi", true, 1f),
        )
    }
}
