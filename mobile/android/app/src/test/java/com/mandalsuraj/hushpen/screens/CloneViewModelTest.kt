package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.mandalsuraj.hushpen.Cloning
import com.mandalsuraj.hushpen.core.ClonedVoice
import com.mandalsuraj.hushpen.core.NewVoice
import com.mandalsuraj.hushpen.core.VoiceChoice
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** The making of a voice without the microphone and the models behind it. */
internal class FakeClone : CloneData {
    override val cloning = MutableStateFlow<Cloning?>(Cloning(emptyList(), emptyList(), emptyList()))
    override val level = MutableStateFlow(.5f)
    override val silent = MutableStateFlow(false)
    override val heard = MutableStateFlow(false)
    override val likelyLanguages = listOf("auto", "de", "en")
    val actions = mutableListOf<String>()
    var spoken: String? = "The words."
    var listensMs = 0L
    var clipProblem: String? = null
    var makeProblem: String? = null
    var warning: String? = null
    var failMicrophone: () -> Unit = { }
    override suspend fun load() = listOf(VoiceChoice("en", "English"), VoiceChoice("de", "German"))
    override suspend fun startRecording(onEnd: () -> Unit) {
        actions += "start"
        failMicrophone = onEnd
    }
    override suspend fun stopRecording() { actions += "stop" }
    override suspend fun clip(uri: String?): CloneClip {
        actions += "clip:$uri"
        clipProblem?.let { error(it) }
        return CloneClip(File("clip.wav"), 6_000, cut = false)
    }
    override suspend fun words(): String {
        val words = spoken
        delay(listensMs)
        return words ?: error("Download a speech model first.")
    }
    override suspend fun make(name: String, words: String, language: String): NewVoice {
        actions += "make:$name:$words:$language"
        makeProblem?.let { error(it) }
        return NewVoice(ClonedVoice("own-1", name, "German", "clip.wav", 6_000u), warning)
    }
    override suspend fun speak(text: String) { actions += "speak:$text" }
    override fun stopSpeaking() { actions += "quiet" }
    override fun close() { actions += "close" }
}

@OptIn(ExperimentalCoroutinesApi::class)
class CloneViewModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val data = FakeClone()

    @Before fun before() { Dispatchers.setMain(dispatcher) }
    @After fun after() { Dispatchers.resetMain() }

    @Test fun theLanguageIsTheLikelyOneThatAVoiceCanHave() = runTest(dispatcher) {
        val model = CloneViewModel(data)
        advanceUntilIdle()
        assertEquals("de", model.state.value.language)
    }

    @Test fun aRecordingEndsByItselfAndFillsInItsWords() = runTest(dispatcher) {
        val model = CloneViewModel(data, now = { 7 })
        advanceUntilIdle()
        model.record()
        runCurrent()
        assertEquals(7L, model.state.value.recording?.startedMs)
        advanceTimeBy(CloneViewModel.LONGEST_MS - 1)
        assertNotNull(model.state.value.recording)
        advanceUntilIdle()
        assertEquals(listOf("start", "stop", "clip:null"), data.actions)
        assertNull(model.state.value.recording)
        assertEquals("The words.", model.state.value.words)
        assertEquals("Enter a name", model.state.value.todo)
    }

    @Test fun stopUsesTheRecordingAndDiscardDoesNot() = runTest(dispatcher) {
        val model = CloneViewModel(data)
        advanceUntilIdle()
        model.record()
        runCurrent()
        model.discard()
        runCurrent()
        assertEquals(listOf("start", "stop"), data.actions)
        assertNull(model.state.value.clip)
        model.record()
        runCurrent()
        model.stopRecording()
        runCurrent()
        assertNotNull(model.state.value.clip)
    }

    @Test fun aMicrophoneThatFailsEndsTheRecording() = runTest(dispatcher) {
        val model = CloneViewModel(data)
        advanceUntilIdle()
        model.record()
        runCurrent()
        data.failMicrophone()
        runCurrent()
        assertNull(model.state.value.recording)
        assertTrue("stop" in data.actions)
    }

    @Test fun aFailedClipKeepsTheEarlierOneAndWhatWasEntered() = runTest(dispatcher) {
        val model = CloneViewModel(data)
        model.setName("Ana")
        advanceUntilIdle()
        model.choose("content://one")
        advanceUntilIdle()
        val before = model.state.value
        data.clipProblem = "The recording is too short."
        model.choose("content://two")
        advanceUntilIdle()
        assertEquals(before.copy(notice = "The recording is too short."), model.state.value)
    }

    @Test fun typedWordsStayAndFilledInWordsFollowTheRecording() = runTest(dispatcher) {
        val model = CloneViewModel(data)
        advanceUntilIdle()
        model.choose("one")
        advanceUntilIdle()
        data.spoken = "Other words."
        model.choose("two")
        advanceUntilIdle()
        assertEquals("Other words.", model.state.value.words)
        model.setWords("Typed.")
        data.spoken = "Heard."
        model.choose("three")
        advanceUntilIdle()
        assertEquals("Typed.", model.state.value.words)
    }

    @Test fun theWordsOfAnEarlierRecordingComeTooLate() = runTest(dispatcher) {
        val model = CloneViewModel(data)
        advanceUntilIdle()
        data.listensMs = 5_000
        model.choose("one")
        runCurrent()
        data.spoken = "Other words."
        data.listensMs = 1_000
        model.choose("two")
        advanceUntilIdle()
        assertEquals("Other words.", model.state.value.words)
        assertEquals(false, model.state.value.listening)
    }

    @Test fun withoutASpeechModelThePersonTypesTheWords() = runTest(dispatcher) {
        data.spoken = null
        val model = CloneViewModel(data)
        advanceUntilIdle()
        model.choose("one")
        advanceUntilIdle()
        assertNull(model.state.value.notice)
        assertEquals("Enter the words in the recording", model.state.value.todo)
    }

    @Test fun aVoiceIsMadeAfterAFailureWithoutEnteringAnythingAgain() = runTest(dispatcher) {
        val model = CloneViewModel(data)
        advanceUntilIdle()
        model.create()
        advanceUntilIdle()
        assertEquals("Nothing is made without a recording.", emptyList<String>(), data.actions)
        model.choose("one")
        advanceUntilIdle()
        model.setName("Ana")
        data.makeProblem = "You already have a voice with this name."
        val before = model.state.value
        model.create()
        advanceUntilIdle()
        assertEquals(before.copy(notice = data.makeProblem), model.state.value)
        data.makeProblem = null
        data.warning = "The recording is quiet."
        model.create()
        advanceUntilIdle()
        assertEquals("make:Ana:The words.:de", data.actions.last())
        assertEquals("own-1", model.state.value.made?.voice?.id)
        assertEquals("The recording is quiet.", model.state.value.made?.warning)
        assertNull(model.state.value.notice)
        model.preview()
        advanceUntilIdle()
        assertEquals("speak:The words.", data.actions.last())
        assertEquals(false, model.state.value.speaking)
    }

    @Test fun theEndOfThePageEndsTheRecordingAndItsFiles() = runTest(dispatcher) {
        val store = ViewModelStore()
        val model = ViewModelProvider(store, viewModelFactory { initializer { CloneViewModel(data) } })[CloneViewModel::class.java]
        advanceUntilIdle()
        model.record()
        runCurrent()
        store.clear()
        advanceUntilIdle()
        assertEquals(listOf("start", "close"), data.actions)
    }
}
