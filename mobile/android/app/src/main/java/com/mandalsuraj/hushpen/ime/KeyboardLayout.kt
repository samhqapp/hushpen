package com.mandalsuraj.hushpen.ime

/** What a key types, without and with shift. */
internal data class KeyText(val low: String, val high: String = low)

internal class LetterPage(rows: List<List<String>>) {
    val rows: List<List<KeyText>> = rows.map { keys -> keys.map { KeyText(it, KeyboardLayout.upper(it)) } }
}

/** A row of an iPad keyboard. The [signs] stand over the keys, and pulling a key down types its sign. */
internal class PadRow(val keys: List<KeyText>, val signs: List<String> = emptyList())

/** What a held key offers. [start] sits over the key and is typed when the finger lifts without moving. */
internal class Choices(val items: List<String>, val start: Int) {
    /** Long lists use two rows, the first one at the bottom, near the key. */
    val columns = if (items.size > MAX_COLUMNS) (items.size + 1) / 2 else items.size
    val rows = (items.size + columns - 1) / columns

    /** The choice in a cell. Past the last item of a short row, the last one stays chosen. */
    fun at(column: Int, rowFromBottom: Int): Int =
        (rowFromBottom.coerceIn(0, rows - 1) * columns + column.coerceIn(0, columns - 1)).coerceAtMost(items.lastIndex)

    private companion object {
        const val MAX_COLUMNS = 11
    }
}

internal object KeyboardLayout {
    private val Qwerty = LetterPage(listOf(row("qwertyuiop"), row("asdfghjkl"), row("zxcvbnm")))
    private val Qwertz = LetterPage(listOf(row("qwertzuiop"), row("asdfghjkl"), row("yxcvbnm")))
    private val Azerty = LetterPage(listOf(row("azertyuiop"), row("qsdfghjklm"), row("wxcvbn'")))
    val Numbers = listOf(row("1234567890"), row("-/:;()\$&@\""), row(".,?!'"))
    val More = listOf(row("[]{}#%^*+="), row("_\\|~<>€£¥•"), row(".,?!'"))
    val Digits = Numbers[0]
    val NumberRow = plain(Digits)
    private val MiddleSymbols = row("@#\$_&-+()/")
    private val BottomSymbols = row("*\"':;!?")

    // Read off an iPad's keyboard. A French middle row has ten letters, so the last sign is only for it.
    private val PadSigns = listOf(Digits, row("@#\$&*()'\"_"), row("%-+=/;:!?"))
    private val PadNumbers = listOf(row("@#\$&*()'\""), row("%-+=/;:,."))
    private val PadMore = listOf(row("€£¥_^[]{}"), row("§|~…\\<>!?"))
    val PadStops = plain(row(",."))

    fun letters(layout: KeyLayout) = when (layout) {
        KeyLayout.Qwerty -> Qwerty
        KeyLayout.Qwertz -> Qwertz
        KeyLayout.Azerty -> Azerty
    }

    /** The letters of an iPad. With a number row over them the first row needs no digits of its own. */
    fun pad(letters: LetterPage, digits: Boolean): List<PadRow> = letters.rows.mapIndexed { index, keys ->
        PadRow(if (index == 2) keys + PadStops else keys, if (index == 0 && !digits) emptyList() else PadSigns[index])
    }

    /** The signs of an iPad: digits, then two rows. With a number row over them the digits make room for more signs. */
    fun padSigns(more: Boolean, numberRow: Boolean): List<PadRow> = listOf(
        PadRow(if (numberRow) plain(More[if (more) 1 else 0]) else NumberRow),
        if (more) PadRow(plain(PadMore[0])) else PadRow(plain(PadNumbers[0]), PadMore[0]),
        if (more) PadRow(plain(PadMore[1])) else PadRow(plain(PadNumbers[1]), PadMore[1]),
    )

    private fun plain(keys: List<String>) = keys.map { KeyText(it) }

    fun hint(row: Int, index: Int, digits: Boolean, symbols: Boolean): String? = when (row) {
        0 -> if (digits) Digits.getOrNull(index) else null
        1 -> if (symbols) MiddleSymbols.getOrNull(index) else null
        else -> if (symbols) BottomSymbols.getOrNull(index) else null
    }

    /** Read off Apple's iOS 27 keyboard, left to right, with the letter itself in its place. */
    private val LowerRows = mapOf(
        "a" to "aàáâäǎæãåāăą",
        "c" to "cçćčċ",
        "d" to "dďð",
        "e" to "ëéeèêěẽēėę",
        "g" to "gğġ",
        "h" to "hħ",
        "i" to "įıīĩïíìiîǐ",
        "k" to "ķk",
        "l" to "ľļłl",
        "n" to "ňņńñn",
        "o" to "őōõøœǒöóòoô",
        "r" to "rř",
        "s" to "sßşșśš",
        "t" to "tțťþ",
        "u" to "ųůűũüúùuûǔū",
        "w" to "wŵ",
        "y" to "ÿŷýy",
        "z" to "zźžż",
    ).mapValues { (_, keys) -> row(keys) }

    private val Rows: Map<String, List<String>> = LowerRows +
        LowerRows.map { (key, keys) -> upper(key) to keys.map(::upper) } +
        mapOf(
            "0" to "°0",
            "-" to "-–—•",
            "/" to "/\\",
            "\$" to "₹₽¥€\$¢£₩",
            "&" to "&§",
            "\"" to "«»„“”\"",
            "." to ".…",
            "?" to "?¿",
            "!" to "!¡",
            "'" to "`‘’'",
            "%" to "%‰",
        ).mapValues { (_, keys) -> row(keys) }

    /** With a hint on the key, the hint takes the place over the key and the letter moves beside it. */
    fun choices(key: String, hint: String? = null): Choices? {
        val row = Rows[key]
        if (hint == null) return row?.let { Choices(it, it.indexOf(key)) }
        val items = row ?: listOf(key)
        val at = items.indexOf(key)
        return Choices(items.subList(0, at) + hint + items.subList(at, items.size), at)
    }

    private fun row(keys: String) = keys.map { it.toString() }

    fun upper(key: String) = when (key) {
        "ß" -> "ẞ"
        "ı" -> "İ"
        else -> key.uppercase()
    }
}
