package com.mandalsuraj.hushpen.data

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder

class MonoResampler(inputRate: Int, private val channels: Int) {
    init {
        // Both loops must advance, even when a decoder reports malformed audio metadata.
        require(inputRate > 0 && channels > 0) { "Invalid audio sample rate or channel count." }
    }

    private val step = inputRate.toDouble() / TargetRate
    private var position = 0.0
    private var consumed = 0L
    private var sum = 0f
    private var count = 0
    private var previous = 0f
    private var primed = false

    fun push(frames: FloatArray, length: Int, out: (Short) -> Unit) {
        var index = 0
        while (index + channels <= length) {
            var mono = 0f
            for (channel in 0 until channels) mono += frames[index + channel]
            index += channels
            accept(mono / channels, out)
        }
    }

    private fun accept(sample: Float, out: (Short) -> Unit) {
        if (step >= 1.0) {
            sum += sample
            count += 1
            consumed += 1
            if (consumed >= position + step) {
                out(pcm(sum / count))
                sum = 0f
                count = 0
                position += step
            }
            return
        }
        if (!primed) {
            primed = true
            previous = sample
            out(pcm(sample))
            position = step
            return
        }
        consumed += 1
        while (position <= consumed) {
            val weight = (position - (consumed - 1)).toFloat()
            out(pcm(previous + (sample - previous) * weight))
            position += step
        }
        previous = sample
    }

    private fun pcm(value: Float) = (value.coerceIn(-1f, 1f) * Short.MAX_VALUE).toInt().toShort()

    companion object {
        const val TargetRate = 16_000
    }
}

object AudioDecoder {
    private const val TimeoutUs = 10_000L

    fun wavHeader(dataBytes: Long): ByteArray = ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN).apply {
        put("RIFF".toByteArray())
        putInt((36 + dataBytes).coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
        put("WAVEfmt ".toByteArray())
        putInt(16)
        putShort(1)
        putShort(1)
        putInt(MonoResampler.TargetRate)
        putInt(MonoResampler.TargetRate * 2)
        putShort(2)
        putShort(16)
        put("data".toByteArray())
        putInt(dataBytes.coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
    }.array()

    fun toWav(source: File, target: File, cancelled: () -> Boolean = { false }) {
        val extractor = MediaExtractor()
        var codec: MediaCodec? = null
        try {
            extractor.setDataSource(source.absolutePath)
            val track = (0 until extractor.trackCount).firstOrNull {
                extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME).orEmpty().startsWith("audio/")
            } ?: error("This file has no audio.")
            val format = extractor.getTrackFormat(track)
            extractor.selectTrack(track)
            val decoder = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME)!!)
            codec = decoder
            decoder.configure(format, null, null, 0)
            decoder.start()
            RandomAccessFile(target, "rw").use { file ->
                file.setLength(0)
                file.write(wavHeader(0))
                val written = drain(extractor, decoder, format, file, cancelled)
                check(written > 0) { "This file has no audio." }
                file.seek(0)
                file.write(wavHeader(written))
            }
        } finally {
            runCatching { codec?.stop() }
            codec?.release()
            extractor.release()
        }
    }

    private fun drain(extractor: MediaExtractor, decoder: MediaCodec, input: MediaFormat, file: RandomAccessFile, cancelled: () -> Boolean): Long {
        var rate = input.getInteger(MediaFormat.KEY_SAMPLE_RATE)
        var channels = input.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
        var float = false
        var resampler = MonoResampler(rate, channels)
        val info = MediaCodec.BufferInfo()
        val pending = ByteBuffer.allocate(64 * 1024).order(ByteOrder.LITTLE_ENDIAN)
        var frames = FloatArray(0)
        var written = 0L
        var fed = false
        var done = false
        val sink = { sample: Short ->
            if (!pending.hasRemaining()) {
                file.write(pending.array(), 0, pending.position())
                pending.clear()
            }
            pending.putShort(sample)
            written += 2
        }
        while (!done) {
            check(!cancelled()) { "The transcription was cancelled." }
            if (!fed) {
                val slot = decoder.dequeueInputBuffer(TimeoutUs)
                if (slot >= 0) {
                    val size = extractor.readSampleData(decoder.getInputBuffer(slot)!!, 0)
                    if (size < 0) {
                        decoder.queueInputBuffer(slot, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                        fed = true
                    } else {
                        decoder.queueInputBuffer(slot, 0, size, extractor.sampleTime, 0)
                        extractor.advance()
                    }
                }
            }
            val slot = decoder.dequeueOutputBuffer(info, TimeoutUs)
            if (slot == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                val output = decoder.outputFormat
                rate = output.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                channels = output.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                float = output.containsKey(MediaFormat.KEY_PCM_ENCODING) && output.getInteger(MediaFormat.KEY_PCM_ENCODING) == AudioFormat.ENCODING_PCM_FLOAT
                resampler = MonoResampler(rate, channels)
            } else if (slot >= 0) {
                val buffer = decoder.getOutputBuffer(slot)!!.order(ByteOrder.LITTLE_ENDIAN)
                buffer.position(info.offset).limit(info.offset + info.size)
                val count = info.size / if (float) 4 else 2
                if (frames.size < count) frames = FloatArray(count)
                if (float) buffer.asFloatBuffer().get(frames, 0, count)
                else buffer.asShortBuffer().let { shorts -> for (index in 0 until count) frames[index] = shorts.get(index) / 32768f }
                resampler.push(frames, count, sink)
                decoder.releaseOutputBuffer(slot, false)
                done = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
            }
        }
        file.write(pending.array(), 0, pending.position())
        return written
    }
}
