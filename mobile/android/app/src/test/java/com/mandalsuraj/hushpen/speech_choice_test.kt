package com.mandalsuraj.hushpen

import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.screens.foldedPacks
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SpeechChoiceTest {
    private fun speech(id: String, ready: Boolean = false, recommended: Boolean = false) =
        Model(id, id, ModelKind.SPEECH, 1u, recommended, if (ready) ModelStatus.READY else ModelStatus.MISSING)

    private val tiny = speech("tinyasr-en", recommended = true)

    @Test fun aNewPhoneStartsWithTheRecommendedModel() {
        assertEquals("tinyasr-en", unsavedSpeech(listOf(speech("base-q5_1"), tiny, speech("cohere-transcribe-2-nano-q8_0")))?.id)
        assertNull(unsavedSpeech(listOf(Model("system", "System model", ModelKind.SYSTEM_CLEANUP, 0u, true, ModelStatus.SYSTEM))))
    }

    @Test fun aModelThatAnEarlierVersionDownloadedStaysInUse() {
        val nano = speech("cohere-transcribe-2-nano-q8_0", ready = true)
        val parakeet = speech("parakeet-v3-q4_k", ready = true)
        val base = speech("base-q5_1", ready = true)
        assertEquals(nano.id, unsavedSpeech(listOf(tiny, base, parakeet, nano))?.id)
        assertEquals(parakeet.id, unsavedSpeech(listOf(tiny, parakeet, base))?.id)
        assertEquals(base.id, unsavedSpeech(listOf(tiny, base))?.id)
    }

    @Test fun onlyPacksNobodyAskedForWaitBehindTheirRow() {
        val models = listOf(
            tiny, speech("tinyasr-fr"), speech("tinyasr-hi", ready = true), speech("tinyasr-ja"),
            Model("tinyasr-ko", "TinyASR", ModelKind.SPEECH, 1u, false, ModelStatus.DAMAGED), speech("base-q5_1"),
        )
        assertEquals(listOf("tinyasr-fr"), foldedPacks(models, "tinyasr-ja").map { it.id })
    }

    @Test fun aLanguageChangesOnlyBetweenDownloadedTinyAsrPacks() {
        val packs = mapOf("tinyasr-en" to listOf("en"), "tinyasr-hi" to listOf("hi", "mr", "ur"))
        assertEquals("tinyasr-hi", packFor("mr", "tinyasr-en", packs))
        assertEquals("tinyasr-en", packFor("en", "tinyasr-hi", packs))
        assertNull("The pack in use has it.", packFor("ur", "tinyasr-hi", packs))
        assertNull("No downloaded pack has it.", packFor("de", "tinyasr-en", packs))
        assertNull("Auto keeps the pack.", packFor(DictationPrefs.AUTO, "tinyasr-en", packs))
        assertNull("Another model was chosen by the person.", packFor("hi", "cohere-transcribe-2-nano-q8_0", packs))
    }
}
