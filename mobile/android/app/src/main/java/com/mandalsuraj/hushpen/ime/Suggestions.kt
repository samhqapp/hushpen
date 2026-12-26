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

internal fun atWordEnd(before: String, after: CharSequence, word: String): Boolean =
    wordAtEnd(before) == word && (after.isEmpty() || after.first().isWhitespace()) &&
        (before.length == word.length || before.getOrNull(before.length - word.length - 1)?.isWhitespace() == true)

/** A list of alternatives alone is not permission to rewrite the word. */
internal fun correctionFor(word: String, first: String?, attributes: Int): String? {
    val required = SuggestionsInfo.RESULT_ATTR_LOOKS_LIKE_TYPO or SuggestionsInfo.RESULT_ATTR_HAS_RECOMMENDED_SUGGESTIONS
    if (attributes and required != required || attributes and SuggestionsInfo.RESULT_ATTR_IN_THE_DICTIONARY != 0) return null
    if (word.length !in 2 until WORD_LOOKBACK || !word.all(Char::isLowerCase)) return null
    return first?.takeIf { it.length in 1 until WORD_LOOKBACK && it != word && it.all(Char::isLetter) }
}

/** The words of the phone's spell checker for one word at a time. A phone without a spell checker offers none. */
internal class WordOffers(private val context: Context, private val offer: (String, List<String>) -> Unit) : SpellCheckerSessionListener {
    private var session: SpellCheckerSession? = null
    private var asked = ""
    private var number = 0
    var correction: String? = null
        private set

    fun ask(word: String) {
        if (word == asked) return
        asked = word
        correction = null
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
        correction = null
        number++
    }

    override fun onGetSuggestions(results: Array<out SuggestionsInfo>?) = Unit

    override fun onGetSentenceSuggestions(results: Array<out SentenceSuggestionsInfo>?) {
        val sentence = results?.firstOrNull()?.takeIf { it.suggestionsCount > 0 } ?: return
        val answer = sentence.getSuggestionsInfoAt(0) ?: return
        // An answer for a word that is gone by now says nothing.
        if (answer.sequence != number) return
        val words = (0 until answer.suggestionsCount.coerceAtLeast(0)).map(answer::getSuggestionAt)
        correction = if (sentence.getOffsetAt(0) == 0 && sentence.getLengthAt(0) == asked.length) {
            correctionFor(asked, words.firstOrNull(), answer.suggestionsAttributes)
        } else null
        offer(asked, words.filter { it != asked }.distinct().take(OFFERS))
    }
}
