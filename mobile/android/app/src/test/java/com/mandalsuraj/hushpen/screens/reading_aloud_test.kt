package com.mandalsuraj.hushpen.screens

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ReadingAloudTest {
    @Test fun aStopBeforeTheVoiceStartsIsNotLost() = runTest {
        val reading = ReadingAloud()
        var played = 0
        var stops = 0
        fun tap() = reading.toggle(stop = { stops++ }) { launch { played++ } }
        tap()
        assertTrue(reading.speaking)
        // Stop, before the launched job has run at all.
        tap()
        runCurrent()
        assertEquals(0, played)
        assertEquals(1, stops)
        assertFalse(reading.speaking)
        // The next tap reads again.
        tap()
        runCurrent()
        assertEquals(1, played)
        assertFalse(reading.speaking)
    }

    @Test fun leavingThePageBeforeTheVoiceStartsEndsIt() = runTest {
        val reading = ReadingAloud()
        var played = 0
        var stops = 0
        reading.toggle(stop = { stops++ }) { launch { played++ } }
        reading.end { stops++ }
        runCurrent()
        assertEquals(0, played)
        assertEquals(1, stops)
        assertFalse(reading.speaking)
    }
}
