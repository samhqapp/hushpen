package com.mandalsuraj.hushpen.ime

import android.content.Context
import android.text.InputType
import android.view.inputmethod.EditorInfo
import android.view.textservice.SentenceSuggestionsInfo
import android.view.textservice.SpellCheckerSession
import android.view.textservice.SpellCheckerSession.SpellCheckerSessionListener
import android.view.textservice.SuggestionsInfo
import android.view.textservice.TextInfo
import android.view.textservice.TextServicesManager

internal const val OFFERS = 3

/** The word the cursor stands at, or empty. A number or a sign ends it. */
internal fun wordAtEnd(before: String): String = before.takeLastWhile { it.isLetter() || it == '\'' || it == '\u2019' }.trimStart('\'', '\u2019')

/** Whether a field may offer words. A password, an address, a field that says no and a private one do not. */
internal fun suggestable(inputType: Int, imeOptions: Int): Boolean {
    if (inputType and InputType.TYPE_MASK_CLASS != InputType.TYPE_CLASS_TEXT) return false
    if (inputType and InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS != 0) return false
    val variation = inputType and InputType.TYPE_MASK_VARIATION
    if (variation == InputType.TYPE_TEXT_VARIATION_URI || variation == InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS ||
        variation == InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS || variation == InputType.TYPE_TEXT_VARIATION_FILTER
    ) {
        return false
    }
    return !EditorTraits.password(inputType) && imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING == 0
}

/** The words of the phone's spell checker for one word at a time. A phone without a spell checker offers none. */
internal class WordOffers(private val context: Context, private val offer: (String, List<String>) -> Unit) : SpellCheckerSessionListener {
    private var session: SpellCheckerSession? = null
    private var asked = ""
    private var number = 0

    fun ask(word: String) {
        if (word == asked) return
        asked = word
        number++
        offer(word, emptyList())
        if (word.length < 2) return
        if (session == null) {
            session = context.getSystemService(TextServicesManager::class.java)?.newSpellCheckerSession(null, null, this, true)
        }
        session?.getSentenceSuggestions(arrayOf(TextInfo(word, 0, number)), OFFERS)
    }

    fun close() {
        session?.close()
        session = null
        asked = ""
    }

    override fun onGetSuggestions(results: Array<out SuggestionsInfo>?) = Unit

    override fun onGetSentenceSuggestions(results: Array<out SentenceSuggestionsInfo>?) {
        val answer = results?.firstOrNull()?.takeIf { it.suggestionsCount > 0 }?.getSuggestionsInfoAt(0) ?: return
        // An answer for a word that is gone by now says nothing.
        if (answer.sequence != number) return
        val words = (0 until answer.suggestionsCount.coerceAtLeast(0)).map(answer::getSuggestionAt)
        offer(asked, words.filter { it != asked }.distinct().take(OFFERS))
    }
}
