package com.mandalsuraj.hushpen.ime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TextAroundTest {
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
        repeat(3) { text.typed("c") }
        text.reported(2, 2, 3, 3)
        text.reported(3, 3, 4, 4)
        text.reported(4, 4, 5, 5)
        assertEquals("abccc", text.before(64))
        assertEquals(5, text.start)
    }

    @Test
    fun aChangeFromOutsideIsAskedForAgain() {
        val tapped = around("Hello")
        tapped.reported(5, 5, 2, 2)
        assertNull(tapped.before(1))
        assertEquals(2, tapped.start)

        val early = around("Hello")
        early.typed("!")
        early.typed("!")
        // The person tapped at the start before the app had seen both keys.
        early.reported(6, 6, 0, 0)
        assertNull(early.before(1))

        val selected = around("Hello")
        selected.reported(5, 5, 0, 5)
        assertEquals(true, selected.selected)
        selected.learnBefore("", selected.change)
        selected.typed("x")
        assertEquals("x", selected.before(64))
        assertEquals(1, selected.end)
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
    }
}
