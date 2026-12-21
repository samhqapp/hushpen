package com.mandalsuraj.hushpen.ime

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerId
import com.mandalsuraj.hushpen.ime.ToolbarItem.Clipboard
import com.mandalsuraj.hushpen.ime.ToolbarItem.Edit
import com.mandalsuraj.hushpen.ime.ToolbarItem.Emoji
import com.mandalsuraj.hushpen.ime.ToolbarItem.Language
import com.mandalsuraj.hushpen.ime.ToolbarItem.Undo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ToolDragTest {
    private val pins = listOf(Clipboard, Undo, Language)
    private val slots = listOf(PinSlot(Clipboard, 0f, 40f), PinSlot(Undo, 40f, 80f), PinSlot(Language, 80f, 120f))

    private fun drop(x: Float, fromBar: Boolean = false, inside: Boolean = true, slots: List<PinSlot> = this.slots, rtl: Boolean = false) =
        PinDrop(inside, fromBar, slots, x, rtl)

    @Test fun insertsBeforeTheFirstCenterPastThePointer() {
        assertEquals(listOf(Edit, Clipboard, Undo, Language), drop(10f).apply(pins, Edit))
        assertEquals(listOf(Clipboard, Edit, Undo, Language), drop(30f).apply(pins, Edit))
        assertEquals(listOf(Clipboard, Undo, Language, Edit), drop(200f).apply(pins, Edit))
        assertEquals(listOf(Edit), drop(5f, slots = emptyList()).apply(emptyList(), Edit))
    }

    @Test fun reordersWithoutCopies() {
        assertEquals(listOf(Undo, Language, Clipboard), drop(115f, fromBar = true).apply(pins, Clipboard))
        assertEquals(listOf(Language, Clipboard, Undo), drop(5f, fromBar = true).apply(pins, Language))
        assertEquals(pins, drop(60f, fromBar = true).apply(pins, Undo))
        assertEquals(listOf(Undo, Clipboard, Language), drop(65f).apply(pins, Clipboard))
    }

    @Test fun onlyAPinnedToolLeavesWhenDroppedOutside() {
        assertEquals(listOf(Clipboard, Language), drop(60f, fromBar = true, inside = false).apply(pins, Undo))
        assertEquals(pins, drop(60f, inside = false).apply(pins, Undo))
        assertEquals(pins, drop(60f, inside = false).apply(pins, Edit))
    }

    @Test fun keepsPinsThatAreScrolledOffscreen() {
        val many = listOf(Emoji, Clipboard, Undo, Language)
        val seen = listOf(PinSlot(Clipboard, 0f, 40f), PinSlot(Undo, 40f, 80f))
        assertEquals(listOf(Emoji, Edit, Clipboard, Undo, Language), drop(5f, slots = seen).apply(many, Edit))
        assertEquals(listOf(Emoji, Clipboard, Undo, Edit, Language), drop(79f, slots = seen).apply(many, Edit))
    }

    @Test fun rightToLeftReversesTheOrder() {
        val mirrored = listOf(PinSlot(Clipboard, 80f, 120f), PinSlot(Undo, 40f, 80f), PinSlot(Language, 0f, 40f))
        assertEquals(listOf(Edit, Clipboard, Undo, Language), drop(110f, slots = mirrored, rtl = true).apply(pins, Edit))
        assertEquals(listOf(Clipboard, Edit, Undo, Language), drop(90f, slots = mirrored, rtl = true).apply(pins, Edit))
        assertEquals(listOf(Clipboard, Undo, Language, Edit), drop(5f, slots = mirrored, rtl = true).apply(pins, Edit))
    }

    @Test fun onlyTheFirstFingerControlsTheDrag() {
        val drag = ToolDrag()
        val first = PointerId(1)
        val second = PointerId(2)
        assertTrue(drag.begin(first, Undo, fromBar = true, at = Offset(5f, 5f)))
        assertFalse(drag.begin(second, Edit, fromBar = false, at = Offset(90f, 90f)))
        drag.move(second, Offset(50f, 50f))
        assertNull(drag.release(second, Offset(60f, 60f)))
        drag.end(second)
        assertEquals(Undo, drag.item)
        assertEquals(Offset(5f, 5f), drag.at)
        assertTrue(drag.fromBar)
        drag.move(first, Offset(7f, 7f))
        assertEquals(listOf(Clipboard, Language), drag.release(first, Offset(8f, 8f))?.apply(pins, Undo))
        drag.end(first)
        assertNull(drag.item)
        assertTrue(drag.begin(second, Edit, fromBar = false, at = Offset.Zero))
    }

    @Test fun markerSitsAtTheEdgeWhereTheToolLands() {
        assertEquals(40f, drop(30f).marker(pins, Edit), 0f)
        assertEquals(120f, drop(200f).marker(pins, Edit), 0f)
        assertEquals(7f, drop(7f, slots = emptyList()).marker(emptyList(), Edit), 0f)
    }
}
