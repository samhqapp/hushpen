package com.mandalsuraj.hushpen.ime

/** The key pages, as rows of key texts, and the alternates a long press offers. */
internal object KeyboardLayout {
    val Lower = listOf(row("qwertyuiop"), row("asdfghjkl"), row("zxcvbnm"))
    val Upper = Lower.map { keys -> keys.map(::upper) }
    val Numbers = listOf(row("1234567890"), row("-/:;()\$&@\""), row(".,?!'"))
    val More = listOf(row("[]{}#%^*+="), row("_\\|~<>€£¥•"), row(".,?!'"))

    /** The digit hinted on each key of the top letter row. */
    val Digits = Numbers[0]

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

    /** What a long press on [key] offers, first choice first. A number hint leads. */
    fun alternates(key: String, hint: String?): List<String> {
        val accents = Accents[key] ?: emptyList()
        return if (hint == null) accents else listOf(hint) + accents
    }

    private fun row(keys: String) = keys.map { it.toString() }

    // Kotlin upper cases ß to "SS", which is two letters on one key.
    private fun upper(key: String) = if (key == "ß") "ẞ" else key.uppercase()
}
