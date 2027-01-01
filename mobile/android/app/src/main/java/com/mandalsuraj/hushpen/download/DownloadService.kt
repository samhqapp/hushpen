package com.mandalsuraj.hushpen.download

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.SPEAKER_LABELS
import com.mandalsuraj.hushpen.screens.CHECKING_FILE
import com.mandalsuraj.hushpen.screens.sizeLabel
import com.mandalsuraj.hushpen.ui.readable
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.sample
import kotlinx.coroutines.launch

class DownloadService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val app get() = application as PhoneApplication
    private lateinit var runner: DownloadRunner
    private lateinit var wakeLock: PowerManager.WakeLock
    private val jobs = mutableMapOf<String, Job>()
    private var lastStart = 0

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Model downloads", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Progress of speech, cleanup and voice model downloads"
                setSound(null, null)
                enableVibration(false)
            }
        )
        wakeLock = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Hushpen:download").apply { setReferenceCounted(false) }
        runner = DownloadRunner(app.downloads.mutableStatus, { id -> app.repository.download(id) }, ::online)
        startForeground(NOTIFICATION, notification(app.downloads.status.value, DownloadState()), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        observe()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val id = intent?.getStringExtra(MODEL)
        lastStart = startId
        when {
            intent?.action == CANCEL -> if (id != null) cancel(id) else cancelAll()
            id != null && id !in jobs -> {
                if (jobs.isEmpty()) wakeLock.acquire(6 * 60 * 60 * 1000L)
                val job = scope.launch(start = CoroutineStart.LAZY) { download(id) }
                jobs[id] = job
                job.start()
            }
        }
        if (jobs.isEmpty()) stopSelfResult(startId)
        return START_NOT_STICKY
    }

    private suspend fun download(id: String) {
        try {
            runner.download(id)
            app.downloads.status.value.failureFor(id)?.let(::failed)
        } finally {
            jobs.remove(id)
            if (jobs.isEmpty()) {
                if (wakeLock.isHeld) wakeLock.release()
                stopSelfResult(lastStart)
            }
        }
    }

    private fun nameOf(id: String) = if (id == SPEAKER_LABELS) "Speaker labels" else app.repository.models.value.firstOrNull { it.id == id }?.name
        ?: app.repository.voiceModel(id)?.name ?: id

    private fun failed(failure: DownloadFailure) {
        val name = nameOf(failure.modelId)
        getSystemService(NotificationManager::class.java).notify(
            failure.modelId, FAILED,
            Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ms_error)
                .setContentTitle("$name did not download")
                .setContentText(readable(failure.message))
                .setAutoCancel(true)
                .setContentIntent(openPage(failure.modelId))
                .build(),
        )
    }

    /** The page that shows this download. */
    private fun openPage(id: String?): PendingIntent = PendingIntent.getActivity(
        this,
        0,
        Intent(this, MainActivity::class.java).setAction(pageActionFor(id != null &&app.repository.isVoice(id))).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    override fun onTimeout(startId: Int, fgsType: Int) = cancelAll()

    private fun cancel(id: String) {
        jobs[id]?.let {
            it.cancel()
            app.repository.cancelDownload(id)
        }
    }

    private fun cancelAll() = jobs.keys.toList().forEach(::cancel)

    @OptIn(FlowPreview::class)
    private fun observe() {
        val manager = getSystemService(NotificationManager::class.java)
        scope.launch {
            combine(app.downloads.status, app.repository.download) { status, bytes -> status to bytes }
                .sample(700)
                .distinctUntilChanged()
                .collect { (status, bytes) -> if (status.busy) manager.notify(NOTIFICATION, notification(status, bytes[status.modelId] ?: DownloadState())) }
        }
    }

    private fun notification(status: DownloadStatus, bytes: DownloadState): Notification {
        val name = status.modelId?.let(::nameOf) ?: "model"
        val total = bytes.total.toLong()
        val done = bytes.done.toLong()
        val text = when {
            status.active[status.modelId] == Attempt.Offline -> "Waiting for a network connection"
            status.active[status.modelId] == Attempt.Retrying -> "Connection lost. Trying again"
            bytes.queued -> "Queued"
            bytes.verifying -> CHECKING_FILE
            total > 0 -> "${sizeLabel(bytes.done)} of ${sizeLabel(bytes.total)}"
            else -> "Starting"
        } + if (status.active.size < 2) "" else " · ${status.active.size - 1} more"
        val cancel = Intent(this, DownloadService::class.java).setAction(CANCEL)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ms_download)
            .setContentTitle("Downloading $name")
            .setContentText(text)
            .setProgress(1000, if (total > 0) (done * 1000 / total).toInt() else 0, total == 0L || bytes.verifying)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_PROGRESS)
            .apply { if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
            .setContentIntent(openPage(status.modelId))
            .addAction(
                Notification.Action.Builder(
                    android.graphics.drawable.Icon.createWithResource(this, R.drawable.ms_close),
                    if (status.active.size > 1) "Cancel all" else "Cancel",
                    PendingIntent.getService(this, 1, cancel, PendingIntent.FLAG_IMMUTABLE),
                ).build()
            )
            .build()
    }

    private fun online(): Boolean {
        val connectivity = getSystemService(ConnectivityManager::class.java)
        val capabilities = connectivity.getNetworkCapabilities(connectivity.activeNetwork) ?: return false
        return capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
            capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
    }

    override fun onDestroy() {
        cancelAll()
        scope.cancel()
        if (wakeLock.isHeld) wakeLock.release()
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        const val CANCEL = "com.mandalsuraj.hushpen.download.CANCEL"
        const val OPEN_MODELS = "com.mandalsuraj.hushpen.OPEN_MODELS"
        private const val START = "com.mandalsuraj.hushpen.download.START"
        private const val MODEL = "model"
        private const val CHANNEL = "hushpen-downloads"
        private const val NOTIFICATION = 7343
        private const val FAILED = 7344

        fun startIntent(context: Context, id: String): Intent = Intent(context, DownloadService::class.java).setAction(START).putExtra(MODEL, id)

        internal fun pageActionFor(voice: Boolean): String = if (voice) MainActivity.OPEN_READ_ALOUD else OPEN_MODELS
    }
}
