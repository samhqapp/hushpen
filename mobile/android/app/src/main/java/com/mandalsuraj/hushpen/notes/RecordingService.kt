package com.mandalsuraj.hushpen.notes

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.R
import kotlinx.coroutines.launch

/** Keeps a note's recording alive while the screen is off or another app is in front, with a notice that can stop it. */
class RecordingService : Service() {
    private lateinit var wakeLock: PowerManager.WakeLock
    private val app get() = application as PhoneApplication

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Recordings", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Shows while Hushpen records a note or a meeting"
                setSound(null, null)
                enableVibration(false)
            },
        )
        wakeLock = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Hushpen:recording").apply { setReferenceCounted(false) }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val meeting = intent?.getBooleanExtra(MEETING, false) == true
        val started = intent?.getLongExtra(STARTED, 0L)?.takeIf { it > 0 } ?: System.currentTimeMillis()
        when (intent?.action) {
            STOP -> app.background.launch { app.notes.stop() }
            OVER -> stopSelf()
            else -> {
                startForeground(NOTIFICATION, notification(meeting, started), ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
                wakeLock.acquire(Notes.LONGEST_MS + 60_000)
            }
        }
        return START_NOT_STICKY
    }

    private fun notification(meeting: Boolean, started: Long): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java).setAction(OPEN_NOTES).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val stop = PendingIntent.getService(this, 1, Intent(this, RecordingService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.f7_mic_fill)
            .setContentTitle(if (meeting) "Recording a meeting" else "Recording a voice note")
            .setContentText("Tap to open Hushpen")
            .setWhen(started)
            .setUsesChronometer(true)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(open)
            .apply { if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
            .addAction(Notification.Action.Builder(android.graphics.drawable.Icon.createWithResource(this, R.drawable.f7_stop_fill), "Stop", stop).build())
            .build()
    }

    override fun onDestroy() {
        if (wakeLock.isHeld) wakeLock.release()
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        const val OPEN_NOTES = "com.mandalsuraj.hushpen.OPEN_NOTES"
        private const val STOP = "com.mandalsuraj.hushpen.notes.STOP"
        private const val OVER = "com.mandalsuraj.hushpen.notes.OVER"
        private const val MEETING = "meeting"
        private const val STARTED = "started"
        private const val CHANNEL = "hushpen-recordings"
        private const val NOTIFICATION = 7351

        /**
         * [recording] is what is being recorded now, or null when that ended. The end is a message too and waits behind the
         * start: Android ends an app that stops such a service before it showed its notice.
         */
        fun follow(context: Context, recording: Recording?) {
            val intent = Intent(context, RecordingService::class.java)
            if (recording == null) try {
                context.startService(intent.setAction(OVER))
            } catch (_: IllegalStateException) {
                context.stopService(intent)
            }
            else context.startForegroundService(intent.putExtra(MEETING, recording.kind == NoteKind.Meeting).putExtra(STARTED, recording.startedMs))
        }
    }
}
