package com.mandalsuraj.hushpen.ime

import android.content.ContextWrapper
import com.mandalsuraj.hushpen.core.Host
import com.mandalsuraj.hushpen.core.HostUnloadRule
import com.mandalsuraj.hushpen.core.NoHandle
import com.mandalsuraj.hushpen.server.ServerController
import com.mandalsuraj.hushpen.server.ServerState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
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

    @Test fun aServingControllerBlocksTheLocalLoad() = runTest {
        val state = MutableStateFlow(ServerState())
        val controller = ServerController(ContextWrapper(null), Host(NoHandle), state)
        controller.start(HostUnloadRule.KeepLoaded)
        assertNotNull("The controller must publish into the shared state.", state.value.notice)
        state.value = ServerState(running = true, port = 7342)
        assertEquals(state.value, controller.state.value)
        val serving = base.copy(serving = controller.state.value.running)
        assertNotNull(serving.contention)
        assertNull(serving.copy(online = "remote").contention)
        val warmer = warmer()
        warmer.warm(serving, null)
        runCurrent()
        assertEquals(Voice.Unavailable, voice)
        assertEquals(serving.contention, note)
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
