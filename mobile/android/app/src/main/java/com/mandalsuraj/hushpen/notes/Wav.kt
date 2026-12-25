package com.mandalsuraj.hushpen.notes

import com.mandalsuraj.hushpen.ime.Microphone
import java.io.File
import java.io.RandomAccessFile

/** The recordings of the app's own microphone: 16 kHz, mono, 16 bits, after a header of 44 bytes. */
internal object Wav {
    const val HEADER = 44L
    private const val BYTES_PER_MS = Microphone.SAMPLE_RATE * 2 / 1000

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
