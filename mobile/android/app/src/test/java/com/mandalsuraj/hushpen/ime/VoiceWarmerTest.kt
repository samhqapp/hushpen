package com.mandalsuraj.hushpen.ime

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.test.TestScope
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
        warmer.warm(base, null, null)
        runCurrent()
        assertEquals(Voice.Loading, voice)
        warmer.warm(base, null, null)
        runCurrent()
        assertEquals(1, loads.size)
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
        warmer.warm(base, null, "base")
        assertEquals(1, loads.size)
    }

    @Test fun failureShowsItsReasonAndTheNextOpenRetries() = runTest {
        val warmer = warmer()
        warmer.warm(base, null, null)
        runCurrent()
        loads[0].completeExceptionally(IllegalStateException("No model"))
        runCurrent()
        assertEquals(Voice.Unavailable, voice)
        assertEquals("No model", note)
        warmer.warm(base, null, null)
        runCurrent()
        loads[1].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
        assertEquals("", note)
    }

    @Test fun aClosedKeyboardIgnoresTheOldLoad() = runTest {
        val warmer = warmer()
        warmer.warm(base, null, null)
        runCurrent()
        warmer.clear()
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Cold, voice)
    }

    @Test fun anOldLoadNeverAnswersForANewModel() = runTest {
        val warmer = warmer()
        warmer.warm(base, null, null)
        runCurrent()
        warmer.warm(SpeechSource("small"), null, null)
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
        warmer.warm(base, "Off here", "base")
        runCurrent()
        assertEquals(Voice.Unavailable, voice)
        assertEquals("Off here", note)
        assertEquals(0, loads.size)
        warmer.warm(base, null, "base")
        assertEquals(Voice.Ready, voice)
    }

    @Test fun remoteSpeechIsReadyWithoutALocalLoad() = runTest {
        val warmer = warmer()
        warmer.warm(base.copy(desktop = "desk"), null, null)
        runCurrent()
        assertEquals(Voice.Ready, voice)
        assertEquals(0, loads.size)
        warmer.loaded(null)
        assertEquals(Voice.Ready, voice)
        warmer.warm(base, null, null)
        runCurrent()
        assertEquals(Voice.Loading, voice)
        assertEquals(1, loads.size)
        loads[0].complete(SpeechRoute.Local("base"))
    }

    @Test fun unloadingClearsReadyAndWarmingAgainWaitsForTheRelease() = runTest {
        val release = CompletableDeferred<Unit>()
        val warmer = warmer { release.await() }
        warmer.warm(base, null, "base")
        assertEquals(Voice.Ready, voice)
        warmer.loaded(null)
        assertEquals(Voice.Cold, voice)
        warmer.warm(base, null, null)
        runCurrent()
        assertEquals(0, loads.size)
        release.complete(Unit)
        runCurrent()
        assertEquals(1, loads.size)
        loads[0].complete(SpeechRoute.Local("base"))
        runCurrent()
        assertEquals(Voice.Ready, voice)
    }
}
