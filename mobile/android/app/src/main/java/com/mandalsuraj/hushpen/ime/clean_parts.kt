package com.mandalsuraj.hushpen.ime

/** What a text field does for [PartsInPlace]. */
internal interface PartsField {
    fun selected(): String?

    /** The cursor is at [end], which can be before [start]. */
    fun select(start: Int, end: Int): Boolean
    fun commit(text: String): Boolean
}

/** What became of one part: it is in its place, the text changed meanwhile, or this field only takes the whole text at once. */
enum class PartPlace { Done, Changed, OnlyWhole }

/**
 * A selected text whose parts get new words one after the other, while the parts that still wait stay selected. That
 * selection is the check: when it is another one, someone touched the text, and nothing more is replaced.
 */
internal class PartsInPlace(private val start: Int, val original: String, val before: String) {
    private val written = StringBuilder()
    private var read = 0

    /** Where the selection starts now, in [original] and in the field. Parts that keep their words do not move it. */
    private var shownRead = 0
    private var shownAt = start

    /** The whole text as it is in the field now. */
    val now get() = written.toString() + original.substring(read)
    val end get() = start + now.length
    val changed get() = now != original
    val selection get() = shownAt to shownAt + original.length - shownRead

    fun place(part: String, text: String, field: PartsField): PartPlace {
        if (!original.startsWith(part, read)) return PartPlace.Changed
        if (part == text) {
            take(part, text)
            return PartPlace.Done
        }
        if (field.selected() != original.substring(shownRead)) return PartPlace.Changed
        val at = start + written.length
        val (from, to) = selection
        val whole = at == from && part.length == to - from
        if (!whole && (!field.select(at, at + part.length) || field.selected() != part)) {
            field.select(from, to)
            return if (changed) PartPlace.Changed else PartPlace.OnlyWhole
        }
        if (!field.commit(text)) return PartPlace.Changed
        take(part, text)
        shownRead = read
        shownAt = start + written.length
        if (read < original.length) keepInView(field)
        return PartPlace.Done
    }

    /** An app scrolls to the end that is named last. That is where the next part gets its words. */
    private fun keepInView(field: PartsField) {
        val (from, to) = selection
        if (!field.select(to, from) || field.selected() != original.substring(read)) field.select(from, to)
    }

    private fun take(part: String, text: String) {
        read += part.length
        written.append(text)
    }

    /**
     * Puts the cursor behind the text, where Undo can take all of it back. False when that text is not there any more:
     * then the selection goes back to [current].
     */
    fun finish(current: Pair<Int, Int>, field: PartsField): Boolean {
        val untouched = if (shownRead == original.length) current == selection else field.selected() == original.substring(shownRead)
        if (untouched) return shownRead == original.length || field.select(end, end)
        if (field.select(start, end) && field.selected() == now) return field.select(end, end)
        if (current.first >= 0) field.select(current.first, current.second)
        return false
    }
}
