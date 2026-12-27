package com.mandalsuraj.hushpen.ime

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class VoiceWarmerTest {
    private val base = SpeechSource("base")
    private var voice = Voice.Cold
    private var note = ""
    private var loaded: String? = "base"
    private val loads = mutableListOf<CompletableDeferred<SpeechRoute>>()

    private fun TestScope.warmer(settle: suspend () -> Unit = {}) = VoiceWarmer(
        this,
        settle,
        loaded = { loaded },
        load = {
            val load = CompletableDeferred<SpeechRoute>().also(loads::add)
            withContext(NonCancellable) { load.await() }
        },
        publish = { next, text ->
            voice = next
            note = text
        },
    )

    @Test fun slowLoadTurnsReadyOnlyWhenItFinishes() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        runCurrent()
        assertEquals(Voice.Loading, voice)
        warmer.warm(base, null)
        runCurrent()
        assertEquals(1, loads.size)
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
        warmer.warm(base, null)
        runCurrent()
        assertEquals(1, loads.size)
    }

    @Test fun evenACachedModelWaitsForTheEngineCheck() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        assertEquals(Voice.Loading, voice)
        advanceTimeBy(100)
        assertEquals(1, loads.size)
        loads[0].complete(SpeechRoute.Local("base"))
        advanceTimeBy(1000)
        assertEquals(Voice.Ready, voice)
    }

    @Test fun aModelThatLeftTheMemoryShowsThatItLoads() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        advanceTimeBy(1000)
        assertEquals(Voice.Loading, voice)
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
        // Closed while it still looks: nothing changes the mark of a closed keyboard.
        warmer.clear()
        warmer.warm(base, null)
        runCurrent()
        warmer.clear()
        advanceTimeBy(1000)
        assertEquals(Voice.Cold, voice)
        loads[1].complete(SpeechRoute.Local("base"))
    }

    @Test fun aCheckThatFailsShowsItsReason() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        runCurrent()
        loaded = null
        warmer.engineChanged()
        loads[0].completeExceptionally(IllegalStateException("No model"))
        runCurrent()
        assertEquals(Voice.Unavailable, voice)
        assertEquals("No model", note)
    }

    @Test fun failureShowsItsReasonAndTheNextOpenRetries() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        runCurrent()
        loads[0].completeExceptionally(IllegalStateException("No model"))
        runCurrent()
        assertEquals(Voice.Unavailable, voice)
        assertEquals("No model", note)
        warmer.warm(base, null)
        runCurrent()
        loads[1].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
        assertEquals("", note)
    }

    @Test fun aClosedKeyboardIgnoresTheOldLoad() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        runCurrent()
        warmer.clear()
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Cold, voice)
    }

    @Test fun anOldLoadOfTheSameModelNeverAnswersForAReopenedKeyboard() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        runCurrent()
        warmer.clear()
        warmer.warm(base, null)
        warmer.engineChanged()
        runCurrent()
        assertEquals(Voice.Loading, voice)
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        warmer.engineChanged()
        assertEquals(Voice.Loading, voice)
        assertEquals(2, loads.size)
        loads[1].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
    }

    @Test fun anOldLoadNeverAnswersForANewModel() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        runCurrent()
        warmer.warm(SpeechSource("small"), null)
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Loading, voice)
        assertEquals(2, loads.size)
        loaded = "small"
        loads[1].complete(SpeechRoute.Local("small"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
    }

    @Test fun blockedInputNeverLoads() = runTest {
        val warmer = warmer()
        warmer.warm(base, "Off here")
        runCurrent()
        assertEquals(Voice.Unavailable, voice)
        assertEquals("Off here", note)
        assertEquals(0, loads.size)
    }

    @Test fun configuringRemoteSpeechDoesNotConfirmAnyModelIsLoaded() = runTest {
        val warmer = warmer()
        warmer.warm(base.copy(desktop = "desk"), null)
        runCurrent()
        assertEquals(Voice.Remote, voice)
        assertEquals(0, loads.size)
        warmer.engineChanged()
        assertEquals(Voice.Remote, voice)
        warmer.warm(base, null)
        runCurrent()
        assertEquals(Voice.Loading, voice)
        assertEquals(1, loads.size)
        loads[0].complete(SpeechRoute.Local("base"))
    }

    @Test fun unloadingClearsReadyAndWarmingAgainWaitsForTheRelease() = runTest {
        var release = CompletableDeferred(Unit)
        val warmer = warmer { release.await() }
        warmer.warm(base, null)
        runCurrent()
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
        loaded = null
        warmer.engineChanged()
        assertEquals(Voice.Cold, voice)
        release = CompletableDeferred()
        warmer.warm(base, null)
        runCurrent()
        assertEquals(1, loads.size)
        release.complete(Unit)
        runCurrent()
        assertEquals(2, loads.size)
        loaded = "base"
        loads[1].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
    }

    @Test fun micFollowsDownloadWarmUpUnloadAndExternalReload() = runTest {
        val warmer = warmer()
        fun check(expected: Voice) {
            assertEquals(expected, voice)
            for (style in listOf(KeyboardStyle.Light, KeyboardStyle.Dark)) {
                val state = KeyboardState(voice = voice)
                val ready = voice == Voice.Ready
                assertEquals(if (ready) style.tint else style.waiting, voiceLook(state, style).ink)
                val recording = state.copy(phase = "listening")
                assertEquals(if (ready) style.action else style.waiting, voiceLook(recording, style).fill(recording, style, style.key))
            }
        }
        check(Voice.Cold)
        warmer.warm(base.copy(installed = false), null)
        check(Voice.Unavailable)
        warmer.warm(base.copy(downloading = true), null)
        check(Voice.Downloading)
        warmer.warm(base, null)
        runCurrent()
        check(Voice.Loading)
        loads.single().complete(SpeechRoute.Local("base"))
        runCurrent()
        check(Voice.Ready)
        loaded = null
        warmer.engineChanged()
        check(Voice.Cold)
        loaded = "other"
        warmer.engineChanged()
        check(Voice.Cold)
        loaded = "base"
        warmer.engineChanged()
        check(Voice.Ready)
        warmer.warm(base.copy(downloading = true), null)
        warmer.engineChanged()
        check(Voice.Downloading)
    }

    @Test fun releaseBetweenEngineCompletionAndUiDispatchCannotTurnBlue() = runTest {
        val warmer = warmer()
        warmer.warm(base, null)
        runCurrent()
        loads.single().complete(SpeechRoute.Local("base"))
        loaded = null
        runCurrent()
        assertEquals(Voice.Cold, voice)
    }
}
