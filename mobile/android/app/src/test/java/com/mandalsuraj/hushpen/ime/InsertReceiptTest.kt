package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertFalse
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class InsertReceiptTest {
    @Test fun redoRequiresTheRestoredTextAtTheSameCursor() {
        val insertion = InsertReceipt("red", 7, "Old ", "blue")
        val redo = insertion.reversed()
        assertTrue(redo.redo)
        assertTrue(redo.matches(8, 8, "Old blue"))
        assertFalse(redo.matches(8, 8, "New blue"))
        assertFalse(redo.matches(7, 8, "Old blue"))
        assertEquals(insertion, redo.reversed())
        assertTrue(InsertReceipt("word", 4, "").reversed().matches(0, 0, ""))
    }

    @Test fun undoRequiresTheSameCursorAndUnchangedText() {
        val receipt = InsertReceipt("Hello 🌍", 12, "Old ")
        assertTrue(receipt.matches(12, 12, "Old Hello 🌍"))
        assertFalse(receipt.matches(11, 11, "Old Hello 🌍"))
        assertFalse(receipt.matches(11, 12, "Old Hello 🌍"))
        assertFalse(receipt.matches(12, 12, "New Hello 🌍"))
        assertFalse(receipt.matches(12, 12, "Old Hello !"))
    }
}
