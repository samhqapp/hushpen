package com.mandalsuraj.hushpen.notes

import com.mandalsuraj.hushpen.ime.Microphone
import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** The recordings of the app's own microphone: 16 kHz, mono, 16 bits, after a header of 44 bytes. */
internal object Wav {
    const val HEADER = 44L
    private const val BYTES_PER_MS = Microphone.SAMPLE_RATE * 2 / 1000
    private const val QUIET_MS = 200L

    fun durationMs(file: File): Long = (file.length() - HEADER).coerceAtLeast(0) / BYTES_PER_MS

    fun bytesFor(ms: Long): Long = ms * BYTES_PER_MS

    /**
     * Writes the length into the header again. The microphone does that when it stops, so a recording that ended with
     * the app, or at its longest, still says that it is empty.
     */
    fun repair(file: File) = RandomAccessFile(file, "rw").use { wav ->
        val sound = (wav.length() - HEADER).coerceAtLeast(0) / 2 * 2
        wav.setLength(HEADER + sound)
        wav.seek(0)
        wav.write(Microphone.wavHeader(sound.toInt()))
        // Only after both the last PCM segment and its length are durable may the note leave Recording.
        wav.fd.sync()
    }

    /** The middle of the quietest moment between two times, so that a cut there splits no word. */
    fun pause(file: File, fromMs: Long, untilMs: Long): Long {
        val sound = ByteArray(bytesFor(untilMs - fromMs).toInt())
        RandomAccessFile(file, "r").use { wav ->
            wav.seek(HEADER + bytesFor(fromMs))
            wav.readFully(sound)
        }
        val samples = ByteBuffer.wrap(sound).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
        val quietest = (0..untilMs - fromMs - QUIET_MS step QUIET_MS / 4).minBy { at ->
            val first = (bytesFor(at) / 2).toInt()
            (first until first + (bytesFor(QUIET_MS) / 2).toInt()).sumOf { samples[it].toLong() * samples[it] }
        }
        return fromMs + quietest + QUIET_MS / 2
    }

    /** Copies a stretch of [source] into a recording of its own. */
    fun cut(source: File, startMs: Long, endMs: Long, target: File) = RandomAccessFile(source, "r").use { input ->
        val from = (HEADER + bytesFor(startMs.coerceAtLeast(0))).coerceAtMost(input.length())
        val until = (HEADER + bytesFor(endMs)).coerceIn(from, input.length())
        val sound = (until - from) / 2 * 2
        input.seek(from)
        target.outputStream().buffered().use { output ->
            output.write(Microphone.wavHeader(sound.toInt()))
            val buffer = ByteArray(64 * 1024)
            var left = sound
            while (left > 0) {
                val count = input.read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
                if (count <= 0) break
                output.write(buffer, 0, count)
                left -= count
            }
        }
    }
}
