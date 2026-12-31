package com.mandalsuraj.hushpen.speak

import android.speech.tts.TextToSpeech
import com.mandalsuraj.hushpen.movedNotice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SystemVoicesTest {
    private val heart = SystemVoice("kokoro-82m-int8", "af_heart", "Heart", "en-US")
    private val bella = SystemVoice("kokoro-82m-int8", "af_bella", "Bella", "en-US")
    private val george = SystemVoice("kokoro-82m-int8", "bm_george", "George", "en-GB")
    private val lena = SystemVoice("neutts-mini-1-q8_0", "lena", "Lena (German, female)", "de")
    private val languages = setOf("en-US", "de", "fr")

    @Test fun aLanguageIsThereMissingOrUnknown() {
        val voices = SystemVoices(listOf(heart, george, lena), heart, languages)
        assertEquals(TextToSpeech.LANG_COUNTRY_AVAILABLE, voices.support("eng", "GBR"))
        assertEquals(TextToSpeech.LANG_AVAILABLE, voices.support("eng", "AUS"))
        assertEquals(TextToSpeech.LANG_AVAILABLE, voices.support("deu", "DEU"))
        assertEquals(TextToSpeech.LANG_MISSING_DATA, voices.support("fra", "FRA"))
        assertEquals(TextToSpeech.LANG_NOT_SUPPORTED, voices.support("hin", "IND"))
        assertEquals(TextToSpeech.LANG_NOT_SUPPORTED, voices.support("", ""))
        assertEquals(TextToSpeech.LANG_MISSING_DATA, SystemVoices(emptyList(), null, languages).support("eng", "USA"))
    }

    @Test fun theChosenVoiceSpeaksItsLanguageAndAnotherCountryGetsItsOwn() {
        val voices = SystemVoices(listOf(heart, bella, george, lena), bella, languages)
        assertEquals(bella, voices.forLanguage("eng", "USA"))
        assertEquals(bella, voices.forLanguage("eng", ""))
        assertEquals(bella, voices.forLanguage("eng", "AUS"))
        assertEquals(george, voices.forLanguage("eng", "GBR"))
        assertEquals(lena, voices.forLanguage("deu", "AUT"))
        assertNull(voices.forLanguage("fra", "FRA"))
    }

    @Test fun aNameFindsItsVoice() {
        val voices = SystemVoices(listOf(heart, george), heart, languages)
        assertEquals(george, voices.named("kokoro-82m-int8/bm_george"))
        assertNull(voices.named(null))
        assertNull(voices.named("bm_george"))
    }

    @Test fun theDataListHasEachLanguageOnce() {
        val voices = SystemVoices(listOf(heart, bella, george, lena), heart, languages)
        assertEquals(listOf("eng-USA", "eng-GBR", "deu"), voices.installed())
        assertEquals(listOf("fra"), voices.missing())
    }

    @Test fun aHigherPitchPlaysFasterAndKeepsTheSpeed() {
        assertEquals(Pace(1f, 24_000), Pace.of(100, 100, 24_000))
        assertEquals(Pace(1.5f, 24_000), Pace.of(150, 100, 24_000))
        assertEquals(Pace(0.5f, 48_000), Pace.of(100, 200, 24_000))
        assertEquals(Pace(2f, 24_000), Pace.of(600, 100, 24_000))
    }

    @Test fun theSampleTakesBothCodesAndFallsBackToEnglish() {
        assertEquals(sampleFor("de"), sampleFor("deu"))
        assertEquals("Hallo! So liest Hushpen deinen Text vor.", sampleFor("de"))
        assertEquals(sampleFor("en"), sampleFor("hin"))
    }

    @Test fun theNoticeNamesTheNewModelAndTheOldFileOnlyWhenTheyAreThere() {
        assertEquals("Your speech model was too slow to load on phones and tablets, so Hushpen no longer offers it. Hushpen now uses Cohere. The old file is still in Storage, where you can delete it.", movedNotice("Cohere", true))
        assertEquals("Your speech model was too slow to load on phones and tablets, so Hushpen no longer offers it. Choose another one in Models.", movedNotice(null, false))
    }
}
