package com.mandalsuraj.hushpen.ime

import com.mandalsuraj.hushpen.core.CleanupTiming
import com.mandalsuraj.hushpen.timingLine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CleanPartsTest {
    /** A text field with a selection. */
    private class Field(var text: String, var from: Int, var to: Int) : PartsField {
        /** Some fields ignore a selection that a keyboard asks for. */
        var stubborn = false

        /** And some do not take one that runs backwards. */
        var forwardOnly = false
        var cursor = to
        val calls = mutableListOf<String>()

        override fun selected() = text.substring(from, to)
        override fun select(start: Int, end: Int): Boolean {
            calls += "select"
            // Android ignores a selection outside of the text.
            if (!stubborn && !(forwardOnly && end < start) && maxOf(start, end) <= text.length) {
                from = minOf(start, end)
                to = maxOf(start, end)
                cursor = end
            }
            return true
        }
        override fun commit(text: String): Boolean {
            calls += "commit"
            this.text = this.text.replaceRange(from, to, text)
            from += text.length
            to = from
            cursor = from
            return true
        }
    }

    private val one = "um the first\n\n"
    private val two = "the second\n\n"
    private val three = "um the third"
    private val original = one + two + three

    private fun field() = Field("Hi. $original Bye.", 4, 4 + original.length)
    private fun run() = PartsInPlace(4, original, "Hi. ")

    @Test fun aLateFirstReportKeepsTheThirdPartAndUndo() {
        for (beforeThird in listOf(true, false)) {
            val field = field()
            val run = run()
            val around = TextAround().apply { open(field.from, field.to) }
            fun place(part: String, replacement: String) {
                assertEquals(run.selection.first, around.start)
                assertEquals(PartPlace.Done, run.place(part, replacement, field))
                around.placed(field.from, field.to)
            }
            place(one, "The first.\n\n")
            val first = run.selection
            place(two, "The second.\n\n")
            if (beforeThird) around.reported(first.second, first.first)
            place(three, "The third.")
            assertTrue(run.finish(around.start to around.end, field))
            around.placed(run.end, run.end)
            if (!beforeThird) around.reported(first.second, first.first)
            assertEquals(run.end, around.start)
            assertFalse(around.selected)
            assertTrue(undone(run, field))
        }
    }

    @Test fun eachPartTakesItsPlaceAndTheRestStaysSelected() {
        val field = field()
        val run = run()
        assertEquals(PartPlace.Done, run.place(one, "The first.\n\n", field))
        assertEquals("Hi. The first.\n\n$two$three Bye.", field.text)
        assertEquals(two + three, field.selected())
        assertEquals("The next part stays in view.", field.from, field.cursor)
        assertEquals(field.from to field.to, run.selection)
        assertEquals(PartPlace.Done, run.place(two, "The second, which got longer.\n\n", field))
        assertEquals(PartPlace.Done, run.place(three, "The third.", field))
        assertEquals("Hi. The first.\n\nThe second, which got longer.\n\nThe third. Bye.", field.text)
        assertTrue(run.finish(field.from to field.to, field))
        assertEquals(run.end to run.end, field.from to field.to)
        assertTrue(undone(run, field))
    }

    /** What the Undo key does with the receipt. */
    private fun undone(run: PartsInPlace, field: Field): Boolean {
        val receipt = InsertReceipt(run.now, run.end, run.before, run.original)
        if (!receipt.matches(field.from, field.to, field.text.substring(0, field.from))) return false
        field.select(receipt.end - receipt.text.length, receipt.end)
        field.commit(receipt.replaced)
        return field.text == "Hi. $original Bye."
    }

    @Test fun aPartThatKeepsItsWordsIsPassedOverWithoutTouchingTheField() {
        val field = field()
        val run = run()
        run.place(one, one, field)
        assertEquals(emptyList<String>(), field.calls)
        assertFalse(run.changed)
        assertEquals(PartPlace.Done, run.place(two, "The second.\n\n", field))
        assertEquals("Hi. ${one}The second.\n\n$three Bye.", field.text)
        assertEquals(PartPlace.Done, run.place(three, three, field))
        assertEquals("The last part waits in the selection.", three, field.selected())
        assertTrue(run.finish(field.from to field.to, field))
        assertTrue(undone(run, field))
    }

    @Test fun undoRestoresAllOfItAfterACancelInTheMiddle() {
        val field = field()
        val run = run()
        run.place(one, "The first.\n\n", field)
        assertTrue(run.finish(field.from to field.to, field))
        assertEquals(run.end to run.end, field.from to field.to)
        assertTrue(undone(run, field))
    }

    @Test fun nothingIsReplacedAfterSomeoneTouchedTheText() {
        val field = field()
        val run = run()
        run.place(one, "The first.\n\n", field)
        field.commit("x")
        val typed = field.text
        assertEquals(PartPlace.Changed, run.place(two, "The second.\n\n", field))
        assertFalse("Undo would put the old text over the new one.", run.finish(field.from to field.to, field))
        assertEquals(typed, field.text)
    }

    @Test fun aCursorThatOnlyMovedStillLeavesUndo() {
        val field = field()
        val run = run()
        run.place(one, "The first.\n\n", field)
        field.select(2, 2)
        assertEquals(PartPlace.Changed, run.place(two, "The second.\n\n", field))
        assertTrue(run.finish(2 to 2, field))
        assertTrue(undone(run, field))
    }

    @Test fun aFieldThatRefusesABackwardSelectionGetsAForwardOne() {
        val field = field().apply { forwardOnly = true }
        val run = run()
        assertEquals(PartPlace.Done, run.place(one, "The first.\n\n", field))
        assertEquals(two + three, field.selected())
        assertEquals(PartPlace.Done, run.place(two, "The second.\n\n", field))
        assertEquals("Hi. The first.\n\nThe second.\n\n$three Bye.", field.text)
    }

    @Test fun aFieldThatIgnoresSelectionsTakesOnlyTheWholeText() {
        val field = field().apply { stubborn = true }
        val before = field.text
        assertEquals(PartPlace.OnlyWhole, run().place(one, "The first.\n\n", field))
        assertEquals(before, field.text)
        assertEquals(original, field.selected())
        // A text of one part needs no selection of its own.
        val single = PartsInPlace(4, original, "Hi. ")
        assertEquals(PartPlace.Done, single.place(original, "All of it.", field))
        assertEquals("Hi. All of it. Bye.", field.text)
    }

    @Test fun theLogHasNumbersOnly() {
        val line = timingLine(CleanupTiming(loadMs = 812uL, ms = 5210uL, characters = 312u, read = 96u, written = 88u, threads = 4u, outcome = "used"))
        assertEquals("Cleanup piece: 5210 ms, 312 characters, 96 tokens read, 88 written, 4 threads, model load 812 ms, used", line)
    }
}
