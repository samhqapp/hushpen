package com.mandalsuraj.hushpen.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class FlingTest {
    @get:Rule val compose = createComposeRule()

    @Test fun aListThatStandsStillTakesATap() {
        val scroll = ScrollState(0)
        var taps = 0
        compose.setContent {
            Column(Modifier.size(300.dp, 600.dp).testTag("list").verticalScroll(scroll, flingBehavior = appleFling())) {
                repeat(200) { Box(Modifier.fillMaxWidth().height(52.dp).clickable { taps++ }) }
            }
        }
        compose.mainClock.autoAdvance = false
        compose.onNodeWithTag("list").performTouchInput { swipeUp(durationMillis = 100) }
        val lifted = scroll.value
        do {
            val before = scroll.value
            compose.mainClock.advanceTimeBy(100)
        } while (scroll.value != before)
        assertTrue("The list did not coast.", scroll.value > lifted + 500)

        compose.onNodeWithTag("list").performTouchInput { click() }
        compose.mainClock.advanceTimeBy(500)
        compose.runOnIdle { assertEquals(1, taps) }
    }
}
