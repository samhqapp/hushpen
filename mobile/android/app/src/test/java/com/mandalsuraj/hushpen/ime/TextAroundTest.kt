package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TextAroundTest {
    @Test fun aRestartWithAnOldCursorRecoversTheSelectionWithoutOverwritingANewerReport() {
        val text = TextAround()
        text.reported(7, 61)
        text.open(0, 0, old = true)
        assertTrue(text.old)
        val before = text.change
        text.learnBefore("Hello. ", before, chosen = 54)
        assertEquals(7 to 61, text.start to text.end)
        assertFalse(text.old)
        text.reported(12, 12)
        text.learnBefore("Hello. ", before, chosen = 54)
        assertEquals(12 to 12, text.start to text.end)
    }

    @Test fun latePartsCannotRewindTheNextPartOrInvalidateUndo() {
        val text = TextAround()
        text.open(0, 30)
        text.placed(10, 30)
        text.placed(20, 30)
        text.reported(30, 10)
        assertEquals(20, text.start)
        text.placed(31, 31)
        text.reported(20, 30)
        assertEquals(31, text.start)
        assertFalse(text.selected)
        text.reported(31, 31)
        text.reported(10, 30)
        assertTrue(text.selected)
    }

    @Test fun aCoalescedReportRetiresAllEarlierParts() {
        val text = TextAround()
        text.placed(10, 30)
        text.placed(20, 30)
        text.placed(30, 30)
        text.reported(30, 30)
        text.reported(10, 30)
        assertEquals(10, text.start)
    }

    private fun around(before: String, after: String = "", at: Int = before.length) = TextAround().apply {
        open(at, at)
        learnBefore(before, change)
        learnAfter(after, change)
    }

    @Test
    fun keysAreFollowedWithoutAskingTheApp() {
        val text = around("Hello", " there")
        text.typed(",")
        text.typed(" ")
        assertEquals("Hello, ", text.before(64))
        text.deleted(2)
        assertEquals("Hello", text.before(64))
        assertEquals(5, text.start)
        text.moved(-2)
        assertEquals("Hel", text.before(64))
        assertEquals("lo there", text.after(64))
        text.moved(3)
        assertEquals("Hello ", text.before(64))
        assertEquals("there", text.after(64))
        assertEquals(6, text.end)
    }

    @Test
    fun placesOnTheWayOfFastTypingSayNothingNew() {
        val text = around("ab")
        assertTrue(text.settled)
        repeat(3) { text.typed("c") }
        text.reported(3, 3)
        assertFalse("The app still has two keys to do.", text.settled)
        text.reported(5, 5)
        assertTrue("An app can skip a place.", text.settled)
        assertEquals("abccc", text.before(64))
        assertEquals(5, text.start)
        // Forth, back and forth: the same place twice.
        text.typed("d")
        text.deleted(1)
        text.typed("e")
        listOf(6, 5, 6).forEach { text.reported(it, it) }
        assertTrue(text.settled)
        assertEquals("abccce", text.before(64))
    }

    @Test
    fun aFullFieldThatSaysNothingIsAskedBeforeADeletion() {
        val text = around("abcd")
        text.typed("👍")
        assertFalse(text.settled)
        text.doubt()
        assertNull(text.before(1))
        text.learnBefore("abcd", text.change)
        text.deleted(1)
        text.reported(3, 3)
        assertNull("The cursor was at 4, not behind the emoji.", text.before(1))
        assertEquals(3, text.start)
        assertTrue(text.settled)
    }

    @Test
    fun aChangeFromOutsideIsAskedForAgain() {
        val tapped = around("Hello")
        tapped.reported(2, 2)
        assertNull(tapped.before(1))
        assertEquals(2, tapped.start)

        val early = around("Hello")
        early.typed("!")
        early.typed("!")
        // The person tapped at the start before the app had seen both keys.
        early.reported(0, 0)
        assertNull(early.before(1))

        val selected = around("Hello")
        selected.reported(0, 5)
        assertEquals(true, selected.selected)
        selected.learnBefore("", selected.change)
        selected.typed("x")
        assertEquals("x", selected.before(64))
        assertEquals(1, selected.end)
    }

    @Test
    fun aFieldThatStartsAgainWithAnOldPlaceIsCorrectedByItsText() {
        // Up to Android 12, when an app sets a text and when it clears one: the right place comes first, the old one after it.
        for ((now, old) in listOf("Previous text" to 0, "" to 13)) {
            val text = TextAround().apply { reported(now.length, now.length); open(old, old, old = true) }
            text.learnBefore(now, text.change)
            assertEquals(now.length, text.start)
            text.typed("!")
            text.reported(now.length + 1, now.length + 1)
            assertEquals("$now!", text.before(64))
        }
        val selected = TextAround().apply { open(3, 8, old = true) }
        selected.learnBefore("abc", selected.change)
        assertTrue(selected.selected)
        // The app selected text right after it set it: the selection comes first, the old cursor after it (#336).
        for ((now, chosen) in listOf("Hello. " to 5, "" to 12)) {
            val restarted = TextAround().apply { reported(now.length, now.length + chosen); open(0, 0, old = true) }
            assertFalse(restarted.selected)
            restarted.learnBefore(now, restarted.change, chosen)
            assertTrue("The selection is back: $now", restarted.selected)
            assertEquals(now.length, restarted.start)
            assertEquals(now.length + chosen, restarted.end)
            assertFalse(restarted.old)
        }
        val cursor = TextAround().apply { open(0, 0, old = true) }
        cursor.learnBefore("Hello. ", cursor.change, chosen = 0)
        assertFalse("Without selected text the place stays a cursor.", cursor.selected)
        assertEquals(7, cursor.start)
        val silent = TextAround().apply { open(-1, -1, old = true) }
        silent.learnBefore("abc", silent.change)
        assertEquals("An app without a cursor gets none.", -1, silent.start)
    }

    @Test
    fun aPieceThatTheAppRefusedIsNoticed() {
        // The field had room for two more letters, not for the emoji behind them.
        val text = around("ab")
        text.typed("cd👍")
        text.reported(4, 4)
        assertNull(text.before(1))
        assertEquals(4, text.start)
    }

    @Test
    fun anAppMaySendLessThanThereIs() {
        val text = around("one two", " three", at = 300)
        text.moved(6)
        assertNull("More can follow on the right.", text.after(1))
        text.moved(-13)
        assertNull("The cursor is not at the start yet.", text.before(1))
        text.learnAfter("", text.change)
        assertEquals("", text.after(1))
        val short = around("ab")
        short.deleted(2)
        assertEquals("At the start nothing is before the cursor.", "", short.before(1))
    }

    @Test
    fun anAnswerThatComesAfterTheNextKeyIsDropped() {
        val text = TextAround().apply { open(3, 3) }
        val asked = text.change
        text.typed("d")
        text.learnBefore("abc", asked)
        assertNull(text.before(1))
        text.learnBefore("abcd", text.change)
        assertEquals("abcd", text.before(64))
    }

    @Test
    fun aPieceOfALongTextRunsOut() {
        val text = around("x".repeat(TextAround.ASK), at = 5000)
        assertEquals(TextAround.ASK, text.before(64)?.length)
        text.deleted(TextAround.ASK - 10)
        assertNull(text.before(64))
        assertEquals(10, text.before(10)?.length)
    }

    @Test
    fun anAppWithoutACursorIsAskedEveryTime() {
        val text = TextAround().apply { open(-1, -1) }
        text.learnBefore("abc", text.change)
        assertNull(text.before(1))
        text.typed("d")
        assertEquals(-1, text.start)
    }

    @Test
    fun stepsAndBackspacesTakeWholeCharacters() {
        assertEquals(2, cursorMove("👍b", 1))
        assertEquals(3, cursorMove("👍b", 5))
        assertEquals(-2, cursorMove("a👍", -1))
        assertEquals(-1, cursorMove("a", -4))
        assertEquals(0, cursorMove("", 1))
        assertEquals("👍", lastCharacter("ok 👍"))
        assertEquals("d", lastCharacter("word"))
        assertEquals("An accent goes before its letter.", "\u0301", lastCharacter("e\u0301"))
        assertEquals("", lastCharacter(""))
        assertTrue(hasLongCharacters("I ❤️ it") && hasLongCharacters("👍"))
        assertFalse(hasLongCharacters("Grüße, 你好"))
    }
}
