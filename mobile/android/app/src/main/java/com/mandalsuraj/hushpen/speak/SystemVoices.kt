package com.mandalsuraj.hushpen.speak

import android.speech.tts.TextToSpeech
import java.util.Locale
import java.util.MissingResourceException

/** One voice of a downloaded voice model, as Android and other apps see it. */
data class SystemVoice(val model: String, val id: String, val label: String, val language: String) {
    /** Android keeps this name in its settings, so it never changes for a voice. */
    val name get() = "$model/$id"
    val locale: Locale get() = Locale.forLanguageTag(language)
}

/**
 * Finds a voice for what Android asks. Android names a language with the three-letter codes of [Locale.getISO3Language] and
 * [Locale.getISO3Country]. [chosen] is the voice of the Read Aloud page.
 */
class SystemVoices(val all: List<SystemVoice>, private val chosen: SystemVoice?, private val languages: Set<String>) {
    /** One of the answers of [TextToSpeech.isLanguageAvailable]. Data is missing for a language that a voice model could be downloaded for. */
    fun support(language: String, country: String): Int {
        val fits = all.filter { it.locale.iso3Language() == language }
        return when {
            fits.isEmpty() -> if (languages.any { Locale.forLanguageTag(it).iso3Language() == language }) TextToSpeech.LANG_MISSING_DATA else TextToSpeech.LANG_NOT_SUPPORTED
            country.isNotEmpty() && fits.any { it.locale.iso3Country() == country } -> TextToSpeech.LANG_COUNTRY_AVAILABLE
            else -> TextToSpeech.LANG_AVAILABLE
        }
    }

    fun named(name: String?) = all.firstOrNull { it.name == name }

    /** The chosen voice when it speaks [language], else the first that does, the one of the same [country] before others. */
    fun forLanguage(language: String, country: String): SystemVoice? {
        val fits = all.filter { it.locale.iso3Language() == language }
        val near = fits.filter { country.isNotEmpty() && it.locale.iso3Country() == country }
        return chosen?.takeIf { it in near } ?: chosen?.takeIf { it in fits && (near.isEmpty() || it.locale.country.isEmpty()) } ?: near.firstOrNull() ?: fits.firstOrNull()
    }

    /** What the answer to [TextToSpeech.Engine.ACTION_CHECK_TTS_DATA] lists, such as `eng-USA`. */
    fun installed(): List<String> = all.map { it.locale.dataName() }.distinct()

    fun missing(): List<String> = languages.map { Locale.forLanguageTag(it).dataName() }.distinct() - installed().toSet()
}

/** How fast to make the words and how fast to play them, in frames each second. A voice has no pitch of its own to set, so a higher pitch is the same audio played faster. */
data class Pace(val speed: Float, val rate: Int) {
    companion object {
        /** [speechRate] and [pitch] are Android's: 100 is normal. */
        fun of(speechRate: Int, pitch: Int, sampleRate: Int): Pace {
            val higher = (pitch / 100f).coerceIn(0.5f, 2f)
            return Pace((speechRate / 100f / higher).coerceIn(0.5f, 2f), (sampleRate * higher).toInt())
        }
    }
}

private fun Locale.dataName() = listOf(iso3Language(), iso3Country()).filter(String::isNotEmpty).joinToString("-")

/** Java throws for a code it has no three-letter form for. */
internal fun Locale.iso3Language(): String = try { isO3Language } catch (_: MissingResourceException) { "" }
internal fun Locale.iso3Country(): String = try { isO3Country } catch (_: MissingResourceException) { "" }
