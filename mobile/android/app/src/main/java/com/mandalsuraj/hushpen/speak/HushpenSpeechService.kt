package com.mandalsuraj.hushpen.speak

import android.os.Looper
import android.speech.tts.SynthesisCallback
import android.speech.tts.SynthesisRequest
import android.speech.tts.TextToSpeech
import android.speech.tts.TextToSpeechService
import android.speech.tts.Voice
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.core.SpeechSink
import kotlinx.coroutines.launch

/**
 * The voices of Hushpen for the whole phone. The person chooses Hushpen as the preferred engine in Android's text-to-speech
 * settings, and then every app that reads aloud with Android's engine speaks with them. All of it works without a network.
 */
class HushpenSpeechService : TextToSpeechService() {
    private val engine = SpeechEngine(object : SpeechEngineData {
        private val repository get() = (application as PhoneApplication).repository
        override val knownVoices get() = repository.knownVoices
        override suspend fun readVoices() = repository.systemVoices()
        override suspend fun synthesize(text: String, voice: SystemVoice, speed: Float, stopped: () -> Boolean, sink: SpeechSink) = repository.synthesize(text, voice, speed, stopped, sink)
        override fun stop() = repository.stopSpeaking()
    })

    override fun onCreate() {
        // Reading the model list takes a moment. The first request then waits less for it.
        (application as PhoneApplication).background.launch { engine.voices() }
        super.onCreate()
    }

    override fun onIsLanguageAvailable(lang: String?, country: String?, variant: String?): Int = engine.voices().support(lang.orEmpty(), country.orEmpty())

    /** Android calls this on the main thread while it creates the service, and on other threads later. */
    override fun onLoadLanguage(lang: String?, country: String?, variant: String?): Int = engine.load(lang.orEmpty(), country.orEmpty(), mayWait = Looper.myLooper() != Looper.getMainLooper())

    override fun onGetLanguage(): Array<String> = engine.language

    override fun onGetVoices(): List<Voice> = engine.voices().all.map {
        Voice(it.name, it.locale, Voice.QUALITY_HIGH, Voice.LATENCY_NORMAL, false, emptySet())
    }

    override fun onIsValidVoiceName(voiceName: String?): Int = if (engine.voices().named(voiceName) != null) TextToSpeech.SUCCESS else TextToSpeech.ERROR

    override fun onLoadVoice(voiceName: String?): Int = onIsValidVoiceName(voiceName)

    override fun onGetDefaultVoiceNameFor(lang: String?, country: String?, variant: String?): String? = engine.voices().forLanguage(lang.orEmpty(), country.orEmpty())?.name

    override fun onStop() = engine.stop()

    override fun onSynthesizeText(request: SynthesisRequest, callback: SynthesisCallback) = engine.speak(
        Utterance(request.charSequenceText?.toString().orEmpty(), request.voiceName, request.language.orEmpty(), request.country.orEmpty(), request.speechRate, request.pitch),
        callback,
    )
}
