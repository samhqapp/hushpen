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
    private val loads = mutableListOf<CompletableDeferred<SpeechRoute>>()

    private fun TestScope.warmer(settle: suspend () -> Unit = {}) = VoiceWarmer(
        this,
        settle,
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

    @Test fun aModelInMemoryStaysReadyAtTheNextField() = runTest {
        val warmer = warmer()
        warmer.warm(base, null, "base")
        assertEquals(Voice.Ready, voice)
        advanceTimeBy(100)
        assertEquals(1, loads.size)
        loads[0].complete(SpeechRoute.Local("base"))
        advanceTimeBy(1000)
        assertEquals(Voice.Ready, voice)
    }

    @Test fun aModelThatLeftTheMemoryShowsThatItLoads() = runTest {
        val warmer = warmer()
        warmer.warm(base, null, "base")
        advanceTimeBy(1000)
        assertEquals(Voice.Loading, voice)
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
        // Closed while it still looks: nothing changes the mark of a closed keyboard.
        warmer.clear()
        warmer.warm(base, null, "base")
        runCurrent()
        warmer.clear()
        advanceTimeBy(1000)
        assertEquals(Voice.Cold, voice)
        loads[1].complete(SpeechRoute.Local("base"))
    }

    @Test fun aCheckThatFailsShowsItsReason() = runTest {
        val warmer = warmer()
        warmer.warm(base, null, "base")
        runCurrent()
        warmer.invalidate(null)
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
        warmer.invalidate("base")
        runCurrent()
        assertEquals(Voice.Loading, voice)
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        warmer.invalidate("base")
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

    @Test fun remoteSpeechIsReadyWithoutALocalLoad() = runTest {
        val warmer = warmer()
        warmer.warm(base.copy(desktop = "desk"), null)
        runCurrent()
        assertEquals(Voice.Ready, voice)
        assertEquals(0, loads.size)
        warmer.invalidate(null)
        assertEquals(Voice.Ready, voice)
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
        warmer.invalidate(null)
        assertEquals(Voice.Cold, voice)
        release = CompletableDeferred()
        warmer.warm(base, null)
        runCurrent()
        assertEquals(1, loads.size)
        release.complete(Unit)
        runCurrent()
        assertEquals(2, loads.size)
        loads[1].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
    }
}
