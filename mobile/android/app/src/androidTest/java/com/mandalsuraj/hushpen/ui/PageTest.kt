package com.mandalsuraj.hushpen.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import com.mandalsuraj.hushpen.R
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/** A page that scrolled away under its bars. */
class PageTest {
    @get:Rule val compose = createComposeRule()
    private var taps = 0

    @Composable
    private fun Rows(onBack: (() -> Unit)?) = ListScreen("Page", onBack) { ListGroup { repeat(60) { button("Row $it") { taps++ } } } }

    private fun scroll() {
        compose.onRoot().performTouchInput { swipeUp(centerY, top + 10f) }
        compose.onNodeWithText("Row 0").assertIsNotDisplayed()
    }

    @Test fun aRowHiddenUnderTheBarTakesNoTap() {
        compose.setContent { HushpenTheme { Rows { } } }
        scroll()
        val bar = compose.onNodeWithContentDescription("Back").fetchSemanticsNode().boundsInRoot.center.y
        compose.onRoot().performTouchInput { click(Offset(centerX, bar)) }
        compose.runOnIdle { assertEquals(0, taps) }
        compose.onRoot().performTouchInput { click(center) }
        compose.runOnIdle { assertEquals(1, taps) }
    }

    @Test fun aClosedSectionOpensInPlaceAndASearchFindsItsRows() {
        val page = sections { advanced { button("Rare") { taps++ } } }
        compose.setContent { HushpenTheme { ListScreen("Page", { }) { page.forEach { ListGroup(it) } } } }
        compose.onNodeWithText("Rare").assertDoesNotExist()
        compose.onNodeWithText(Advanced).performClick()
        compose.onNodeWithText("Rare").performClick()
        compose.runOnIdle { assertEquals(1, taps) }
        compose.onNodeWithText(Advanced).performClick()
        compose.onNodeWithText("Rare").assertDoesNotExist()
        assertEquals(false, page.single().matching("rare")?.collapsed)
    }

    @Test fun aTapOnTheOpenTabGoesToTheTop() {
        val tabs = listOf("One", "Two").map { TabItem(it, R.drawable.f7_clock, R.drawable.f7_clock, chosen = it == "One") { } }
        compose.setContent { HushpenTheme { AppFrame(tabs, tabBar = true) { Rows(onBack = null) } } }
        scroll()
        compose.onNodeWithText("Two").performClick()
        compose.onNodeWithText("Row 0").assertIsNotDisplayed()
        compose.onNodeWithText("One").performClick()
        compose.onNodeWithText("Row 0").assertIsDisplayed()
    }
}
