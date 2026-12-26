package com.mandalsuraj.hushpen.ime

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.media.audiofx.AcousticEchoCanceler
import android.media.audiofx.AudioEffect
import android.media.audiofx.AutomaticGainControl
import android.media.audiofx.NoiseSuppressor
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.io.File
import java.io.FileDescriptor
import java.io.RandomAccessFile
import java.io.SyncFailedException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.log10
import kotlin.math.sqrt

data class MicSettings(
    val noiseSuppressor: Boolean = false,
    val autoGain: Boolean = false,
    val echoCanceler: Boolean = false,
    val gain: Int = 100,
) {
    companion object {
        fun of(prefs: KeyboardPrefs) = MicSettings(prefs.noiseSuppressor, prefs.autoGain, prefs.echoCanceler, prefs.inputGain)
    }
}

/** Even a quiet room is never exactly zero. Android fills in zeros, and no error, when it keeps the sound from an app. */
internal class Silence {
    private var bytes = 0

    /** True once the last [LEAST_MS] held nothing but zeros. */
    fun hears(buffer: ByteArray, count: Int): Boolean {
        bytes = if ((0 until count).all { buffer[it] == 0.toByte() }) bytes + count else 0
        return bytes >= LEAST_MS * Microphone.SAMPLE_RATE / 1000 * 2
    }

    companion object {
        const val LEAST_MS = 1_500
        const val NOTICE = "No sound. Another app may be using the microphone."
    }
}

/** Android keeps new sound in memory for a while, and a phone that turns off loses it. Says when it must go to the disk. */
internal class Unsaved {
    private var bytes = 0
    private var wasSilent = false

    fun due(count: Int, silent: Boolean = false): Boolean {
        // Android can give us zeros instead of an error when a call takes the microphone.
        val interrupted = silent && !wasSilent
        wasSilent = silent
        bytes += count
        if (!interrupted && bytes < MOST_MS / 1000 * Microphone.SAMPLE_RATE * 2) return false
        bytes = 0
        return true
    }

    companion object {
        const val MOST_MS = 10_000
    }
}

/** Append PCM directly to one WAV. Its file length is the recovery position even before the header is finalized. */
internal class WavWriter(private val output: RandomAccessFile, private val limit: Long) {
    private var written = 0L

    init {
        output.setLength(0)
        output.write(Microphone.wavHeader(0))
    }

    /** False as soon as the last sample fits, even when the microphone read straddles the limit. */
    fun append(buffer: ByteArray, count: Int): Boolean {
        val size = minOf(count.toLong(), limit - written).toInt()
        output.write(buffer, 0, size)
        written += size
        return written < limit
    }

    fun finish() {
        output.seek(0)
        output.write(Microphone.wavHeader(written.toInt()))
    }
}

internal class Microphone(private val context: Context) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var recorder: AudioRecord? = null
    private var reader: Job? = null
    private enum class Phase { Off, On, Paused }
    private val phase = MutableStateFlow(Phase.Off)
    /** All sound from before the pause is in the file, or the recording is over. */
    private val rested = MutableStateFlow(false)
    private var failure: Throwable? = null
    private val operation = Mutex()
    private var effects: List<AudioEffect> = emptyList()
    private val mutableLevel = MutableStateFlow(0f)
    val level: StateFlow<Float> = mutableLevel.asStateFlow()
    private val mutableSilent = MutableStateFlow(false)
    /** Android gives this recording nothing, as when a call or another app has the microphone, or its switch is off. */
    val silent: StateFlow<Boolean> = mutableSilent.asStateFlow()
    private val session = AtomicInteger()

    private fun publishLevel(owner: Int, value: Float, silent: Boolean = false) = synchronized(session) {
        if (session.get() != owner) return@synchronized
        mutableLevel.value = value
        mutableSilent.value = silent
    }

    private fun resetLevel(): Int = synchronized(session) {
        mutableLevel.value = 0f
        mutableSilent.value = false
        session.incrementAndGet()
    }

    /**
     * A [lasting] recording survives a phone that turns off, except for its last seconds.
     *
     * The lock comes before the change of threads. Otherwise a [stop] right behind this could run first and leave the microphone on.
     */
    suspend fun start(file: File, maxBytes: Long, settings: MicSettings = MicSettings(), lasting: Boolean = false, onFailure: (Throwable) -> Unit) = operation.withLock { withContext(Dispatchers.IO) {
        require(maxBytes in 2..Int.MAX_VALUE.toLong() - 44 && maxBytes % 2 == 0L) { "Invalid recording limit." }
        check(recorder == null) { "Microphone is already recording." }
        val record = open(context)
        try {
            check(record.state == AudioRecord.STATE_INITIALIZED) { "The microphone did not open." }
            record.startRecording()
            check(record.recordingState == AudioRecord.RECORDSTATE_RECORDING) { "The microphone did not start." }
        } catch (error: Throwable) {
            record.release()
            throw error
        }
        recorder = record
        effects = enhance(record, settings)
        val gain = settings.gain
        failure = null
        rested.value = false
        phase.value = Phase.On
        val owner = resetLevel()
        reader = scope.launch(Dispatchers.IO) {
            try {
                RandomAccessFile(file, "rw").use { output ->
                    val wav = WavWriter(output, maxBytes)
                    val fd = output.fd
                    val buffer = ByteArray(READ_BYTES)
                    var silence = Silence()
                    val unsaved = Unsaved()
                    var saving: Job? = null
                    var flushDue = lasting
                    while (true) {
                        // After a stop or a pause Android still hands out the sound it holds, and then 0.
                        val asked = phase.value
                        val count = record.read(buffer, 0, buffer.size, AudioRecord.READ_BLOCKING)
                        if (count <= 0 && asked == Phase.Off) break
                        if (count <= 0 && asked == Phase.Paused) {
                            if (lasting) {
                                saving?.join()
                                save(fd)
                            }
                            publishLevel(owner, 0f)
                            silence = Silence()
                            rested.value = true
                            phase.first { it != Phase.Paused }
                            rested.value = false
                            continue
                        }
                        if (count < 0 && phase.value == Phase.On) error("Microphone read failed ($count).")
                        if (count > 0) {
                            val silent = silence.hears(buffer, count)
                            if (gain != 100) amplify(buffer, count, gain)
                            publishLevel(owner, loudness(buffer, count), silent)
                            check(wav.append(buffer, count)) { "The recording reached its maximum length." }
                            // Beside the reader: a slow disk must not hold up the sound.
                            if (lasting && unsaved.due(count, silent)) flushDue = true
                            if (flushDue && saving?.isActive != true) {
                                flushDue = false
                                saving = launch { save(fd) }
                            }
                        }
                    }
                    saving?.join()
                    wav.finish()
                }
            } catch (error: Throwable) {
                failure = error
                phase.value = Phase.Off
                onFailure(error)
            } finally {
                publishLevel(owner, 0f)
                rested.value = true
            }
        }
    } }

    /** Lets go of the microphone and keeps the file open, so [unpause] goes on in it. Nothing is heard meanwhile. */
    suspend fun pause() = operation.withLock { withContext(Dispatchers.IO) {
        val record = recorder ?: return@withContext
        if (!phase.compareAndSet(Phase.On, Phase.Paused)) return@withContext
        record.stop()
        // Otherwise a quick unpause would throw away the sound that is not read yet.
        withTimeoutOrNull(5_000) { rested.first { it } }
    } }

    /** Goes on after a [pause]. When Android does not give the microphone back, the recording stays paused. */
    suspend fun unpause() = operation.withLock { withContext(Dispatchers.IO) {
        val record = recorder ?: return@withContext
        if (phase.value != Phase.Paused) return@withContext
        record.startRecording()
        check(record.recordingState == AudioRecord.RECORDSTATE_RECORDING) { "The microphone did not start." }
        phase.value = Phase.On
        // Otherwise a quick pause would find the reader still at rest.
        withTimeoutOrNull(5_000) { rested.first { !it } }
    } }

    suspend fun stop() = operation.withLock { withContext(Dispatchers.IO) {
        resetLevel()
        val record = recorder ?: return@withContext
        phase.value = Phase.Off
        try {
            record.stop()
            // Not withTimeout: its error counts as a cancellation, and would end the work of the caller for good.
            val ended = withTimeoutOrNull(5_000) {
                reader?.join()
                true
            }
            check(ended == true) { "The recording could not be saved in time." }
        } finally {
            effects.forEach { runCatching { it.release() } }
            effects = emptyList()
            record.release()
            reader?.cancel()
            recorder = null
            reader = null
        }
        failure?.let { throw it }
    } }

    fun close(onClosed: () -> Unit) {
        scope.launch {
            try {
                stop()
            } catch (error: Exception) {
                Log.w("Hushpen", "Microphone shutdown failed.", error)
            } finally {
                onClosed()
                scope.cancel()
            }
        }
    }

    companion object {
        const val SAMPLE_RATE = 16_000

        /** One read is 40 ms of sound, so the wave gets a new level 25 times a second. */
        private const val READ_BYTES = SAMPLE_RATE * 2 / 25

        /** 5 s. Android throws away what nobody reads in time, and a phone that loads a model can hold the reader up. */
        private const val BUFFER_BYTES = SAMPLE_RATE * 2 * 5

        /** The recording goes on when this fails: Android still writes the sound to the disk, only later. */
        private fun save(file: FileDescriptor) = try {
            file.sync()
        } catch (problem: SyncFailedException) {
            Log.w("Hushpen", "The recording is not on the disk yet.", problem)
        }

        internal fun open(context: Context): AudioRecord {
            if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                error("Allow the microphone in Hushpen first.")
            }
            val bytes = AudioRecord.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
            check(bytes > 0) { "The microphone does not support 16 kHz audio." }
            return AudioRecord.Builder()
                .setAudioSource(MediaRecorder.AudioSource.VOICE_RECOGNITION)
                .setAudioFormat(AudioFormat.Builder().setSampleRate(SAMPLE_RATE)
                    .setChannelMask(AudioFormat.CHANNEL_IN_MONO).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                .setBufferSizeInBytes(maxOf(bytes, BUFFER_BYTES))
                .build()
        }

        private fun enhance(record: AudioRecord, settings: MicSettings): List<AudioEffect> {
            val id = record.audioSessionId
            return listOfNotNull(
                if (settings.noiseSuppressor && NoiseSuppressor.isAvailable()) NoiseSuppressor.create(id) else null,
                if (settings.autoGain && AutomaticGainControl.isAvailable()) AutomaticGainControl.create(id) else null,
                if (settings.echoCanceler && AcousticEchoCanceler.isAvailable()) AcousticEchoCanceler.create(id) else null,
            ).onEach { effect -> runCatching { effect.enabled = true } }
        }

        internal fun amplify(buffer: ByteArray, count: Int, gain: Int) {
            var index = 0
            while (index + 1 < count) {
                val sample = (buffer[index].toInt() and 0xff) or (buffer[index + 1].toInt() shl 8)
                val scaled = (sample * gain / 100).coerceIn(-32768, 32767)
                buffer[index] = scaled.toByte()
                buffer[index + 1] = (scaled shr 8).toByte()
                index += 2
            }
        }

        internal fun loudness(buffer: ByteArray, count: Int): Float {
            val samples = count / 2
            if (samples <= 0) return 0f
            var squares = 0.0
            for (index in 0 until samples) {
                val sample = (buffer[index * 2].toInt() and 255) or (buffer[index * 2 + 1].toInt() shl 8)
                squares += sample.toDouble() * sample
            }
            val rms = sqrt(squares / samples)
            if (rms < 1) return 0f
            return ((20 * log10(rms / 32768.0) + 55) / 45).coerceIn(0.0, 1.0).toFloat()
        }

        suspend fun sample(context: Context, settings: MicSettings, milliseconds: Int): ShortArray = withContext(Dispatchers.IO) {
            val record = open(context)
            var effects = emptyList<AudioEffect>()
            try {
                check(record.state == AudioRecord.STATE_INITIALIZED) { "The microphone did not open." }
                effects = enhance(record, settings)
                record.startRecording()
                val samples = ShortArray(SAMPLE_RATE * milliseconds / 1000)
                var filled = 0
                while (filled < samples.size) {
                    val count = record.read(samples, filled, samples.size - filled, AudioRecord.READ_BLOCKING)
                    check(count > 0) { "Microphone read failed ($count)." }
                    filled += count
                }
                samples
            } finally {
                effects.forEach { runCatching { it.release() } }
                runCatching { record.stop() }
                record.release()
            }
        }

        internal fun wavHeader(bytes: Int): ByteArray = ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN)
            .put("RIFF".toByteArray(Charsets.US_ASCII)).putInt(bytes + 36)
            .put("WAVEfmt ".toByteArray(Charsets.US_ASCII)).putInt(16)
            .putShort(1).putShort(1).putInt(SAMPLE_RATE).putInt(SAMPLE_RATE * 2)
            .putShort(2).putShort(16).put("data".toByteArray(Charsets.US_ASCII)).putInt(bytes).array()
    }
}
