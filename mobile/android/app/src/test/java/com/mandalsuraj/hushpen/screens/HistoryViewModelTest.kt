package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.data.HistoryItem
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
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
class HistoryViewModelTest {
    private val dispatcher = StandardTestDispatcher()

    @Before fun before() { Dispatchers.setMain(dispatcher) }
    @After fun after() { Dispatchers.resetMain() }

    private class FakeHistory(count: Int) : HistoryData {
        var rows = (1..count).map { HistoryItem("$it", if (it % 2 == 0) "even note $it" else "odd note $it", "", 1_000L * (count - it), 0, null) }
        val queries = mutableListOf<String>()
        var readDelay = 0L
        val exports = mutableListOf<String>()
        override suspend fun history(query: String, limit: Int, offset: Int): List<HistoryItem> {
            queries += "$query@$offset+$limit"
            val page = rows.filter { query.isBlank() || it.text.contains(query) }.drop(offset).take(limit)
            delay(readDelay)
            return page
        }
        override suspend fun item(id: String) = rows.firstOrNull { it.id == id }
        override suspend fun deleteHistory(ids: List<String>) { rows = rows.filterNot { it.id in ids } }
        override suspend fun exportHistory(format: String): File {
            exports += format
            delay(100)
            return File("hushpen-history.$format")
        }
    }

    @Test fun incomingRefreshKeepsSearchAndDropsDeletedSelectionsAndStalePages() = runTest(dispatcher) {
        val data = FakeHistory(8)
        val model = HistoryViewModel(data, pageSize = 2)
        model.search("even")
        advanceUntilIdle()
        model.toggle("2")
        data.readDelay = 100
        model.loadMore()
        advanceTimeBy(5)
        data.rows = listOf(data.rows.first().copy(id = "new", text = "even newer"), data.rows.first())
        model.refresh()
        advanceUntilIdle()
        assertEquals(listOf("new"), model.state.value.items.map { it.id })
        assertTrue(model.state.value.selected.isEmpty())
        assertEquals("even", model.state.value.query)
    }

    @Test fun pagesLoadNewestFirstUntilTheEnd() = runTest(dispatcher) {
        val data = FakeHistory(12)
        val model = HistoryViewModel(data, pageSize = 5)
        model.refresh()
        advanceUntilIdle()
        assertEquals((1..5).map { "$it" }, model.state.value.items.map { it.id })
        model.loadMore()
        advanceUntilIdle()
        model.loadMore()
        advanceUntilIdle()
        assertEquals(12, model.state.value.items.size)
        assertTrue(model.state.value.end)
        model.loadMore()
        advanceUntilIdle()
        assertEquals(listOf("@0+5", "@5+5", "@10+5"), data.queries)
    }

    @Test fun searchWaitsForTypingToSettleAndRestartsPaging() = runTest(dispatcher) {
        val data = FakeHistory(12)
        val model = HistoryViewModel(data, pageSize = 5)
        model.search("e")
        model.search("ev")
        model.search("even")
        advanceTimeBy(100)
        assertTrue(data.queries.isEmpty())
        advanceUntilIdle()
        assertEquals(listOf("even@0+5"), data.queries)
        assertTrue(model.state.value.items.all { it.text.startsWith("even") })
    }

    @Test fun selectingStaysOnWithNothingChosenAndEndsWithTheDelete() = runTest(dispatcher) {
        val data = FakeHistory(4)
        val model = HistoryViewModel(data)
        model.refresh()
        advanceUntilIdle()
        model.select()
        assertTrue(model.state.value.selecting)
        model.toggle("1")
        model.toggle("1")
        assertTrue(model.state.value.selecting)
        model.toggle("1")
        model.toggle("3")
        assertEquals(listOf("odd note 1", "odd note 3"), model.state.value.selectedItems().map { it.text })
        model.deleteSelected()
        advanceUntilIdle()
        assertEquals(listOf("2", "4"), model.state.value.items.map { it.id })
        assertFalse(model.state.value.selecting)
        model.selectAll()
        assertEquals(setOf("2", "4"), model.state.value.selected)
        model.selectAll()
        assertEquals(emptySet<String>(), model.state.value.selected)
        model.clearSelection()
        assertFalse(model.state.value.selecting)
    }

    @Test fun aDictationThatIsNotInTheListIsStillFound() = runTest(dispatcher) {
        val model = HistoryViewModel(FakeHistory(12), pageSize = 5)
        model.refresh()
        advanceUntilIdle()
        assertEquals("odd note 11", model.item("11")?.text)
        assertEquals(null, model.item("99"))
    }

    @Test fun aRefreshStartedBeforeDeletionCannotRestoreTheDeletedRow() = runTest(dispatcher) {
        val data = FakeHistory(4)
        val model = HistoryViewModel(data, pageSize = 2)
        model.refresh()
        advanceUntilIdle()
        data.readDelay = 100
        model.refresh()
        advanceTimeBy(10)
        model.delete(listOf("1"))
        advanceUntilIdle()
        assertEquals(listOf("2", "3"), model.state.value.items.map { it.id })
        assertFalse(model.state.value.loading)
    }

    @Test fun anotherExportWaitsUntilTheFirstFileHasBeenHandedOff() = runTest(dispatcher) {
        val data = FakeHistory(2)
        val model = HistoryViewModel(data)
        model.export("csv")
        model.export("txt")
        advanceUntilIdle()
        model.export("json")
        advanceUntilIdle()
        assertEquals(listOf("csv"), data.exports)
        assertEquals("csv", model.state.value.exported?.format)
        model.exportHandled()
        model.export("txt")
        advanceUntilIdle()
        assertEquals(listOf("csv", "txt"), data.exports)
    }

    @Test fun exportHandsTheFileToTheShareSheetOnce() = runTest(dispatcher) {
        val model = HistoryViewModel(FakeHistory(2))
        model.export("csv")
        advanceUntilIdle()
        assertEquals(Exported(File("hushpen-history.csv"), "csv"), model.state.value.exported)
        model.exportHandled()
        assertEquals(null, model.state.value.exported)
    }
}
