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

    /** Where each key put the cursor, until the app confirms it. */
    private val passed = ArrayDeque<Int>()
    private val replacements = ArrayDeque<Pair<Int, Int>>()

    /** False while the app may still refuse what the last keys did, such as an emoji too many for a full field. */
    val settled get() = passed.isEmpty()

    /** The cursor may already be somewhere else than the field said when it started. */
    var old = false
        private set

    /** [whole] when the text goes to the edge of the field, so there is no more to ask for. */
    private class Side(val text: String, val whole: Boolean) {
        /** An app can send less than there is, so a side that runs empty does not have to be at the [edge]. */
        fun rest(text: String, edge: Boolean = false) = Side(text, whole && (edge || text.isNotEmpty() || this.text.isEmpty()))
    }

    /** The text on one side of the cursor when enough of it is known: [reach] characters, or all there are. */
    fun before(reach: Int): String? = left.known(reach)
    fun after(reach: Int): String? = right.known(reach)

    private fun Side?.known(reach: Int) = this?.takeIf { it.whole || it.text.length >= reach }?.text

    /**
     * The app's answer to a question for [ASK] characters, asked when [change] was [since]. [chosen] is the length of
     * the text the app said is selected at the same time, so an old place can become the selection it really is.
     */
    fun learnBefore(answer: CharSequence?, since: Int, chosen: Int = 0) {
        if (since != change) return
        // All the text before the cursor is as long as its place, and a selection goes on from there.
        // shortcut: with ASK characters or more before it an old place stays until the app's next report, ask the app for the place when Undo fails there
        if (old && start >= 0 && answer != null && answer.length < ASK) {
            if (chosen > 0) open(answer.length, answer.length + chosen)
            else if (!selected) open(answer.length, answer.length)
        }
        left = side(answer)
    }

    fun learnAfter(answer: CharSequence?, since: Int) {
        if (since == change) right = side(answer)
    }

    /** Without a cursor position no later change can be noticed, so nothing is kept. */
    private fun side(answer: CharSequence?) = if (start < 0 || answer == null) null else Side(answer.toString(), answer.length < ASK)

    fun open(start: Int, end: Int, old: Boolean = false) {
        replacements.clear()
        reset(start, end, old)
    }

    /** A batch can be acknowledged after several more parts have already been placed. */
    fun placed(from: Int, to: Int) {
        val range = minOf(from, to) to maxOf(from, to)
        if (replacements.lastOrNull() != range) replacements.addLast(range)
        reset(from, to, false)
    }

    private fun reset(start: Int, end: Int, old: Boolean) {
        this.start = start
        this.end = end
        this.old = old
        change++
        doubt()
        passed.clear()
    }

    fun forget() = open(start, end, old)

    /** The text has to be asked for again. The cursor and what the app still has to confirm stay. */
    fun doubt() {
        left = null
        right = null
    }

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
        val at = (minOf(start, end) - units).coerceAtLeast(0)
        left = left?.let { it.rest(it.text.dropLast(units), edge = at == 0) }
        place(at)
    }

    /** The cursor went [units] on, or back when negative. A selection collapses to the side it goes to. */
    fun moved(units: Int) {
        val at = (if (units < 0) minOf(start, end) else maxOf(start, end)) + units
        val over = if (units < 0) left?.text?.takeLast(-units) else right?.text?.take(units)
        if (units < 0) {
            right = right?.takeIf { !selected && over != null }?.let { Side(over + it.text, it.whole) }
            left = left?.let { it.rest(it.text.dropLast(-units), edge = at == 0) }
        } else {
            left = left?.takeIf { !selected && over != null }?.let { Side(it.text + over, it.whole) }
            right = right?.let { it.rest(it.text.drop(units)) }
        }
        place(at)
    }

    private fun place(at: Int) {
        // An app reports only a cursor that moved. One that never reports must not fill the memory.
        if (at != start || at != end) passed.addLast(at)
        if (passed.size > MOST) passed.removeFirst()
        start = at
        end = at
        change++
    }

    /**
     * The app says where its cursor is. While it still works through fast typing, it names the places the keys went
     * through, and those say nothing new. Any other place means that someone moved the cursor, or that the app took
     * only a part of the text.
     */
    fun reported(newStart: Int, newEnd: Int) {
        if (replacements.isNotEmpty()) {
            val index = replacements.indexOf(minOf(newStart, newEnd) to maxOf(newStart, newEnd))
            if (index >= 0) {
                repeat(index + 1) { replacements.removeFirst() }
                return
            }
            replacements.clear()
        }
        val place = if (newStart == newEnd) passed.indexOf(newStart) else -1
        if (place >= 0) {
            repeat(place + 1) { passed.removeFirst() }
        } else if (newStart != start || newEnd != end) {
            open(newStart, newEnd)
        }
    }

    companion object {
        const val ASK = 256

        /** The longest emoji are flags and families of a dozen or more units. */
        const val CHARACTER = 24
        private const val MOST = 64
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

/** Whether a wrong count of units could cut a character of this [text] in half. */
internal fun hasLongCharacters(text: String) = text.any { it.isSurrogate() || it.code == EMOJI_LOOK }

private const val FIRST_EMOJI = 0x1F000
private const val EMOJI_LOOK = 0xFE0F
