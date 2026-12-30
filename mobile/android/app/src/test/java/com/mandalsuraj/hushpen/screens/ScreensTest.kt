package com.mandalsuraj.hushpen.screens

import android.app.Application
import android.content.ClipboardManager
import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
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
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.NO_SPEECH_MODEL
import com.mandalsuraj.hushpen.SPEAKER_LABELS
import com.mandalsuraj.hushpen.SpeakerModel
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.core.VoiceModel
import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.data.StorageUsage
import com.mandalsuraj.hushpen.download.DownloadFailure
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.notes.FoundNote
import com.mandalsuraj.hushpen.notes.Note
import com.mandalsuraj.hushpen.notes.NoteEdit
import com.mandalsuraj.hushpen.notes.NoteKind
import com.mandalsuraj.hushpen.notes.NoteLine
import com.mandalsuraj.hushpen.notes.NoteProgress
import com.mandalsuraj.hushpen.notes.NoteState
import com.mandalsuraj.hushpen.notes.Notes
import com.mandalsuraj.hushpen.notes.Recording
import com.mandalsuraj.hushpen.ui.HushpenTheme
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import java.io.File
import java.io.FileOutputStream
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Notes on a screen without the models, the microphone and the database behind them. */
internal class FakeNotes : NotesData {
    override val all = MutableStateFlow<List<Note>?>(emptyList())
    override val handled = MutableStateFlow(emptySet<String>())
    override val recording = MutableStateFlow<Recording?>(null)
    override val progress = MutableStateFlow<NoteProgress?>(null)
    override val level = MutableStateFlow(.5f)
    override val silent = MutableStateFlow(false)
    override val labels = MutableStateFlow(SpeakerModel(ready = false, bytes = 108_664_384))
    val actions = mutableListOf<String>()
    var dictations = emptyList<HistoryItem>()
    var sound: File? = null
    override suspend fun resume() = Unit
    override suspend fun history() = dictations
    override suspend fun record(kind: NoteKind) { recording.value = Recording("new", kind, System.currentTimeMillis()) }
    override suspend fun pause() = recording.update { it?.copy(sinceMs = null, beforeMs = it.lengthMs(System.currentTimeMillis())) }
    override suspend fun unpause() = recording.update { it?.copy(sinceMs = System.currentTimeMillis()) }
    override suspend fun stop() {
        actions += "stop"
        recording.value = null
    }
    override suspend fun discard() {
        actions += "discard"
        recording.value = null
    }
    override suspend fun again(id: String) { actions += "again:$id" }
    override suspend fun edit(id: String, edit: NoteEdit) = all.update { notes -> notes?.map { if (it.id == id) edit.applyTo(it) else it } }
    override suspend fun name(id: String, speaker: Int, name: String) = all.update { notes -> notes?.map { if (it.id == id) it.copy(names = it.names + (speaker to name)) else it } }
    override suspend fun delete(ids: Collection<String>) = all.update { notes -> notes?.filter { it.id !in ids } }
    override suspend fun keep(found: FoundNote) {
        handled.update { it + found.id }
        all.update { it.orEmpty() + Note("kept", NoteKind.Found, found.title, found.text, found.createdMs) }
    }
    override suspend fun putAway(found: FoundNote) = handled.update { it + found.id }
    override fun audio(id: String) = sound
}

/** Home, the notes and the first launch on every kind of screen. The pictures go to `outputs/screens` of the build folder. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ScreensTest(private val room: String, private val qualifiers: String, private val dark: Boolean, private val fontScale: Float) {
    @get:Rule val compose = createComposeRule()

    private val now = System.currentTimeMillis()
    private val fake = FakeNotes()
    private val models = ScreenViewModelsTest.FakeModels().apply { models.value = listOf(model(ModelStatus.READY)) }
    private val downloads = ScreenViewModelsTest.FakeDownloads()
    private val settings = ScreenViewModelsTest.FakeSettings().apply { models.value = this@ScreensTest.models.models.value }
    private val asked = mutableListOf<String>()
    private var microphone = true
    private val actions = SetupActions(
        { asked += "microphone" }, { asked += "keyboard" }, { asked += "pick" }, { asked += "notice" },
        { start -> if (microphone) start() else asked += "microphone" },
    )
    private val notes by lazy { NotesViewModel(fake) }
    private val modelsPage by lazy { ModelsViewModel(models, downloads) }
    private val onboarding = OnboardingViewModel()

    private val meeting = Note(
        "m", NoteKind.Meeting, "Launch plan for the spring release", "Good morning. Shall we start?\n\nYes, the build is ready.", now - 3_600_000, 1_260_000,
        lines = listOf(
            NoteLine(0, 0, 6_000, "Good morning, everyone. Shall we start with the release?"),
            NoteLine(1, 6_200, 15_000, "Yes. The build is ready, and the store pages are waiting for the new pictures. I can send them on Thursday."),
            NoteLine(2, 15_300, 21_000, "Then we have a week for the translations."),
            NoteLine(0, 21_500, 26_000, "Good. Let us keep the date."),
        ),
        names = mapOf(1 to "Ana"),
    )
    private val voice = Note("v", NoteKind.Voice, "Buy lemons for the cake", "Buy lemons for the cake. The small ones from the market are better.", now - 90_000_000, 8_000)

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

    /** Scrolls as a person does: away from the bars at the top and the bottom. */
    private fun toMiddle(what: SemanticsMatcher): SemanticsNodeInteraction {
        val list = compose.onNode(hasScrollToNodeAction())
        // A page looks for its recording on another thread, which waitForIdle does not wait for.
        compose.waitUntil(what.description, 5_000) { runCatching { list.performScrollToNode(what) }.isSuccess }
        val node = compose.onNode(what)
        val low = node.fetchSemanticsNode().boundsInRoot.center.y - compose.onRoot().fetchSemanticsNode().size.height * .6f
        if (low > 0) list.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, low) }
        compose.waitForIdle()
        return node
    }

    private fun reach(tag: String) = compose.onNode(hasScrollToNodeAction()).performScrollToNode(hasTestTag(tag))

    private fun home() {
        fake.all.value = listOf(meeting, voice)
        val home = HomeViewModel(object : HomeData {
            override suspend fun activity() = (0..12).map { Activity(now - it * 86_400_000L, 120 + it * 30, 60_000) }
            override suspend fun recent() = listOf(HistoryItem("1", "I will be there at five.", "", now, 2_000, null, words = 6))
            override suspend fun storage() = StorageUsage(1_400_000_000, 1, 1, 1, 1)
        })
        home.refresh()
        notes.refresh()
        val quick = SettingsViewModel(settings)
        show { HomeScreen(onboarding, home, modelsPage, notes, quick, actions, { asked += it.name }, { asked += it.name }, { asked += it.id }) { asked += it.id } }
    }

    @Test fun homeStartsWithRecordingAndHasTheRingsFurtherDown() {
        onboarding.update(true, true, true)
        home()
        compose.onNodeWithTag("notes.voice").assertIsDisplayed()
        compose.onAllNodesWithTag("home.setup").assertCountEquals(0)
        checkLayout()
        picture("home")
        fun top(what: SemanticsMatcher) = compose.onNode(what).fetchSemanticsNode().positionInRoot.y
        val order = listOf(hasTestTag("notes.voice"), hasText("Recent"), hasTestTag("home.rings")).map(::top)
        assertEquals("Most used first.", order.sorted(), order)
        compose.onNodeWithContentDescription("Copy").performScrollTo().performClick()
        compose.waitForIdle()
        val clipboard = RuntimeEnvironment.getApplication().getSystemService(ClipboardManager::class.java)
        assertEquals("I will be there at five.", clipboard.primaryClip?.getItemAt(0)?.text?.toString())
        assertTrue("Copy does not open the dictation.", asked.isEmpty())
        compose.onNodeWithTag("home.rings").performScrollTo().performClick()
        compose.onNodeWithTag("note.m").performScrollTo().performClick()
        assertEquals(listOf("Stats", "m"), asked)
        compose.onNode(hasText("Live Text") and hasClickAction()).performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(false, settings.keyboardPrefs.value.livePreview)
        checkLayout()
        picture("home-quick")
    }

    @Test fun quickSettingsSayWhatIsMissingAndWhatIsOff() {
        onboarding.update(true, true, true)
        settings.models.update { it + Model("s1-mini", "S1-mini", ModelKind.CLEANUP, 500_000_000u, true, ModelStatus.MISSING) }
        settings.needsCleanupModel.value = true
        settings.remoteSpeech.value = true
        home()
        compose.onNodeWithText("Needs a cleanup model").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Off while a computer or a server does speech").performScrollTo().assertIsDisplayed()
        checkLayout()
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

    @Test fun homeOffersWhatWasFoundAndWhatIsMissing() {
        fake.dictations = listOf(HistoryItem("d", "Remind me to call the dentist tomorrow.", "", now, 2_000, null))
        onboarding.update(microphoneGranted = false, keyboardEnabled = true, keyboardSelected = false)
        home()
        compose.onNodeWithText("Switch to Hushpen").assertIsDisplayed()
        picture("home-setup")
        compose.onNodeWithText("1 dictation looks like a note.").performScrollTo().assertIsDisplayed()
        checkLayout()
    }

    @Test fun aFoundNoteIsKeptAndAnotherOneDismissed() {
        fake.all.value = listOf(meeting, voice)
        fake.dictations = listOf("Remind me to call the dentist tomorrow.", "I have an idea for a birthday cake with lemons").mapIndexed { index, text -> HistoryItem("d$index", text, "", now, 2_000, null) }
        notes.refresh()
        show { NotesScreen(notes, modelsPage, null, actions) { asked += it.id } }
        checkLayout()
        picture("notes")
        reach("found.d0")
        compose.onNodeWithTag("found.d0").assertIsDisplayed()
        toMiddle(hasText("Keep") and hasClickAction() and hasAnyAncestor(hasTestTag("found.d0"))).performClick()
        compose.waitForIdle()
        compose.onAllNodesWithTag("found.d0").assertCountEquals(0)
        toMiddle(hasText("Dismiss") and hasClickAction()).performClick()
        compose.waitForIdle()
        assertEquals(setOf("d0", "d1"), fake.handled.value)
        reach("note.kept")
        reach("note.m")
        compose.onNodeWithTag("note.m").performClick()
        assertEquals(listOf("m"), asked)
    }

    @Test fun anEmptyPageSaysWhatNotesAreFor() {
        show { NotesScreen(notes, modelsPage, null, actions) { } }
        checkLayout()
        picture("notes-empty")
        reach("notes.none")
        compose.onNodeWithTag("notes.none").assertIsDisplayed()
    }

    @Test fun recordingShowsItsTimeAndStops() {
        compose.mainClock.autoAdvance = false
        show { NotesScreen(notes, modelsPage, null, actions) { } }
        compose.onNodeWithTag("notes.meeting").performClick()
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithTag("notes.clock").assertIsDisplayed()
        compose.onNodeWithText("Recording Meeting").assertIsDisplayed()
        checkLayout()
        picture("notes-recording")
        compose.onNodeWithTag("notes.pause").performClick()
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("Meeting Paused").assertIsDisplayed()
        checkLayout()
        picture("notes-paused")
        compose.onNodeWithContentDescription("Resume Recording").performClick()
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("Recording Meeting").assertIsDisplayed()
        compose.onNodeWithTag("notes.stop").performClick()
        compose.mainClock.advanceTimeBy(500)
        assertEquals(listOf("stop"), fake.actions)
        compose.onNodeWithTag("notes.voice").assertIsDisplayed()
    }

    @Test fun withoutTheMicrophoneTheButtonsAskForIt() {
        microphone = false
        show { NotesScreen(notes, modelsPage, null, actions) { } }
        compose.onNodeWithTag("notes.voice").performClick()
        compose.waitForIdle()
        assertEquals(listOf("microphone"), asked)
        assertEquals(null, fake.recording.value)
    }

    @Test fun aMeetingNamesItsSpeakersAndAnotherNameShowsOnEveryLine() {
        fake.all.value = listOf(meeting)
        show { NoteScreen(notes, modelsPage, "m", actions, { asked += "models" }, { }) { asked += "deleted" } }
        compose.onNodeWithText("Ana").assertIsDisplayed()
        checkLayout()
        picture("meeting")
        compose.onAllNodes(hasText("Speaker 1") and hasClickAction())[0].performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("note.name").performTextInput("Tom")
        compose.onNodeWithContentDescription("Done").performClick()
        compose.waitForIdle()
        assertEquals("Tom", fake.all.value!!.single().nameOf(0))
        compose.onAllNodes(hasText("Speaker 1")).assertCountEquals(0)
    }

    @Test fun aMeetingWithoutLabelsOffersTheModelAndThenTheLabels() {
        val plain = meeting.copy(lines = emptyList(), names = emptyMap())
        fake.all.value = listOf(plain)
        fake.sound = File("meeting.wav")
        show { NoteScreen(notes, modelsPage, "m", actions, { asked += "models" }, { }) { } }
        toMiddle(hasText("Download Speaker Labels") and hasClickAction()).performClick()
        picture("meeting-no-labels")
        compose.waitForIdle()
        assertEquals(listOf("notice"), asked)
        assertEquals(listOf("start:$SPEAKER_LABELS"), downloads.actions)
        fake.labels.value = SpeakerModel(ready = true, bytes = 108_664_384)
        compose.waitForIdle()
        toMiddle(hasText("Label Speakers") and hasClickAction()).performClick()
        compose.waitForIdle()
        assertEquals(listOf("again:m"), fake.actions)
        checkLayout()
    }

    @Test fun aMeetingWhoseSpeakersWereNotLabeledShowsItsWordsAndTheReason() {
        fake.sound = File("meeting.wav")
        fake.labels.value = SpeakerModel(ready = true, bytes = 108_664_384)
        fake.all.value = listOf(meeting.copy(lines = emptyList(), names = emptyMap(), problem = Notes.NO_LABELS))
        show { NoteScreen(notes, modelsPage, "m", actions, { asked += "models" }, { }) { } }
        compose.onNodeWithText(Notes.NO_LABELS).assertIsDisplayed()
        checkLayout()
        picture("meeting-label-failure")
        toMiddle(hasTestTag("note.text")).assertIsDisplayed()
        toMiddle(hasText("Label Speakers") and hasClickAction()).performClick()
        compose.waitForIdle()
        assertEquals(listOf("again:m"), fake.actions)
    }

    @Test fun aNoteInWorkSaysHowFarItIsAndAFailedOneCanBeTriedAgain() {
        compose.mainClock.autoAdvance = false
        fake.sound = File("meeting.wav")
        fake.all.value = listOf(meeting.copy(state = NoteState.Waiting, text = "", lines = emptyList(), title = ""))
        fake.progress.value = NoteProgress("m", .42f, labeling = true)
        show { NoteScreen(notes, modelsPage, "m", actions, { asked += "models" }, { }) { } }
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("Labeling speakers 42%").assertIsDisplayed()
        checkLayout()
        fake.progress.value = null
        fake.all.update { notes -> notes!!.map { it.copy(state = NoteState.Failed, problem = "No speech model is on this phone.") } }
        compose.mainClock.advanceTimeBy(500)
        compose.onNodeWithText("No speech model is on this phone.").assertIsDisplayed()
        val again = hasText("Try Again") and hasClickAction()
        compose.waitUntil(again.description, 5_000) {
            compose.mainClock.advanceTimeBy(100)
            compose.onAllNodes(again).fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNode(again).performClick()
        compose.mainClock.advanceTimeBy(500)
        assertEquals(listOf("again:m"), fake.actions)
    }

    @Test fun aNoteWithoutASpeechModelLeadsToTheModels() {
        fake.sound = File("voice.wav")
        fake.all.value = listOf(voice.copy(state = NoteState.Failed, text = "", problem = NO_SPEECH_MODEL))
        show { NoteScreen(notes, modelsPage, "v", actions, { asked += "models" }, { }) { } }
        compose.onAllNodes(hasText(NO_SPEECH_MODEL, substring = true)).assertCountEquals(0)
        toMiddle(hasText("Download a Speech Model") and hasClickAction()).performClick()
        assertEquals(listOf("models"), asked)
        toMiddle(hasText("Try Again") and hasClickAction()).assertIsDisplayed()
        checkLayout()
        picture("note-no-model")
    }

    @Test fun clearingTheLastFieldAfterSyncExplainsWhyDoneIsDisabled() {
        fake.all.value = listOf(voice)
        show { NoteScreen(notes, modelsPage, "v", actions, { }, { }) { } }
        compose.onNodeWithContentDescription("Edit Note").performClick()
        compose.waitForIdle()
        fake.all.value = listOf(voice.copy(text = ""))
        compose.onNodeWithTag("note.editTitle").performTextReplacement("")
        compose.onNodeWithContentDescription("Done").assertIsNotEnabled()
        compose.onNodeWithText(NoteEdit.EMPTY).assertExists()
        compose.onNodeWithTag("note.editBody").performTextReplacement("Keep this")
        compose.onNodeWithContentDescription("Done").performClick()
        compose.waitForIdle()
        assertEquals("", fake.all.value!!.single().title)
        assertEquals("Keep this", fake.all.value!!.single().text)
    }

    @Test fun aNoteGetsAnotherTitle() {
        fake.all.value = listOf(voice)
        show { NoteScreen(notes, modelsPage, "v", actions, { }, { }) { } }
        picture("voice")
        fun title(type: SemanticsNodeInteraction.() -> Unit): String {
            compose.onNodeWithContentDescription("Edit Note").performClick()
            compose.waitForIdle()
            compose.onNodeWithTag("note.editTitle").type()
            compose.onNodeWithTag("note.editBody").performTextReplacement("Mix the batter.")
            compose.onNodeWithContentDescription("Done").performClick()
            compose.waitForIdle()
            return fake.all.value!!.single().title
        }
        assertEquals("Cake", title { performTextReplacement("Cake") })
        assertEquals("Mix the batter.", fake.all.value!!.single().text)
        assertEquals("The cursor stands behind the words.", "Cake recipe", title { performTextInput(" recipe") })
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
        downloads.status.value = DownloadStatus(modelId = "base-q5_1")
        models.download.value = DownloadState(modelId = "base-q5_1", done = 30_000_000u, total = 60_000_000u)
        compose.waitForIdle()
        compose.onNodeWithText("Speech model: Downloading 50%").assertIsDisplayed()
        checkLayout()
        picture("welcome-try")
        compose.onNodeWithTag("welcome.try").performTextInput("hello")
        compose.onNodeWithText("Get Started").performClick()
        assertEquals("done", asked.last())
    }

    @Test fun theOtherTinyAsrLanguagesOpenBelowTheRecommendedModel() {
        fun pack(id: String, name: String, recommended: Boolean = false) = Model(id, name, ModelKind.SPEECH, 33_500_000u, recommended, ModelStatus.MISSING)
        models.selectedModel.value = "tinyasr-en"
        models.models.value = listOf(pack("tinyasr-en", "TinyASR English", recommended = true), pack("tinyasr-fr", "TinyASR French"), model(ModelStatus.READY).copy(recommended = false))
        show { ModelsScreen(modelsPage, SettingsViewModel(settings), actions.beforeDownload) { } }
        compose.onNodeWithTag("models.tinyasr-fr").assertDoesNotExist()
        compose.onNodeWithTag("models.packs").performScrollTo().performClick()
        compose.waitForIdle()
        checkLayout()
        picture("models-packs")
        compose.onNodeWithTag("models.tinyasr-fr").performScrollTo().assertIsDisplayed()
        compose.onNodeWithContentDescription("Download TinyASR French").performClick()
        compose.waitForIdle()
        assertEquals(listOf("notice"), asked)
    }

    @Test fun aFailedModelDownloadSaysWhyAndEveryStepCanWait() {
        models.models.value = listOf(model(ModelStatus.MISSING))
        downloads.status.value = DownloadStatus(failure = DownloadFailure("base-q5_1", "detail=MODEL_NO_SPACE: There is not enough free space for this download."))
        show { WelcomeScreen(onboarding, modelsPage, actions) { asked += "done" } }
        repeat(2) {
            compose.onNodeWithText("Not Now").performClick()
            compose.waitForIdle()
        }
        compose.onNodeWithText("There is not enough free space for this download.").assertIsDisplayed()
        compose.onNodeWithText("Not Now").performClick()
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
        downloads.status.value = DownloadStatus(failure = DownloadFailure(neutts.id, "detail=MODEL_ACCESS_NEEDED: Hugging Face did not accept the token."))
        voicePage()
        compose.onNodeWithText("Hugging Face did not accept the token.").assertIsDisplayed()
        compose.onNodeWithText("Download with the Saved Token").performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(listOf("start:${neutts.id}"), downloads.actions)
        compose.onAllNodesWithTag("token.field").assertCountEquals(0)
    }

    @Test fun aVoiceDownloadSaysHowFarItIsAndThatItGoesOn() {
        downloads.status.value = DownloadStatus(modelId = phonon.id)
        models.download.value = DownloadState(phonon.id, 40_000_000u, 72_000_000u)
        voicePage()
        compose.onNodeWithText("Downloading 40 MB of 72 MB").assertIsDisplayed()
        compose.onNodeWithText(DOWNLOAD_NOTE).assertIsDisplayed()
        checkLayout()
        picture("voice-download")
        models.download.value = DownloadState(phonon.id, 72_000_000u, 72_000_000u, verifying = true)
        compose.waitForIdle()
        compose.onNodeWithText(CHECKING_FILE).assertIsDisplayed()
        downloads.status.value = DownloadStatus()
        models.download.value = DownloadState()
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
