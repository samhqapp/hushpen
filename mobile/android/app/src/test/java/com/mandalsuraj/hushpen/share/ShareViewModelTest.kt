package com.mandalsuraj.hushpen.share

import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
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
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ShareViewModelTest {
    private val dispatcher = StandardTestDispatcher()

    @Before fun before() { Dispatchers.setMain(dispatcher) }
    @After fun after() { Dispatchers.resetMain() }

    private class FakeShare : ShareData {
        override val models = MutableStateFlow(
            listOf(
                Model("base", "Whisper base", ModelKind.SPEECH, 1u, false, ModelStatus.READY),
                Model("nano", "Cohere nano", ModelKind.SPEECH, 1u, true, ModelStatus.READY),
                Model("small", "Whisper small", ModelKind.SPEECH, 1u, false, ModelStatus.MISSING),
                Model("s1-mini", "S1 mini", ModelKind.CLEANUP, 1u, true, ModelStatus.READY),
            )
        )
        override val selectedModel = MutableStateFlow("nano")
        val calls = mutableListOf<String>()
        var failing = setOf("b.m4a")
        override suspend fun initialize() = Unit
        override suspend fun transcribeFile(uri: String, modelId: String?): String {
            calls += "$uri:$modelId"
            check(uri !in failing) { "IMPORT_DECODE_FAILED: unreadable" }
            return " text of $uri "
        }
    }

    @Test fun theSelectedModelIsTheDefaultAndOnlyReadySpeechModelsAreOffered() = runTest(dispatcher) {
        val data = FakeShare()
        val model = ShareViewModel(data)
        advanceUntilIdle()
        assertEquals("nano", model.state.value.modelId)
        assertEquals(listOf("base", "nano"), ShareViewModel.readySpeech(data.models.value).map { it.id })
    }

    @Test fun aQueueRunsInOrderKeepsGoingAfterAFailureAndCanRetry() = runTest(dispatcher) {
        val data = FakeShare()
        val model = ShareViewModel(data)
        model.add(listOf("a.m4a" to "A", "b.m4a" to "B", "c.m4a" to "C", "a.m4a" to "A again"))
        advanceUntilIdle()
        model.choose("base")
        model.start()
        advanceUntilIdle()
        assertEquals(listOf("a.m4a:base", "b.m4a:base", "c.m4a:base"), data.calls)
        assertEquals(listOf(JobState.Done, JobState.Failed, JobState.Done), model.state.value.jobs.map { it.state })
        assertEquals("text of a.m4a", model.state.value.jobs[0].text)
        assertFalse(model.state.value.running)
        data.failing = emptySet()
        model.start()
        advanceUntilIdle()
        assertEquals("b.m4a:base", data.calls.last())
        assertEquals(3, model.state.value.results.size)
    }
}
