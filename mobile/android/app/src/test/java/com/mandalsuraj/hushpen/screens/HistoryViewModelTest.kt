package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.data.HistoryItem
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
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
        override suspend fun history(query: String, limit: Int, offset: Int): List<HistoryItem> {
            queries += "$query@$offset+$limit"
            return rows.filter { query.isBlank() || it.text.contains(query) }.drop(offset).take(limit)
        }
        override suspend fun deleteHistory(ids: List<String>) { rows = rows.filterNot { it.id in ids } }
        override suspend fun clearHistory() { rows = emptyList() }
        override suspend fun exportHistory(format: String) = File("hushpen-history.$format")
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

    @Test fun selectionDeletesManyAndClearAllEmptiesTheList() = runTest(dispatcher) {
        val data = FakeHistory(4)
        val model = HistoryViewModel(data)
        model.refresh()
        advanceUntilIdle()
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
        assertFalse(model.state.value.selecting)
        model.clearAll()
        advanceUntilIdle()
        assertTrue(model.state.value.items.isEmpty())
        assertTrue(data.rows.isEmpty())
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
