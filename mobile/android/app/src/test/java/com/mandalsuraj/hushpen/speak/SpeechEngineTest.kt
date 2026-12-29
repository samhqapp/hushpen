package com.mandalsuraj.hushpen.speak

import android.speech.tts.SynthesisCallback
import android.speech.tts.TextToSpeech
import com.mandalsuraj.hushpen.core.SpeechSink
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

class SpeechEngineTest {
    private val heart = SystemVoice("kokoro-82m-int8", "af_heart", "Heart", "en-US")
    private val installed = SystemVoices(listOf(heart), heart, setOf("en-US", "de"))
    private val hello = Utterance("Hello there.", null, "eng", "USA")

    /** Writes down what Android would hear from the engine. */
    private class Heard : SynthesisCallback {
        val calls = mutableListOf<String>()
        override fun getMaxBufferSize() = 4
        override fun start(sampleRateInHz: Int, audioFormat: Int, channelCount: Int) = note("start")
        override fun audioAvailable(buffer: ByteArray, offset: Int, length: Int) = note("audio $length")
        override fun done() = note("done")
        override fun error() { note("error") }
        override fun error(errorCode: Int) { note("error $errorCode") }
        override fun hasStarted() = "start" in calls
        override fun hasFinished() = "done" in calls
        private fun note(call: String): Int {
            calls += call
            return TextToSpeech.SUCCESS
        }
    }

    private inner class Fake(override var knownVoices: SystemVoices? = null, val read: () -> SystemVoices = { installed }) : SpeechEngineData {
        var reads = 0
        var stops = 0
        var whileSpeaking: () -> Unit = {}
        override suspend fun readVoices(): SystemVoices {
            reads++
            return read().also { knownVoices = it }
        }
        override suspend fun synthesize(text: String, voice: SystemVoice, speed: Float, stopped: () -> Boolean, sink: SpeechSink) {
            sink.audio(24_000u, ByteArray(6))
            whileSpeaking()
            sink.audio(24_000u, ByteArray(6))
        }
        override fun stop() { stops++ }
    }

    @Test fun anUtteranceStartsGivesItsSoundAndEnds() {
        val heard = Heard()
        SpeechEngine(Fake()).speak(hello, heard)
        assertEquals(listOf("start", "audio 4", "audio 2", "audio 4", "audio 2", "done"), heard.calls)
    }

    @Test fun aStopWhileTheVoicesAreReadMakesNoSoundAndNoEnd() {
        lateinit var engine: SpeechEngine
        engine = SpeechEngine(Fake { engine.stop(); installed })
        val heard = Heard()
        engine.speak(hello, heard)
        assertEquals(emptyList<String>(), heard.calls)
    }

    @Test fun afterAStopNeitherAnEndNorAnErrorFollows() {
        val data = Fake(installed)
        val engine = SpeechEngine(data)
        for (ends in listOf({ engine.stop() }, { engine.stop(); error("The voice was stopped.") })) {
            data.whileSpeaking = ends
            val heard = Heard()
            engine.speak(hello, heard)
            assertEquals(listOf("start", "audio 4", "audio 2"), heard.calls)
        }
        assertEquals(2, data.stops)
        engine.stop()
        assertEquals("A late stop must not end what the app reads.", 2, data.stops)
    }

    @Test fun longRequestsKeepEveryCharacterAndFitTheVoice() {
        val text = "a".repeat(4999) + "🚀界".repeat(5000)
        val parts = speechParts(text).toList()
        assertEquals(text, parts.joinToString(""))
        for (part in parts) {
            assertEquals(false, part.first().isLowSurrogate())
            assertEquals(true, part.toByteArray().size <= 20_000)
        }
    }

    @Test fun coldQuestionsNeverStartARead() {
        val data = Fake()
        val engine = SpeechEngine(data)
        assertEquals(0, engine.voices().all.size)
        assertEquals(0, data.reads)
        engine.readVoices()
        repeat(3) { assertEquals(installed, engine.voices()) }
        assertEquals(1, data.reads)
        // A deleted voice model shows at once, without another reading.
        data.knownVoices = SystemVoices(emptyList(), null, setOf("en-US"))
        assertEquals(TextToSpeech.LANG_MISSING_DATA, engine.load("eng", "USA", mayWait = true))
        assertEquals(1, data.reads)
    }

    @Test fun loadingALanguageLooksAtTheInstalledVoicesAndKeepsIt() {
        val data = Fake()
        val engine = SpeechEngine(data)
        assertEquals("Nothing is known on the main thread.", TextToSpeech.LANG_MISSING_DATA, engine.load("deu", "DEU", mayWait = false))
        assertArrayEquals(arrayOf("eng", "", ""), engine.language)
        assertEquals(0, data.reads)
        assertEquals(TextToSpeech.LANG_COUNTRY_AVAILABLE, engine.load("eng", "USA", mayWait = true))
        assertArrayEquals(arrayOf("eng", "USA", ""), engine.language)
        assertEquals(TextToSpeech.LANG_MISSING_DATA, engine.load("deu", "DEU", mayWait = true))
        assertEquals(TextToSpeech.LANG_NOT_SUPPORTED, engine.load("hin", "IND", mayWait = true))
        assertArrayEquals(arrayOf("eng", "USA", ""), engine.language)
    }

    @Test fun aLanguageFromBeforeTheVoicesWereKnownCountsOnlyWithAVoice() {
        val data = Fake()
        val engine = SpeechEngine(data)
        engine.load("hin", "IND", mayWait = false)
        engine.readVoices()
        assertArrayEquals(arrayOf("eng", "", ""), engine.language)
        val other = SpeechEngine(Fake().also { it.knownVoices = null })
        other.load("eng", "USA", mayWait = false)
        other.readVoices()
        assertArrayEquals(arrayOf("eng", "USA", ""), other.language)
    }

    @Test fun aDelayedLanguageReadCannotRestoreAnEarlierChoice() {
        val entered = CountDownLatch(1)
        val resume = CountDownLatch(1)
        val fake = Fake()
        val data = object : SpeechEngineData by fake {
            override val knownVoices: SystemVoices?
                get() {
                    if (fake.knownVoices != null && entered.count > 0) {
                        entered.countDown()
                        resume.await(3, TimeUnit.SECONDS)
                    }
                    return fake.knownVoices
                }
        }
        val engine = SpeechEngine(data)
        engine.load("eng", "USA", mayWait = false)
        val german = SystemVoice("german", "de", "German", "de")
        fake.knownVoices = SystemVoices(listOf(heart, german), heart, setOf("en-US", "de"))
        val reader = thread { engine.language }
        try {
            assertEquals(true, entered.await(3, TimeUnit.SECONDS))
            engine.load("deu", "DEU", mayWait = true)
        } finally {
            resume.countDown()
            reader.join()
        }
        assertArrayEquals(arrayOf("deu", "", ""), engine.language)
    }

    @Test fun withoutAVoiceTheOtherAppGetsTheReason() {
        val heard = Heard()
        SpeechEngine(Fake(SystemVoices(emptyList(), null, setOf("en-US")))).speak(hello, heard)
        assertEquals(listOf("error ${TextToSpeech.ERROR_NOT_INSTALLED_YET}", "done"), heard.calls)
    }
}
