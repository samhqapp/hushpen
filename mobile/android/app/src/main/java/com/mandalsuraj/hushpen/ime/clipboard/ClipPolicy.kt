package com.mandalsuraj.hushpen.ime.clipboard

import androidx.compose.runtime.Immutable
import java.security.MessageDigest

@Immutable
data class Clip(
    val id: Long,
    val preview: String,
    val file: String?,
    val mime: String?,
    val pinned: Boolean,
    val createdMs: Long,
) {
    val image: Boolean get() = file != null
}

internal data class ClipMeta(val id: Long, val pinned: Boolean, val createdMs: Long)

internal object ClipPolicy {
    const val HOT = 20
    const val PAGE = 30
    const val PREVIEW_CHARS = 240
    const val MAX_TEXT_CHARS = 100_000
    const val MAX_IMAGE_BYTES = 25L * 1024 * 1024
    const val THUMB_PX = 256
    private const val DAY_MS = 86_400_000L

    fun expired(rows: List<ClipMeta>, now: Long, maxAgeDays: Int, maxItems: Int): List<Long> {
        val cutoff = if (maxAgeDays > 0) now - maxAgeDays * DAY_MS else Long.MIN_VALUE
        return rows.filterNot { it.pinned }
            .sortedWith(compareByDescending<ClipMeta> { it.createdMs }.thenByDescending { it.id })
            .filterIndexed { index, row -> index >= maxItems || row.createdMs < cutoff }
            .map { it.id }
    }

    /** Android stamps each copy with its time. A copy without a time always counts as new. */
    fun isNew(copiedMs: Long, seenMs: Long): Boolean = copiedMs == 0L || copiedMs != seenMs

    fun hash(text: String): String = hex(MessageDigest.getInstance("SHA-256").digest(text.toByteArray()))

    fun hex(bytes: ByteArray): String {
        val digits = "0123456789abcdef"
        val out = CharArray(bytes.size * 2)
        for (index in bytes.indices) {
            val value = bytes[index].toInt() and 0xff
            out[index * 2] = digits[value ushr 4]
            out[index * 2 + 1] = digits[value and 0xf]
        }
        return String(out)
    }

    fun sampleSize(width: Int, height: Int, target: Int): Int {
        var sample = 1
        while (maxOf(width, height) / (sample * 2) >= target) sample *= 2
        return sample
    }

    fun extension(mime: String?): String = when (mime?.lowercase()) {
        "image/png" -> "png"
        "image/gif" -> "gif"
        "image/webp" -> "webp"
        "image/heic", "image/heif" -> "heic"
        else -> "jpg"
    }

    fun accepts(offered: Array<String>?, mime: String): Boolean = offered.orEmpty().any { pattern ->
        pattern == mime || pattern == "*/*" || (pattern.endsWith("/*") && mime.startsWith(pattern.dropLast(1)))
    }
}
