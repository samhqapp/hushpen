package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.data.StorageItem
import com.mandalsuraj.hushpen.data.StorageUsage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class StorageViewModelTest {
    private val dispatcher = StandardTestDispatcher()

    @Before fun before() { Dispatchers.setMain(dispatcher) }
    @After fun after() { Dispatchers.resetMain() }

    private class FakeStorage : StorageData {
        var items = listOf(
            StorageItem("m1", "model", "Whisper base", 150, 30),
            StorageItem("m2", "model", "Cohere nano", 900, 10),
            StorageItem("h", "history", "History", 40, 50),
            StorageItem("c", "cache", "Cache", 70, 0),
        )
        val deleted = mutableListOf<List<String>>()
        var fail = false
        override suspend fun storage() = StorageUsage(items.filter { it.kind == "model" }.sumOf { it.bytes }, 40, 0, 70, 0)
        override suspend fun storageItems() = items
        override suspend fun deleteStorage(ids: List<String>) {
            check(!fail) { "The file is in use." }
            deleted += ids
            items = items.filterNot { it.id in ids }
        }
    }

    @Test fun itemsSortByEachOrderAndFilterByKind() = runTest(dispatcher) {
        val model = StorageViewModel(FakeStorage())
        model.refresh()
        advanceUntilIdle()
        assertEquals(listOf("m2", "m1", "c", "h"), model.state.value.visible.map { it.id })
        model.sort(StorageSort.Name)
        assertEquals(listOf("c", "m2", "h", "m1"), model.state.value.visible.map { it.id })
        model.sort(StorageSort.LastUsed)
        assertEquals(listOf("h", "m1", "m2", "c"), model.state.value.visible.map { it.id })
        assertEquals(listOf("model", "history", "cache"), model.state.value.presentKinds)
        model.toggleKind("model")
        assertEquals(setOf("m1", "m2"), model.state.value.visible.map { it.id }.toSet())
    }

    @Test fun selectAllCoversOnlyVisibleItemsAndBulkCleanDeletesThem() = runTest(dispatcher) {
        val data = FakeStorage()
        val model = StorageViewModel(data)
        model.refresh()
        advanceUntilIdle()
        model.toggle("h")
        model.toggleKind("model")
        assertTrue(model.state.value.selected.isEmpty())
        model.toggleAll()
        assertEquals(setOf("m1", "m2"), model.state.value.selected)
        assertEquals(1050L, model.state.value.selectedBytes)
        model.deleteSelected()
        advanceUntilIdle()
        assertEquals(listOf(listOf("m1", "m2")), data.deleted.map { it.sorted() })
        assertTrue(model.state.value.selected.isEmpty())
        assertEquals(emptySet<String>(), model.state.value.kinds)
        assertEquals(listOf("c", "h"), model.state.value.visible.map { it.id })
    }

    @Test fun aFailedCleanKeepsTheSelectionAndShowsWhy() = runTest(dispatcher) {
        val data = FakeStorage().also { it.fail = true }
        val model = StorageViewModel(data)
        model.refresh()
        advanceUntilIdle()
        model.toggle("c")
        model.deleteSelected()
        advanceUntilIdle()
        assertEquals(setOf("c"), model.state.value.selected)
        assertEquals("The file is in use.", model.state.value.notice)
        model.refresh()
        advanceUntilIdle()
        assertEquals(null, model.state.value.notice)
    }
}
