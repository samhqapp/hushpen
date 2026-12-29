package com.mandalsuraj.hushpen.data

/** One dictation. [raw] is what the speech model heard, and [cleanup] is "used" when a model cleaned it. */
data class HistoryItem(
    val id: String,
    val text: String,
    val raw: String,
    val createdMs: Long,
    val spokenMs: Long,
    val model: String?,
    val tookMs: Long = 0,
    val words: Int = 0,
    val language: String = "",
    val cleanup: String = "",
)

data class CleanupPreset(val id: String, val name: String, val prompt: String, val builtIn: Boolean)

data class OnlinePrefs(
    val enabled: Boolean = false,
    val baseUrl: String = "",
    val apiKey: String = "",
    val speechModel: String = "",
    val cleanupModel: String = "",
    val useForSpeech: Boolean = false,
    val useForCleanup: Boolean = false,
)

data class StorageItem(val id: String, val kind: String, val name: String, val bytes: Long, val lastUsedMs: Long, val retired: Boolean = false)

data class StorageUsage(val models: Long, val history: Long, val audio: Long, val cache: Long, val clipboard: Long) {
    val total get() = models + history + audio + cache + clipboard
}
