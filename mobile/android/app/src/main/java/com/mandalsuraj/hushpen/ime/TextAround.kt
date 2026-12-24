package com.mandalsuraj.hushpen.ime

import java.text.BreakIterator

/**
 * The cursor and the text around it, followed by the keyboard itself. An app answers as late as it likes, and a
 * keyboard that asks it stands still until then. So this asks once, and again only after a change that did not
 * come from a key.
 */
internal class TextAround {
    var start = -1
        private set
    var end = -1
        private set
    val selected get() = start != end

    /** Counts the changes, so an answer that comes after the next key is not taken for the truth. */
    var change = 0
        private set
    private var left: Side? = null
    private var right: Side? = null

    /** [whole] when the text goes to the edge of the field, so there is no more to ask for. */
    private class Side(val text: String, val whole: Boolean)

    /** The text on one side of the cursor when enough of it is known: [reach] characters, or all there are. */
    fun before(reach: Int): String? = left.known(reach)
    fun after(reach: Int): String? = right.known(reach)

    private fun Side?.known(reach: Int) = this?.takeIf { it.whole || it.text.length >= reach }?.text

    /** The app's answer to a question for [ASK] characters, asked when [change] was [since]. */
    fun learnBefore(answer: CharSequence?, since: Int) {
        if (since == change) left = side(answer)
    }

    fun learnAfter(answer: CharSequence?, since: Int) {
        if (since == change) right = side(answer)
    }

    /** Without a cursor position no later change can be noticed, so nothing is kept. */
    private fun side(answer: CharSequence?) = if (start < 0 || answer == null) null else Side(answer.toString(), answer.length < ASK)

    fun open(start: Int, end: Int) {
        this.start = start
        this.end = end
        change++
        left = null
        right = null
    }

    fun forget() = open(start, end)

    /** New text took the place of the selection. */
    fun typed(text: String) {
        if (start < 0) return forget()
        left = left?.let { side ->
            val all = side.text + text
            if (all.length > ASK * 2) Side(all.takeLast(ASK), false) else Side(all, side.whole)
        }
        place(minOf(start, end) + text.length)
    }

    fun deleted(units: Int) {
        if (start < 0) return forget()
        left = left?.let { Side(it.text.dropLast(units), it.whole) }
        place((minOf(start, end) - units).coerceAtLeast(0))
    }

    /** The cursor went [units] on, or back when negative. A selection collapses to the side it goes to. */
    fun moved(units: Int) {
        val from = if (units < 0) minOf(start, end) else maxOf(start, end)
        val passed = if (units < 0) left?.text?.takeLast(-units) else right?.text?.take(units)
        if (units < 0) {
            right = right?.takeIf { !selected && passed != null }?.let { Side(passed + it.text, it.whole) }
            left = left?.let { Side(it.text.dropLast(-units), it.whole) }
        } else {
            left = left?.takeIf { !selected && passed != null }?.let { Side(it.text + passed, it.whole) }
            right = right?.let { Side(it.text.drop(units), it.whole) }
        }
        place(from + units)
    }

    private fun place(at: Int) {
        start = at
        end = at
        change++
    }

    /**
     * The app says where its cursor is. While it still works through fast typing, it names the places on the way
     * to the expected one, and those say nothing new. Everything else is a change from outside.
     */
    fun reported(oldStart: Int, oldEnd: Int, newStart: Int, newEnd: Int) {
        if (newStart == start && newEnd == end) return
        val late = oldStart != start || oldEnd != end
        if (late && newStart == newEnd && !selected && newStart in minOf(oldStart, start)..maxOf(oldStart, start)) return
        open(newStart, newEnd)
    }

    companion object {
        const val ASK = 256

        /** The longest emoji are flags and families of a dozen or more units. */
        const val CHARACTER = 24
    }
}

/** How far the cursor goes for [steps] characters into the [text] beside it. An emoji or a letter with its accent is one step. */
internal fun cursorMove(text: String, steps: Int): Int {
    val marks = BreakIterator.getCharacterInstance().apply { setText(text) }
    if (steps < 0) marks.last()
    val to = marks.next(steps)
    if (steps < 0) return (if (to == BreakIterator.DONE) 0 else to) - text.length
    return if (to == BreakIterator.DONE) text.length else to
}

/** What one backspace takes away: a whole emoji, and otherwise one code point, so an accent goes before its letter. */
internal fun lastCharacter(text: String): String {
    if (text.isEmpty()) return ""
    val cluster = text.substring(text.length + cursorMove(text, -1))
    val emoji = cluster.codePoints().anyMatch { it >= FIRST_EMOJI || it == EMOJI_LOOK }
    return if (emoji) cluster else cluster.substring(cluster.offsetByCodePoints(cluster.length, -1))
}

private const val FIRST_EMOJI = 0x1F000
private const val EMOJI_LOOK = 0xFE0F
