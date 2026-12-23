package com.mandalsuraj.hushpen.ime

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.ime.ToolbarItem.Clipboard
import com.mandalsuraj.hushpen.ime.ToolbarItem.Undo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

/** Real touches on the listener that moves tools, without the keyboard around it. */
class ToolTouchTest {
    @get:Rule val compose = createComposeRule()
    private val pins = mutableStateOf(listOf(Clipboard, Undo))
    private val taps = mutableListOf<ToolbarItem>()
    private lateinit var drag: ToolDrag
    private var opened = 0

    private fun show(editing: Boolean) {
        val quiet = KeyboardActions({ true }, {}, {}, {}, {}, {}, { emptyList() }, {}, {}, {}, {}, {})
        compose.setContent {
            val view = LocalView.current
            val scope = rememberCoroutineScope()
            val board = remember { Board(KeyboardStyle.Light, KeyMetrics.of(2), KeyFeedback(view), quiet, scope) }
            val tools = remember { ToolDrag(scope).also { it.editing = editing } }
            drag = tools
            Box(
                Modifier.fillMaxSize().testTag("board")
                    .toolTouch(board, tools, { pins.value }, { true }, { opened++; tools.editing = true }, { taps += it }) { pins.value = it },
            ) {
                pins.value.forEachIndexed { index, item ->
                    Box(Modifier.offset((44 * index).dp).size(44.dp).onGloballyPositioned { tools.place(item, it) })
                }
            }
        }
        compose.runOnIdle {
            val density = compose.density.density
            drag.bar = Rect(0f, 0f, 300 * density, 44 * density)
            drag.slot = 44 * density
        }
    }

    private fun touch(steps: androidx.compose.ui.test.TouchInjectionScope.() -> Unit) = compose.onNodeWithTag("board").performTouchInput(steps)

    @Test fun aTapRunsTheTool() {
        show(editing = false)
        touch { down(Offset(66.dp.toPx(), 22.dp.toPx())); up() }
        compose.runOnIdle { assertEquals(listOf(Undo), taps) }
    }

    @Test fun withTheSettingsOpenAFingerDragsAtOnce() {
        show(editing = true)
        touch {
            down(Offset(66.dp.toPx(), 22.dp.toPx()))
            moveBy(Offset(-30.dp.toPx(), 0f))
            moveBy(Offset(-20.dp.toPx(), 0f))
        }
        compose.runOnIdle { assertEquals(Undo, drag.item) }
        touch { up() }
        compose.runOnIdle { assertEquals(listOf(Undo, Clipboard), pins.value) }
    }

    @Test fun aHoldOpensTheSettingsAndLiftsTheTool() {
        show(editing = false)
        touch {
            down(Offset(22.dp.toPx(), 22.dp.toPx()))
            advanceEventTime(700)
            moveBy(Offset(0f, 1f))
        }
        compose.runOnIdle {
            assertEquals(1, opened)
            assertEquals(Clipboard, drag.item)
        }
        touch { moveBy(Offset(0f, 200.dp.toPx())); up() }
        compose.runOnIdle { assertEquals(listOf(Undo), pins.value) }
    }

    @Test fun aSwipeOverTheClosedBarMovesNothing() {
        show(editing = false)
        touch {
            down(Offset(66.dp.toPx(), 22.dp.toPx()))
            moveBy(Offset(-40.dp.toPx(), 0f))
            up()
        }
        compose.runOnIdle {
            assertNull(drag.item)
            assertEquals(listOf(Clipboard, Undo), pins.value)
            assertEquals(emptyList<ToolbarItem>(), taps)
        }
    }
}
