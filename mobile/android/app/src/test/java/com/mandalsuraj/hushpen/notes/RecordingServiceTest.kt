package com.mandalsuraj.hushpen.notes

import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Looper
import com.mandalsuraj.hushpen.ime.Microphone
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowPowerManager

/** The application without the models and the microphone. A transcription waits for [words]. */
internal class NotesApp : Application(), NotesHost {
    override val background = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    var words = CompletableDeferred<String>()
    private val saved = linkedMapOf<String, Note>()
    private val shelf = object : NoteShelf {
        override fun all() = saved.values.sortedByDescending { it.createdMs }
        override fun get(id: String) = saved[id]
        override fun put(note: Note) { saved[note.id] = note }
        override fun delete(ids: Collection<String>) = ids.forEach { saved.remove(it) }
        override fun audio(id: String) = File(cacheDir, "$id.wav")
        override fun handled() = emptySet<String>()
        override fun handle(source: String, keep: Note?) = Unit
    }
    private val speech = object : NoteSpeech {
        override suspend fun transcribe(wav: File) = words.await()
        override suspend fun tidy(text: String) = text
        override fun canLabel() = false
        override suspend fun turns(wav: File, onStep: (Float) -> Boolean): List<Stretch>? = null
    }
    private val microphone = object : NoteMicrophone {
        override val level = MutableStateFlow(0f)
        override val silent = MutableStateFlow(false)
        override suspend fun start(file: File, onEnd: () -> Unit) = file.writeBytes(Microphone.wavHeader(0) + ByteArray(5_000 * 32))
        override suspend fun pause() = Unit
        override suspend fun unpause() = Unit
        override suspend fun stop() = Unit
    }
    override val notes by lazy { Notes(shelf, speech, microphone, background, Dispatchers.Unconfined) { RecordingService.follow(this, it) } }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = NotesApp::class)
class RecordingServiceTest {
    private val app = RuntimeEnvironment.getApplication() as NotesApp
    private val controller = Robolectric.buildService(RecordingService::class.java)
    private val service get() = controller.get()
    private var starts = 0

    /** Hands the service what the app and the notice sent to it, as Android does. */
    private fun deliver(): List<String?> {
        val actions = mutableListOf<String?>()
        while (true) {
            val intent = shadowOf(app).nextStartedService ?: break
            assertEquals(RecordingService::class.java.name, intent.component?.className)
            if (starts == 0) controller.create()
            service.onStartCommand(intent, 0, ++starts)
            actions += intent.action
        }
        shadowOf(Looper.getMainLooper()).idle()
        return actions
    }

    private fun notice(): Notification = shadowOf(app.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).getNotification(RecordingService.NOTIFICATION)
    private fun title() = notice().extras.getString(Notification.EXTRA_TITLE)
    private fun buttons() = notice().actions.orEmpty().map { it.title.toString() }
    private fun tap(button: String) {
        notice().actions.single { it.title == button }.actionIntent.send()
        shadowOf(Looper.getMainLooper()).idle()
        deliver()
    }
    private fun awake() = ShadowPowerManager.getLatestWakeLock().isHeld
    private fun record(kind: NoteKind) {
        runBlocking { app.notes.record(kind) }
        deliver()
    }

    @Test fun theManifestNamesBothKindsOfWork() {
        val info = app.packageManager.getServiceInfo(ComponentName(app, RecordingService::class.java), 0)
        assertEquals(ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE or ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC, info.foregroundServiceType)
        assertFalse(info.exported)
    }

    @Test fun aRecordingHoldsTheMicrophoneAndCanBePausedFromTheNotice() {
        record(NoteKind.Meeting)
        assertEquals(ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE, service.foregroundServiceType)
        assertEquals("Recording a meeting", title())
        assertEquals(listOf("Pause", "Stop"), buttons())
        assertTrue(notice().flags and Notification.FLAG_ONGOING_EVENT != 0)
        assertTrue(notice().extras.getBoolean(Notification.EXTRA_SHOW_CHRONOMETER))
        assertTrue(awake())

        tap("Pause")
        assertTrue(app.notes.recording.value!!.paused)
        assertEquals("Meeting paused", title())
        assertEquals("0:00 recorded", notice().extras.getString(Notification.EXTRA_TEXT))
        assertEquals(listOf("Resume", "Stop"), buttons())
        assertFalse(notice().extras.getBoolean(Notification.EXTRA_SHOW_CHRONOMETER))
        assertFalse("a pause lets the phone sleep", awake())
        assertFalse(shadowOf(service).isStoppedBySelf)

        tap("Resume")
        assertFalse(app.notes.recording.value!!.paused)
        assertEquals("Recording a meeting", title())
        assertTrue(awake())
    }

    @Test fun theServiceStaysUntilTheRecordingIsTranscribed() {
        record(NoteKind.Voice)
        assertEquals("Recording a voice note", title())
        tap("Stop")
        assertNull(app.notes.recording.value)
        assertEquals("no gap in which Android could stop the app", ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC, service.foregroundServiceType)
        assertEquals("Transcribing", title())
        assertTrue(buttons().isEmpty())
        assertTrue(awake())
        assertFalse(shadowOf(service).isStoppedBySelf)

        app.words.complete("Hello there.")
        assertEquals(listOf<String?>(RecordingService.OVER), deliver())
        assertTrue(shadowOf(service).isStoppedBySelf)
        assertEquals(NoteState.Done, app.notes.all.value!!.single().state)
        controller.destroy()
        assertFalse(awake())
    }

    @Test fun aNewRecordingTakesTheNoticeWhileTheLastOneIsTranscribed() {
        record(NoteKind.Voice)
        tap("Stop")
        record(NoteKind.Meeting)
        assertEquals("Recording a meeting", title())
        assertEquals(ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE, service.foregroundServiceType)
        tap("Pause")
        assertTrue("the transcription goes on in the pause", awake())
        app.words.complete("Hello there.")
        assertTrue("the recording still needs the service", deliver().isEmpty())
        assertFalse(awake())
    }

    @Test fun aDiscardedRecordingEndsTheService() {
        record(NoteKind.Voice)
        runBlocking { app.notes.discard() }
        assertEquals(listOf<String?>(RecordingService.OVER), deliver())
        assertTrue(shadowOf(service).isStoppedBySelf)
    }

    @Test fun aTapOnANoticeThatWasLeavingStartsNothing() {
        app.startService(Intent(app, RecordingService::class.java).setAction(RecordingService.PAUSE))
        deliver()
        assertNull(app.notes.recording.value)
        assertTrue(shadowOf(service).isStoppedBySelf)
        assertNull(shadowOf(service).lastForegroundNotification)
    }

    @Test fun theDailyLimitOfAndroidEndsTheServiceAndNotTheTranscription() {
        record(NoteKind.Voice)
        tap("Stop")
        service.onTimeout(starts, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        assertTrue(shadowOf(service).isStoppedBySelf)
        app.words.complete("Hello there.")
        assertEquals(NoteState.Done, app.notes.all.value!!.single().state)
    }

    @Test fun theNoticeMovesInStepsAndKeepsStillBetweenTwoRecordings() {
        fun words(part: Float) = NoticeState.of(null, NoteProgress("a", part, labeling = true))
        assertEquals(NoticeState.Words(40, labeling = true), words(.42f))
        assertEquals(words(.41f), words(.449f))
        assertEquals(NoticeState.Words(100, labeling = true), words(1.2f))
        assertNull(NoticeState.of(null, null))
    }
}
