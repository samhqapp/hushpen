package com.mandalsuraj.hushpen.ime

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.pointer.PointerId
import com.mandalsuraj.hushpen.ime.ToolbarItem.Clipboard
import com.mandalsuraj.hushpen.ime.ToolbarItem.Edit
import com.mandalsuraj.hushpen.ime.ToolbarItem.Language
import com.mandalsuraj.hushpen.ime.ToolbarItem.Undo
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ToolDragTest {
    @Test fun undoAndRedoWorkForTypedTextAndExistingToolbarChoicesSurvive() {
        val typing = KeyboardState(changed = true)
        assertTrue(Undo.enabled(typing))
        assertFalse(ToolbarItem.Redo.enabled(typing))
        assertTrue(ToolbarItem.Redo.enabled(typing.copy(undone = true)))
        assertEquals(listOf(Undo, Language), KeyboardPrefs.decodePins("Undo,Language"))
        assertTrue(ToolbarItem.Redo in KeyboardPrefs.DefaultPins)
    }

    private val pins = listOf(Clipboard, Undo, Language)
    private val first = PointerId(1)
    private val second = PointerId(2)

    private fun TestScope.drag() = ToolDrag(backgroundScope).apply {
        bar = Rect(0f, 0f, 176f, 40f)
        slot = 44f
    }

    @Test fun aToolLandsInTheSlotUnderTheFinger() {
        assertEquals(listOf(Edit, Clipboard, Undo, Language), pins.placed(Edit, 0))
        assertEquals(listOf(Clipboard, Edit, Undo, Language), pins.placed(Edit, 1))
        assertEquals(pins + Edit, pins.placed(Edit, 99))
        assertEquals(listOf(Undo, Language, Clipboard), pins.placed(Clipboard, 2))
        assertEquals(pins, pins.placed(Undo, 1))
        assertEquals(listOf(Edit), emptyList<ToolbarItem>().placed(Edit, 3))
    }

    @Test fun outsideTheBarAToolLeavesIt() {
        assertEquals(listOf(Clipboard, Language), pins.placed(Undo, null))
        assertEquals(pins, pins.placed(Edit, null))
    }

    @Test fun theBarFollowsTheFingerAndTheDropKeepsIt() = runTest {
        val drag = drag()
        assertTrue(drag.begin(first, Edit, pins, Offset(20f, 120f)))
        assertEquals(pins, drag.order)
        drag.move(first, Offset(50f, 20f))
        assertEquals(listOf(Clipboard, Edit, Undo, Language), drag.order)
        drag.move(first, Offset(50f, 90f))
        assertEquals(pins, drag.order)
        drag.move(first, Offset(170f, 45f), reach = 8f)
        assertEquals(pins + Edit, drag.drop(first))
        assertEquals("The bar keeps the new order until it is saved.", pins + Edit, drag.order)
    }

    @Test fun aBarWithRoomAtBothEndsCountsFromItsFirstTool() = runTest {
        val drag = drag().apply { lead = 40f }
        drag.begin(first, Edit, pins, Offset(20f, 120f))
        drag.move(first, Offset(drag.bar.left + 20f, 20f))
        assertEquals("Before the first tool.", listOf(Edit) + pins, drag.order)
        drag.move(first, Offset(drag.bar.left + 40f + drag.slot * 1.5f, 20f))
        assertEquals(1, drag.order?.indexOf(Edit))
    }

    @Test fun onlyTheFirstFingerControlsTheDrag() = runTest {
        val drag = drag()
        assertTrue(drag.begin(first, Undo, pins, Offset(50f, 20f)))
        assertFalse(drag.begin(second, Edit, pins, Offset(90f, 90f)))
        drag.move(second, Offset(5f, 20f))
        assertEquals(Offset(50f, 20f), drag.at)
        assertNull(drag.drop(second))
        drag.cancel(second)
        assertEquals(Undo, drag.item)
        drag.move(first, Offset(50f, 200f))
        assertEquals(listOf(Clipboard, Language), drag.drop(first))
    }

    @Test fun aCancelledDragChangesNothing() = runTest {
        val drag = drag()
        drag.begin(first, Undo, pins, Offset(50f, 20f))
        drag.move(first, Offset(50f, 200f))
        drag.cancel(first)
        assertNull(drag.item)
        assertNull(drag.order)
        assertTrue(drag.begin(second, Edit, pins, Offset.Zero))
    }
}
