package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.HistoryItem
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
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class HomeViewModelTest {
    private val dispatcher = StandardTestDispatcher()

    @Before fun before() { Dispatchers.setMain(dispatcher) }
    @After fun after() { Dispatchers.resetMain() }

    @Test fun nothingShowsUntilItIsReadAndThenAllOfItDoes() = runTest(dispatcher) {
        val note = HistoryItem("1", "a note", "", 5, 2_000, null)
        val data = object : HomeData {
            override suspend fun activity() = listOf(Activity(5, 2, 2_000))
            override suspend fun recent() = listOf(note)
            override suspend fun storage() = StorageUsage(900_000_000, 50_000_000, 40_000_000, 20_000_000, 1_000_000)
        }
        val model = HomeViewModel(data)
        assertEquals(null, model.activity.value)
        assertEquals(null, model.recent.value)
        assertFalse(model.loaded.value)
        model.refresh()
        advanceUntilIdle()
        assertTrue(model.loaded.value)
        assertEquals(2, model.activity.value?.single()?.words)
        assertEquals(listOf(note), model.recent.value)
        assertTrue(HomeViewModel.showsStorage(model.storage.value))
    }

    @Test fun theStorageCardStaysHiddenUnderOneGigabyteAndAFailureKeepsHomeWorking() = runTest(dispatcher) {
        val data = object : HomeData {
            override suspend fun activity(): List<Activity> = error("history is locked")
            override suspend fun recent(): List<HistoryItem> = error("history is locked")
            override suspend fun storage() = StorageUsage(500_000_000, 0, 0, 0, 0)
        }
        val model = HomeViewModel(data)
        model.refresh()
        advanceUntilIdle()
        assertEquals(null, model.activity.value)
        assertTrue("The rest of the page still shows.", model.loaded.value)
        assertFalse(HomeViewModel.showsStorage(model.storage.value))
    }
}
