package com.mandalsuraj.hushpen.ime

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class GhostPlaceTest {
    @get:Rule val compose = createComposeRule()

    @Test fun theGhostStaysUnderTheFingerRightToLeft() = followsTheFinger(LayoutDirection.Rtl)

    @Test fun theGhostStaysUnderTheFingerLeftToRight() = followsTheFinger(LayoutDirection.Ltr)

    private fun followsTheFinger(direction: LayoutDirection) {
        val drag = ToolDrag()
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides direction) {
                Box(Modifier.fillMaxSize().onGloballyPositioned { drag.root = it }) {
                    if (drag.item != null) Box(ghostPlace(drag).size(48.dp).testTag("ghost"))
                }
            }
        }
        val finger = Offset(200f, 400f)
        compose.runOnIdle { drag.begin(PointerId(1), ToolbarItem.Undo, fromBar = true, at = finger) }
        assertEquals(finger.x, compose.onNodeWithTag("ghost").fetchSemanticsNode().boundsInRoot.center.x, 2f)
        compose.runOnIdle { drag.move(PointerId(1), Offset(300f, 400f)) }
        assertEquals(300f, compose.onNodeWithTag("ghost").fetchSemanticsNode().boundsInRoot.center.x, 2f)
    }
}
