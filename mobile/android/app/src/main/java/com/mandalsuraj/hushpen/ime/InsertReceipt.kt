package com.mandalsuraj.hushpen.ime

internal data class InsertReceipt(
    val text: String,
    val end: Int,
    val before: String,
    val replaced: String = "",
    val redo: Boolean = false,
) {
    fun reversed() = InsertReceipt(replaced, end - text.length + replaced.length, before, text, !redo)

    fun matches(selectionStart: Int, selectionEnd: Int, surrounding: String): Boolean =
        selectionStart == end && selectionEnd == end && surrounding == before + text
}
