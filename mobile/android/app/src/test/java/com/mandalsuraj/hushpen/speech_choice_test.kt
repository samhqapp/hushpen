package com.mandalsuraj.hushpen

import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.screens.frontPack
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

    @Test fun aSavedCleanupModelThatIsNotOnThePhoneGivesWayToS1Mini() {
        fun cleanup(id: String, status: ModelStatus) = Model(id, id, ModelKind.CLEANUP, 1u, id == "kirinki-edit-14m", status)
        val missing = listOf("kirinki-edit-14m", "s1-mini", "qwen3.5-2b").map { cleanup(it, ModelStatus.MISSING) }
        val small = missing.map { if (it.id == "s1-mini") it.copy(status = ModelStatus.READY) else it }
        assertEquals("s1-mini", startCleanup(small, "kirinki-edit-14m")?.id)
        assertEquals("s1-mini", startCleanup(small, "")?.id)
        assertEquals("kirinki-edit-14m", startCleanup(missing, "qwen3.5-2b")?.id)
        val both = small.map { if (it.id == "qwen3.5-2b") it.copy(status = ModelStatus.NEEDS_VERIFICATION) else it }
        assertEquals("A file that waits for its check is on the phone.", "qwen3.5-2b", startCleanup(both, "qwen3.5-2b")?.id)
    }

    @Test fun thePackInUseStandsForAllPacksAndWithoutOneTheRecommendedPackDoes() {
        val packs = listOf(speech("tinyasr-fr"), tiny, speech("tinyasr-hi", ready = true))
        assertEquals("tinyasr-hi", frontPack(packs, "tinyasr-hi")?.id)
        assertEquals("tinyasr-en", frontPack(packs, "base-q5_1")?.id)
        assertEquals("A chosen pack that is not here is not in use.", "tinyasr-en", frontPack(packs, "tinyasr-fr")?.id)
        assertEquals("tinyasr-hi", frontPack(packs - tiny, "base-q5_1")?.id)
        assertNull(frontPack(emptyList(), "base-q5_1"))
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
