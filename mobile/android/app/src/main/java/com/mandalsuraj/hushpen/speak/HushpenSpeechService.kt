package com.mandalsuraj.hushpen.speak

import android.media.AudioFormat
import android.os.Looper
import android.speech.tts.SynthesisCallback
import android.speech.tts.SynthesisRequest
import android.speech.tts.TextToSpeech
import android.speech.tts.TextToSpeechService
import android.speech.tts.Voice
import android.util.Log
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.core.SpeechSink
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

/**
 * The voices of Hushpen for the whole phone. The person chooses Hushpen as the preferred engine in Android's text-to-speech
 * settings, and then every app that reads aloud with Android's engine speaks with them. All of it works without a network.
 */
class HushpenSpeechService : TextToSpeechService() {
    private val repository get() = (application as PhoneApplication).repository
    @Volatile private var language = arrayOf("eng", "", "")

    /** True while [onSynthesizeText] works, so a late stop never ends what the app itself reads. */
    @Volatile private var working = false
    @Volatile private var stopped = false

    override fun onCreate() {
        // Reading the model list takes a moment. The first request then waits less for it.
        (application as PhoneApplication).background.launch { repository.systemVoices() }
        super.onCreate()
    }

    private fun voices() = runBlocking { repository.systemVoices() }

    override fun onIsLanguageAvailable(lang: String?, country: String?, variant: String?): Int = try {
        voices().support(lang.orEmpty(), country.orEmpty())
    } catch (problem: Exception) {
        Log.e(TAG, "Could not read the voices.", problem)
        TextToSpeech.LANG_NOT_SUPPORTED
    }

    override fun onLoadLanguage(lang: String?, country: String?, variant: String?): Int {
        // Android calls this on the main thread while it creates the service, and does not look at the answer.
        if (Looper.myLooper() == Looper.getMainLooper()) return TextToSpeech.LANG_AVAILABLE
        return onIsLanguageAvailable(lang, country, variant).also {
            if (it >= TextToSpeech.LANG_AVAILABLE) language = arrayOf(lang.orEmpty(), if (it >= TextToSpeech.LANG_COUNTRY_AVAILABLE) country.orEmpty() else "", "")
        }
    }

    override fun onGetLanguage(): Array<String> = language

    override fun onGetVoices(): List<Voice> = voices().all.map {
        Voice(it.name, it.locale, Voice.QUALITY_HIGH, Voice.LATENCY_NORMAL, false, emptySet())
    }

    override fun onIsValidVoiceName(voiceName: String?): Int = if (voices().named(voiceName) != null) TextToSpeech.SUCCESS else TextToSpeech.ERROR

    override fun onLoadVoice(voiceName: String?): Int = onIsValidVoiceName(voiceName)

    override fun onGetDefaultVoiceNameFor(lang: String?, country: String?, variant: String?): String? = voices().forLanguage(lang.orEmpty(), country.orEmpty())?.name

    override fun onStop() {
        stopped = true
        if (working) repository.stopSpeaking()
    }

    override fun onSynthesizeText(request: SynthesisRequest, callback: SynthesisCallback) {
        stopped = false
        working = true
        try {
            speak(request, callback)
        } catch (problem: Exception) {
            if (!stopped) Log.e(TAG, "Could not speak.", problem)
            fail(callback, TextToSpeech.ERROR_SYNTHESIS)
        } finally {
            working = false
        }
    }

    private fun speak(request: SynthesisRequest, callback: SynthesisCallback) {
        val voices = voices()
        val voice = voices.named(request.voiceName) ?: voices.forLanguage(request.language.orEmpty(), request.country.orEmpty())
        if (voice == null) return fail(callback, TextToSpeech.ERROR_NOT_INSTALLED_YET)
        val pace = Pace.of(request.speechRate, request.pitch, SampleRate)
        // Android waits for a start and an end even when there is nothing to say.
        if (callback.start(pace.rate, AudioFormat.ENCODING_PCM_16BIT, 1) != TextToSpeech.SUCCESS) return
        val text = request.charSequenceText?.toString().orEmpty()
        if (text.any(Char::isLetterOrDigit)) runBlocking {
            repository.synthesize(text, voice, pace.speed, object : SpeechSink {
                override fun audio(sampleRate: UInt, pcm: ByteArray): Boolean {
                    check(sampleRate.toInt() == SampleRate) { "The voice sent $sampleRate Hz." }
                    return !stopped && send(pcm, callback)
                }
            })
        }
        callback.done()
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
