package com.mandalsuraj.hushpen.notes

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.screens.clock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch

/** The application, as [RecordingService] needs it. */
interface NotesHost {
    val notes: Notes
    val background: CoroutineScope
}

/** What the notice of [RecordingService] shows. */
internal sealed interface NoticeState {
    /** [transcribing] an earlier recording goes on beside this one. */
    data class Sound(val recording: Recording, val transcribing: Boolean) : NoticeState
    data class Words(val percent: Int, val labeling: Boolean) : NoticeState

    companion object {
        /** Android drops the updates of an app that sends many, so the bar moves in steps. */
        private const val STEP = 5

        /** Null between two pieces of work: the notice then stays as it is. */
        fun of(recording: Recording?, progress: NoteProgress?): NoticeState? = when {
            recording != null -> Sound(recording, progress != null)
            progress != null -> Words((progress.part * 100).toInt().coerceIn(0, 100) / STEP * STEP, progress.labeling)
            else -> null
        }
    }
}

/**
 * Keeps the app at work from the first sound of a recording to its last word, also with the screen off or another app in
 * front. Its notice can pause, resume and stop the recording.
 *
 * It must not end between a recording and its transcription: Android lets an app in the background change the type of a
 * service that runs, and does not let it start one.
 */
class RecordingService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private lateinit var wakeLock: PowerManager.WakeLock
    private val host get() = application as NotesHost
    /** What Android was told that this service does now, or null before its notice shows. */
    private var type: Int? = null

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Recordings", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Shows while Hushpen records or transcribes a note or a meeting"
                setSound(null, null)
                enableVibration(false)
            },
        )
        wakeLock = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Hushpen:recording").apply { setReferenceCounted(false) }
        scope.launch {
            combine(host.notes.recording, host.notes.progress, NoticeState::of).filterNotNull().distinctUntilChanged().collect { if (type != null) show(it) }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            PAUSE -> act(startId) { pause() }
            RESUME -> act(startId) { unpause() }
            STOP -> act(startId) { stop() }
            // Only when no newer start waits behind it.
            OVER -> stopSelf(startId)
            else -> {
                val state = NoticeState.of(host.notes.recording.value, host.notes.progress.value) ?: NoticeState.Words(0, labeling = false)
                // Always, also when it runs already: Android ends an app that starts such a service and shows no notice.
                if (!foreground(state) && type == null) stopSelf(startId) else keepAwake(state)
            }
        }
        return START_NOT_STICKY
    }

    private fun act(startId: Int, action: suspend Notes.() -> Unit) {
        host.background.launch { host.notes.action() }
        // A tap on a notice that was just leaving.
        if (!host.notes.busy) stopSelf(startId)
    }

    private fun show(state: NoticeState) {
        if (type == typeOf(state) || !foreground(state)) getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification(state))
        keepAwake(state)
    }

    /** False when Android does not allow this now. A service that runs then stays what it was. */
    private fun foreground(state: NoticeState): Boolean {
        val wanted = typeOf(state)
        try {
            startForeground(NOTIFICATION, notification(state), wanted)
        } catch (problem: IllegalStateException) { // ForegroundServiceStartNotAllowedException, from Android 12 on.
            Log.w("Hushpen", "Android does not keep the notes at work in the background.", problem)
            return false
        } catch (problem: SecurityException) { // The microphone was forbidden meanwhile.
            Log.w("Hushpen", "Android does not keep the notes at work in the background.", problem)
            return false
        }
        type = wanted
        return true
    }

    /** A pause may last for hours and needs no processor. */
    private fun keepAwake(state: NoticeState) {
        if (state is NoticeState.Sound && state.recording.paused && !state.transcribing) {
            if (wakeLock.isHeld) wakeLock.release()
        } else wakeLock.acquire(Notes.LONGEST_MS + 60_000)
    }

    private fun notification(state: NoticeState): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java).setAction(OPEN_NOTES).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.f7_mic_fill)
            .setContentText("Tap to open Hushpen")
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(open)
            .apply { if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
            .apply {
                when (state) {
                    is NoticeState.Sound -> sound(state.recording)
                    is NoticeState.Words -> setContentTitle(if (state.labeling) "Labeling speakers" else "Transcribing")
                        .setCategory(Notification.CATEGORY_PROGRESS)
                        .setShowWhen(false)
                        .setProgress(100, state.percent, state.percent == 0)
                }
            }
            .build()
    }

    private fun Notification.Builder.sound(recording: Recording) {
        val meeting = recording.kind == NoteKind.Meeting
        val now = System.currentTimeMillis()
        if (recording.paused) {
            setContentTitle(if (meeting) "Meeting paused" else "Voice note paused")
            setContentText("${clock(recording.lengthMs(now) / 1000)} recorded")
            setShowWhen(false)
            addAction(action(R.drawable.f7_mic_fill, "Resume", RESUME))
        } else {
            setContentTitle(if (meeting) "Recording a meeting" else "Recording a voice note")
            setWhen(now - recording.lengthMs(now))
            setUsesChronometer(true)
            addAction(action(R.drawable.f7_pause_fill, "Pause", PAUSE))
        }
        addAction(action(R.drawable.f7_stop_fill, "Stop", STOP))
    }

    private fun action(icon: Int, label: String, action: String) = Notification.Action.Builder(
        Icon.createWithResource(this, icon), label,
        PendingIntent.getService(this, 1, Intent(this, RecordingService::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE),
    ).build()

    /**
     * From Android 15 on the work without the microphone may take six hours a day in the background, and an app that goes on
     * is ended. What is left is done while the app is open, or at its next start.
     */
    override fun onTimeout(startId: Int, fgsType: Int) = stopSelf()

    override fun onDestroy() {
        scope.cancel()
        if (wakeLock.isHeld) wakeLock.release()
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        const val OPEN_NOTES = "com.mandalsuraj.hushpen.OPEN_NOTES"
        internal const val PAUSE = "com.mandalsuraj.hushpen.notes.PAUSE"
        internal const val RESUME = "com.mandalsuraj.hushpen.notes.RESUME"
        internal const val STOP = "com.mandalsuraj.hushpen.notes.STOP"
        internal const val OVER = "com.mandalsuraj.hushpen.notes.OVER"
        private const val CHANNEL = "hushpen-recordings"
        internal const val NOTIFICATION = 7351

        /** Android 10 has no type for the microphone in code, and takes the types of the manifest. */
        private fun typeOf(state: NoticeState) = when {
            state is NoticeState.Words -> ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
            Build.VERSION.SDK_INT >= 30 -> ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            else -> ServiceInfo.FOREGROUND_SERVICE_TYPE_MANIFEST
        }

        /**
         * [work] says whether there is something to record or to transcribe. The end is a message too and waits behind the
         * start: Android ends an app that stops such a service before it showed its notice.
         */
        fun follow(context: Context, work: Boolean) {
            val intent = Intent(context, RecordingService::class.java)
            if (work) try {
                context.startForegroundService(intent)
            } catch (problem: IllegalStateException) {
                // From Android 12 on, when the app is no longer in front. The work goes on for as long as Android lets it.
                Log.w("Hushpen", "Android does not keep the notes at work in the background.", problem)
            } else try {
                context.startService(intent.setAction(OVER))
            } catch (_: IllegalStateException) {
                context.stopService(intent)
            }
        }
    }
}
