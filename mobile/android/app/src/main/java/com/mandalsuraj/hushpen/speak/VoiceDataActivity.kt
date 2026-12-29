package com.mandalsuraj.hushpen.speak

import android.content.Intent
import android.os.Bundle
import android.speech.tts.TextToSpeech.Engine
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import com.mandalsuraj.hushpen.PhoneApplication
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Answers Android's text-to-speech settings: which languages have a voice here, and what the "Play" button there reads. It shows nothing. */
class VoiceDataActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent.action == Engine.ACTION_GET_SAMPLE_TEXT) {
            setResult(RESULT_OK, Intent().putExtra(Engine.EXTRA_SAMPLE_TEXT, sampleFor(intent.getStringExtra("language").orEmpty())))
            return finish()
        }
        lifecycleScope.launch {
            try {
                val voices = (application as PhoneApplication).repository.systemVoices()
                val answer = Intent()
                    .putStringArrayListExtra(Engine.EXTRA_AVAILABLE_VOICES, ArrayList(voices.installed()))
                    .putStringArrayListExtra(Engine.EXTRA_UNAVAILABLE_VOICES, ArrayList(voices.missing()))
                setResult(if (voices.all.isEmpty()) Engine.CHECK_VOICE_DATA_FAIL else Engine.CHECK_VOICE_DATA_PASS, answer)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: Exception) {
                Log.e("Hushpen", "Could not read the voices.", problem)
                setResult(Engine.CHECK_VOICE_DATA_FAIL)
            }
            finish()
        }
    }
}

/** The same greeting that the desktop's Preview reads. [language] has two or three letters. */
internal fun sampleFor(language: String): String = Samples.entries.firstOrNull { (code, _) -> language == code || language == Locale.forLanguageTag(code).iso3Language() }?.value ?: Samples.getValue("en")

private val Samples = mapOf(
    "en" to "Hello! This is how Hushpen reads your text aloud.",
    "fr" to "Bonjour\u00A0! Voici comment Hushpen lit votre texte \u00E0 voix haute.",
    "de" to "Hallo! So liest Hushpen deinen Text vor.",
    "es" to "\u00A1Hola! As\u00ED lee Hushpen tu texto en voz alta.",
    "pt" to "Ol\u00E1! \u00C9 assim que o Hushpen l\u00EA o seu texto em voz alta.",
    "it" to "Ciao! Ecco come Hushpen legge il tuo testo ad alta voce.",
    "ko" to "\uC548\uB155\uD558\uC138\uC694! \uD5C8\uC2DC\uD39C\uC740 \uC774\uB807\uAC8C \uAE00\uC744 \uC77D\uC5B4 \uB4DC\uB9BD\uB2C8\uB2E4.",
    "zh" to "\u4F60\u597D\uFF01\u8FD9\u5C31\u662F\u6211\u4E3A\u4F60\u6717\u8BFB\u6587\u5B57\u7684\u58F0\u97F3\u3002",
    "ja" to "\u3053\u3093\u306B\u3061\u306F\u3002\u3053\u306E\u3088\u3046\u306B\u6587\u7AE0\u3092\u8AAD\u307F\u4E0A\u3052\u307E\u3059\u3002",
)
