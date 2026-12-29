package com.mandalsuraj.hushpen.speak

import android.media.AudioFormat
import android.speech.tts.SynthesisCallback
import android.speech.tts.TextToSpeech
import android.util.Log
import com.mandalsuraj.hushpen.core.SpeechSink
import kotlinx.coroutines.runBlocking

interface SpeechEngineData {
    /** Null until the first [readVoices] ends. Then it follows every voice that is downloaded, deleted or chosen. */
    val knownVoices: SystemVoices?
    suspend fun readVoices(): SystemVoices

    /** Makes no sound when [stopped] is true by the time the voice is free. */
    suspend fun synthesize(text: String, voice: SystemVoice, speed: Float, stopped: () -> Boolean, sink: SpeechSink)
    fun stop()
}

/** What another app wants to hear, and how. */
class Utterance(val text: String, val voice: String?, val language: String, val country: String, val rate: Int = 100, val pitch: Int = 100)

/** What [HushpenSpeechService] answers and does. Android asks on several threads at once. */
class SpeechEngine(private val data: SpeechEngineData) {
    private var chosen = arrayOf("eng", "", "")

    /** What an app asked for before the voices were known. */
    private var early: Array<String>? = null

    /** An early language counts until the voices are known, and after that only when there is a voice for it. */
    val language: Array<String>
        get() {
            val voices = data.knownVoices
            synchronized(this) {
                val asked = early ?: return chosen
                if (voices == null) return asked
                choose(asked[0], asked[1], voices)
                return chosen
            }
        }

    private fun choose(lang: String, country: String, voices: SystemVoices): Int {
        early = null
        val support = voices.support(lang, country)
        if (support >= TextToSpeech.LANG_AVAILABLE) chosen = arrayOf(lang, if (support == TextToSpeech.LANG_AVAILABLE) "" else country, "")
        return support
    }

    /** True while [speak] works, so a late stop never ends what the app itself reads. */
    @Volatile private var working = false
    @Volatile private var stopped = false

    /**
     * Only a question that comes before the first reading of the list waits, for that reading: an app that hears
     * "no such language" when the phone starts would go to another engine.
     */
    fun voices(): SystemVoices = data.knownVoices ?: try {
        runBlocking { data.readVoices() }
    } catch (problem: Exception) {
        Log.e(TAG, "Could not read the voices.", problem)
        SystemVoices(emptyList(), null, emptySet())
    }

    /** One of the answers of [TextToSpeech.isLanguageAvailable]. [mayWait] is false on the main thread. */
    fun load(lang: String, country: String, mayWait: Boolean): Int {
        val voices = data.knownVoices ?: if (mayWait) voices() else null
        synchronized(this) {
            val known = data.knownVoices ?: voices
            if (known != null) return choose(lang, country, known)
            // Android keeps the language while the service is starting.
            early = arrayOf(lang, country, "")
            return TextToSpeech.LANG_MISSING_DATA
        }
    }

    fun stop() {
        stopped = true
        if (working) data.stop()
    }

    fun speak(wanted: Utterance, callback: SynthesisCallback) {
        stopped = false
        working = true
        try {
            make(wanted, callback)
        } catch (problem: Exception) {
            // A stop can end the voice with an exception. Android has closed the utterance by then.
            if (stopped) return
            Log.e(TAG, "Could not speak.", problem)
            fail(callback, TextToSpeech.ERROR_SYNTHESIS)
        } finally {
            working = false
        }
    }

    private fun make(wanted: Utterance, callback: SynthesisCallback) {
        val voices = voices()
        // The first reading of the voices takes a moment, and the other app can stop in it.
        if (stopped) return
        val voice = voices.named(wanted.voice) ?: voices.forLanguage(wanted.language, wanted.country)
        if (voice == null) return fail(callback, TextToSpeech.ERROR_NOT_INSTALLED_YET)
        val pace = Pace.of(wanted.rate, wanted.pitch, SampleRate)
        // Android waits for a start and an end even when there is nothing to say.
        if (callback.start(pace.rate, AudioFormat.ENCODING_PCM_16BIT, 1) != TextToSpeech.SUCCESS) return
        // Android takes at most 4000 characters at once, and the voices take more than that.
        if (wanted.text.any(Char::isLetterOrDigit)) runBlocking {
            data.synthesize(wanted.text, voice, pace.speed, { stopped }, object : SpeechSink {
                override fun audio(sampleRate: UInt, pcm: ByteArray): Boolean {
                    check(sampleRate.toInt() == SampleRate) { "The voice sent $sampleRate Hz." }
                    return !stopped && send(pcm, callback)
                }
            })
        }
        if (!stopped) callback.done()
    }

    /** Before the first sound Android tells the other app about an error only once the engine also says that it is done. */
    private fun fail(callback: SynthesisCallback, code: Int) {
        callback.error(code)
        callback.done()
    }

    private fun send(pcm: ByteArray, callback: SynthesisCallback): Boolean {
        var at = 0
        while (at < pcm.size) {
            val size = minOf(callback.maxBufferSize, pcm.size - at)
            if (callback.audioAvailable(pcm, at, size) != TextToSpeech.SUCCESS) return false
            at += size
        }
        return true
    }

    private companion object {
        const val TAG = "Hushpen"

        /** Every voice model of the app speaks at this rate. */
        const val SampleRate = 24_000
    }
}
