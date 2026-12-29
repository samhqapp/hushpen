package com.mandalsuraj.hushpen.speak

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import androidx.test.platform.app.InstrumentationRegistry
import com.mandalsuraj.hushpen.PhoneApplication
import java.io.File
import java.util.Locale
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test

/** Speaks through Android's own TextToSpeech class, as any other app does. The tests with sound need a voice model on the device. */
class HushpenSpeechServiceTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val events = LinkedBlockingQueue<String>()
    private lateinit var speech: TextToSpeech
    private val hasVoice by lazy { runBlocking { (context.applicationContext as PhoneApplication).repository.systemVoices().all.isNotEmpty() } }

    @Before fun connect() {
        speech = TextToSpeech(context, { events += if (it == TextToSpeech.SUCCESS) "ready" else "not ready" }, context.packageName)
        assertEquals("ready", events.poll(60, TimeUnit.SECONDS))
        speech.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(id: String) { events += "start $id" }
            override fun onDone(id: String) { events += "done $id" }
            override fun onStop(id: String, interrupted: Boolean) { events += "stop $id" }
            @Deprecated("Android calls the one with a code") override fun onError(id: String) { events += "error $id" }
            override fun onError(id: String, code: Int) { events += "error $id $code" }
        })
    }

    @After fun close() = speech.shutdown()

    private fun waitFor(vararg names: String, seconds: Long = 90): String {
        val end = SystemClock.elapsedRealtime() + seconds * 1000
        while (true) {
            val event = events.poll(end - SystemClock.elapsedRealtime(), TimeUnit.MILLISECONDS) ?: error("None of ${names.toList()} came")
            if (names.any(event::startsWith)) return event
        }
    }

    /** Milliseconds of sound in the file that Android writes. */
    private fun length(text: String, name: String): Long {
        val file = File(context.cacheDir, "$name.wav")
        try {
            assertEquals(TextToSpeech.SUCCESS, speech.synthesizeToFile(text, Bundle(), file, name))
            assertEquals("done $name", waitFor("done $name", "error $name"))
            val bytes = file.readBytes()
            val rate = (0..3).fold(0) { sum, at -> sum or ((bytes[24 + at].toInt() and 0xff) shl (8 * at)) }
            return (bytes.size - 44) * 1000L / (rate * 2)
        } finally {
            file.delete()
        }
    }

    @Test fun androidListsHushpenAsAnEngineWithItsVoicePage() {
        assertTrue(speech.engines.any { it.name == context.packageName })
        assertTrue(context.packageManager.queryIntentActivities(Intent(TextToSpeech.Engine.ACTION_CHECK_TTS_DATA).setPackage(context.packageName), 0).isNotEmpty())
        assertTrue(context.packageManager.queryIntentActivities(Intent(TextToSpeech.Engine.ACTION_INSTALL_TTS_DATA).setPackage(context.packageName), 0).isNotEmpty())
    }

    @Test fun withoutAVoiceTheOtherAppGetsAnErrorAtOnce() {
        assumeTrue(!hasVoice)
        speech.speak("Hello.", TextToSpeech.QUEUE_FLUSH, null, "none")
        // Android 10 and 11 pass on the error without its code.
        val code = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) " ${TextToSpeech.ERROR_NOT_INSTALLED_YET}" else ""
        assertEquals("error none$code", waitFor("error none", "done none", seconds = 20))
    }

    @Test fun rateAndPitchChangeTheSoundAsAndroidAsks() {
        assumeTrue(hasVoice)
        val text = "This is a sentence that takes a few seconds to say out loud."
        assertTrue(speech.setLanguage(Locale.US) >= TextToSpeech.LANG_AVAILABLE)
        val normal = length(text, "normal")
        assertTrue("$normal ms", normal in 1_500..10_000)
        speech.setSpeechRate(2f)
        val fast = length(text, "fast")
        assertTrue("$fast of $normal ms", fast in normal * 35 / 100..normal * 70 / 100)
        speech.setSpeechRate(1f)
        speech.setPitch(1.5f)
        val high = length(text, "high")
        assertTrue("$high of $normal ms", high in normal * 75 / 100..normal * 130 / 100)
    }

    @Test fun aStopEndsALongTextSoon() {
        assumeTrue(hasVoice)
        speech.speak("This is one of many sentences. ".repeat(40), TextToSpeech.QUEUE_FLUSH, null, "long")
        waitFor("start long")
        SystemClock.sleep(1_500)
        val asked = SystemClock.elapsedRealtime()
        speech.stop()
        waitFor("stop long", seconds = 10)
        // The next text waits until the voice has really stopped.
        speech.speak("Done.", TextToSpeech.QUEUE_ADD, null, "next")
        assertEquals("start next", waitFor("start next", "error next", seconds = 20))
        assertTrue(SystemClock.elapsedRealtime() - asked < 10_000)
        assertEquals("done next", waitFor("done next", "error next"))
    }

    @Test fun aTextWithoutWordsEndsWithoutAnError() {
        assumeTrue(hasVoice)
        speech.speak("...", TextToSpeech.QUEUE_FLUSH, null, "dots")
        assertEquals("done dots", waitFor("done dots", "error dots"))
    }
}
