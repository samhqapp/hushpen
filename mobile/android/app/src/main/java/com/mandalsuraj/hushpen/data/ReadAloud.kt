package com.mandalsuraj.hushpen.data

import android.content.SharedPreferences
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.SystemClock
import com.mandalsuraj.hushpen.core.SpeechSink

data class ReadAloudPrefs(val model: String = DefaultModel, val voice: String = "", val speed: Float = 1f) {
    /** Takes the first of the downloaded models when the chosen one is not among them. Each model has its own voices. */
    fun among(downloaded: List<String>) = if (downloaded.isEmpty() || model in downloaded) this else copy(model = downloaded.first(), voice = "")

    internal fun write(editor: SharedPreferences.Editor): SharedPreferences.Editor = editor
        .putString("readAloud.model", model)
        .putString("readAloud.voice", voice)
        .putFloat("readAloud.speed", speed)

    companion object {
        const val DefaultModel = "kokoro-82m-int8"

        /** Makes voices from a recording, which only a computer does. A phone that has it from an earlier version can delete it. */
        const val VoiceEncoder = "neutts-voice-encoder-q8_0"

        /** NeuTTS Mini 1, the model that also reads in the voices that a person made with an earlier version. */
        const val OwnVoicesModel = "neutts-mini-1-q8_0"

        /** The longest name the core takes for such a voice. */
        const val NameLimit = 40
        val Speeds = listOf(0.75f, 1f, 1.25f, 1.5f)

        internal fun read(preferences: SharedPreferences) = ReadAloudPrefs(
            preferences.getString("readAloud.model", null)?.takeIf { it.isNotBlank() } ?: DefaultModel,
            preferences.getString("readAloud.voice", "").orEmpty(),
            preferences.getFloat("readAloud.speed", 1f).takeIf { it in Speeds } ?: 1f,
        )
    }
}

class PcmPlayer(private val heard: () -> Unit = {}, private val active: () -> Boolean) : SpeechSink {
    @Volatile private var track: AudioTrack? = null
    @Volatile private var stopped = false
    private var frames = 0L

    /** The sound output broke, such as when Android's sound service restarts. */
    private var lost = false

    override fun audio(sampleRate: UInt, pcm: ByteArray): Boolean {
        if (stopped || !active()) return false
        val out = track ?: open(sampleRate.toInt()).also {
            // Keep the track reachable by release() even when starting playback throws.
            track = it
            it.play()
            heard()
        }
        if (!write(out, pcm)) return false
        frames += pcm.size / 2
        return true
    }

    /** Waits for the last word. */
    fun finish() {
        val out = track ?: return
        // Android plays only once its buffer is full. Silence behind the last word pushes a short one through.
        write(out, ByteArray(out.bufferSizeInFrames * 2))
        var place = -1L
        var moved = 0L
        while (!lost && !stopped && active()) {
            val at = out.playbackHeadPosition.toLong() and 0xFFFFFFFFL
            if (at >= frames) return
            val now = SystemClock.elapsedRealtime()
            if (at != place) moved = now
            place = at
            lost = now - moved > StillMs
            Thread.sleep(20)
        }
        check(!lost || stopped) { "The sound stopped. Try again." }
    }

    private fun write(out: AudioTrack, pcm: ByteArray): Boolean {
        var offset = 0
        while (offset < pcm.size) {
            if (stopped || !active()) return false
            val wrote = out.write(pcm, offset, minOf(pcm.size - offset, ChunkBytes))
            if (wrote <= 0) {
                lost = !stopped
                return false
            }
            offset += wrote
        }
        return true
    }

    fun stop() {
        stopped = true
        runCatching {
            track?.pause()
            track?.flush()
        }
    }

    fun release() {
        runCatching { track?.release() }
        track = null
    }

    private fun open(rate: Int): AudioTrack {
        val format = AudioFormat.Builder()
            .setSampleRate(rate)
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
            .build()
        val least = AudioTrack.getMinBufferSize(rate, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT)
        return AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
            .setAudioFormat(format)
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(maxOf(least, rate))
            .build()
    }

    private companion object {
        const val ChunkBytes = 8192

        /** Another output, such as headphones that connect, takes less than this. */
        const val StillMs = 5_000L
    }
}
