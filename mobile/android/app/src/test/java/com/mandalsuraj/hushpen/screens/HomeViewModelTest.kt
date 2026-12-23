package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.data.HistoryStats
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

    @Test fun statsAndStorageLoadOnRefreshAndTheWeekStartsSevenDaysAgo() = runTest(dispatcher) {
        val since = mutableListOf<Long>()
        val data = object : HomeData {
            override suspend fun historyStats(sinceMs: Long): HistoryStats {
                since += sinceMs
                return HistoryStats(if (sinceMs == 0L) 1200 else 300, 10, 90_000)
            }
            override suspend fun storage() = StorageUsage(900_000_000, 50_000_000, 40_000_000, 20_000_000, 1_000_000)
        }
        val model = HomeViewModel(data) { HomeViewModel.WEEK_MS + 5 }
        model.refresh()
        advanceUntilIdle()
        assertEquals(listOf(0L, 5L), since)
        assertEquals(1200L, model.stats.value?.words)
        assertEquals(300L, model.week.value?.words)
        assertTrue(HomeViewModel.showsStorage(model.storage.value))
    }

    @Test fun theStorageCardStaysHiddenUnderOneGigabyteAndAFailureKeepsHomeWorking() = runTest(dispatcher) {
        val data = object : HomeData {
            override suspend fun historyStats(sinceMs: Long): HistoryStats = error("history is locked")
            override suspend fun storage() = StorageUsage(500_000_000, 0, 0, 0, 0)
        }
        val model = HomeViewModel(data)
        model.refresh()
        advanceUntilIdle()
        assertEquals(null, model.stats.value)
        assertFalse(HomeViewModel.showsStorage(model.storage.value))
        assertEquals("1,234", formatCount(1234))
        assertEquals("12K", formatCount(12_345))
        assertEquals("1h 5m", minutesLabel(65 * 60_000L))
    }
}
