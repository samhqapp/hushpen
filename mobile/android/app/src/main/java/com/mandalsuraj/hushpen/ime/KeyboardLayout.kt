package com.mandalsuraj.hushpen.ime

internal class LetterPage(val rows: List<List<String>>) {
    val upper: List<List<String>> = rows.map { keys -> keys.map(KeyboardLayout::upper) }
}

internal object KeyboardLayout {
    private val Qwerty = LetterPage(listOf(row("qwertyuiop"), row("asdfghjkl"), row("zxcvbnm")))
    private val Qwertz = LetterPage(listOf(row("qwertzuiop"), row("asdfghjkl"), row("yxcvbnm")))
    private val Azerty = LetterPage(listOf(row("azertyuiop"), row("qsdfghjklm"), row("wxcvbn'")))
    val Lower = Qwerty.rows
    val Upper = Qwerty.upper
    val Numbers = listOf(row("1234567890"), row("-/:;()\$&@\""), row(".,?!'"))
    val More = listOf(row("[]{}#%^*+="), row("_\\|~<>€£¥•"), row(".,?!'"))
    val Digits = Numbers[0]
    private val MiddleSymbols = row("@#\$_&-+()/")
    private val BottomSymbols = row("*\"':;!?")

    fun letters(layout: KeyLayout) = when (layout) {
        KeyLayout.Qwerty -> Qwerty
        KeyLayout.Qwertz -> Qwertz
        KeyLayout.Azerty -> Azerty
    }

    fun hint(row: Int, index: Int, digits: Boolean, symbols: Boolean): String? = when (row) {
        0 -> if (digits) Digits.getOrNull(index) else null
        1 -> if (symbols) MiddleSymbols.getOrNull(index) else null
        else -> if (symbols) BottomSymbols.getOrNull(index) else null
    }

    private val LowerAccents = mapOf(
        "a" to row("àáâäæãåā"),
        "e" to row("èéêëēėę"),
        "i" to row("îïíīįì"),
        "o" to row("ôöòóœøōõ"),
        "u" to row("ûüùúū"),
        "c" to row("çćč"),
        "n" to row("ñń"),
        "s" to row("ßśš"),
        "y" to row("ÿ"),
        "z" to row("žźż"),
        "l" to row("ł"),
    )

    private val Accents: Map<String, List<String>> = LowerAccents +
        LowerAccents.map { (key, values) -> upper(key) to values.map(::upper) } +
        mapOf(
            "." to row("…"),
            "-" to row("–—•"),
            "?" to row("¿"),
            "!" to row("¡"),
            "'" to row("’‘`"),
            "\"" to row("”“„»«"),
            "/" to row("\\"),
            "\$" to row("₹€£¥₩¢"),
            "&" to row("§"),
            "%" to row("‰"),
            "0" to row("°"),
        )

    fun alternates(key: String, hint: String?): List<String> {
        val accents = Accents[key] ?: emptyList()
        return if (hint == null) accents else listOf(hint) + accents
    }

    private fun row(keys: String) = keys.map { it.toString() }

    fun upper(key: String) = if (key == "ß") "ẞ" else key.uppercase()
}
