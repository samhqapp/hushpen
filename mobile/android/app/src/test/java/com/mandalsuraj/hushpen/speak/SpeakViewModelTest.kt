package com.mandalsuraj.hushpen.speak

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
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
class SpeakViewModelTest {
    private val dispatcher = StandardTestDispatcher()

    @Before fun before() { Dispatchers.setMain(dispatcher) }
    @After fun after() { Dispatchers.resetMain() }

    private class FakeSpeak(var voice: Boolean = true) : SpeakData {
        val arrives = CompletableDeferred<Unit>()
        override suspend fun awaitVoice() = arrives.await()
        override val heard = MutableStateFlow(false)
        val spoken = mutableListOf<String>()
        var stops = 0
        var hold: CompletableDeferred<Unit>? = null
        var fail = false
        override suspend fun hasVoice() = voice
        override suspend fun speak(text: String) {
            check(!fail) { "The voice sent no audio in time." }
            spoken += text
            hold?.await()
        }
        override fun stop() { stops++ }
    }

    @Test fun theTextIsReadAtOnceAndAgainOnRequest() = runTest(dispatcher) {
        val data = FakeSpeak()
        val model = SpeakViewModel(data)
        model.open("  Hello there. ")
        advanceUntilIdle()
        assertEquals(listOf("Hello there."), data.spoken)
        assertFalse(model.state.value.speaking)
        model.speak()
        advanceUntilIdle()
        assertEquals(2, data.spoken.size)
    }

    @Test fun withoutAVoiceNothingIsReadAndTheSheetSaysSo() = runTest(dispatcher) {
        val data = FakeSpeak(voice = false)
        val model = SpeakViewModel(data)
        model.open("Hello.")
        advanceUntilIdle()
        assertTrue(data.spoken.isEmpty())
        assertFalse(model.state.value.hasVoice)
        assertFalse(model.state.value.loading)
    }

    @Test fun aVoiceThatArrivesReadsTheWaitingText() = runTest(dispatcher) {
        val data = FakeSpeak(voice = false)
        val model = SpeakViewModel(data)
        model.open("Hello.")
        advanceUntilIdle()
        assertFalse(model.state.value.speaking)
        data.arrives.complete(Unit)
        advanceUntilIdle()
        assertEquals(listOf("Hello."), data.spoken)
        assertTrue(model.state.value.hasVoice)
    }

    @Test fun aNewTextAndAStopEndTheOldOne() = runTest(dispatcher) {
        val data = FakeSpeak().apply { hold = CompletableDeferred() }
        val model = SpeakViewModel(data)
        model.open("First.")
        advanceUntilIdle()
        assertTrue(model.state.value.speaking)
        model.open("Second.")
        advanceUntilIdle()
        assertEquals(listOf("First.", "Second."), data.spoken)
        assertTrue(model.state.value.speaking)
        model.stop()
        advanceUntilIdle()
        assertEquals(2, data.stops)
        assertFalse(model.state.value.speaking)
    }

    @Test fun aFailureShowsAndTheNextTryClearsIt() = runTest(dispatcher) {
        val data = FakeSpeak().apply { fail = true }
        val model = SpeakViewModel(data)
        model.open("Hello.")
        advanceUntilIdle()
        assertEquals("The voice sent no audio in time.", model.state.value.notice)
        data.fail = false
        model.speak()
        advanceUntilIdle()
        assertEquals(null, model.state.value.notice)
    }

    @Test fun aLongTextIsCutAfterASentenceAndLosesNothing() {
        val text = "One two three. Four five six. Seven eight nine."
        assertEquals(listOf("One two three. Four five six.", "Seven eight nine."), SpeakViewModel.pieces(text, 32))
        assertEquals(listOf("aaaa", "bbbb"), SpeakViewModel.pieces("aaaa bbbb", 6))
        assertEquals(listOf("aaaaaa", "aaa"), SpeakViewModel.pieces("a".repeat(9), 6))
        assertEquals(emptyList<String>(), SpeakViewModel.pieces("  "))
        val faces = SpeakViewModel.pieces("\uD83D\uDE00".repeat(5), 5)
        assertEquals("\uD83D\uDE00".repeat(5), faces.joinToString(""))
        assertTrue(faces.none { it.first().isLowSurrogate() })
    }
}
