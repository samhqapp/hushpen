package com.mandalsuraj.hushpen.data

import java.io.File

class StorageScanner(private val filesDir: File, private val cacheDir: File, private val dataDir: File, private val now: () -> Long = System::currentTimeMillis) {
    private val voices get() = File(dataDir, "models/tts")
    private val history get() = File(dataDir, "history")
    private val clipboard get() = File(filesDir, "clipboard")
    private val recordings get() = listOf(File(cacheDir, "dictation"), File(cacheDir, "import"))
    private val speakers get() = File(dataDir, "models/speakers")
    private val notes get() = File(filesDir, "notes").listFiles { file -> file.extension == "wav" }.orEmpty().toList()
    private val testClip get() = File(filesDir, "ime-test.wav")
    private val caches get() = listOf(
        File(dataDir, "cache/downloads") to "Unfinished downloads",
        File(dataDir, "logs") to "Logs",
        File(cacheDir, "export") to "Exported history",
        File(cacheDir, "clipboard") to "Shared clipboard copies",
    )

    /** [voiceNames] has the name of each voice model by its id, which is also the name of its folder. */
    fun items(models: List<StorageItem>, voiceNames: Map<String, String> = emptyMap()): List<StorageItem> = buildList {
        addAll(models)
        voices.listFiles()?.filter(File::isDirectory)?.forEach { add(folder("voice:${it.name}", "voice", voiceNames[it.name] ?: it.name, it)) }
        add(folder(SpeakersId, "model", "Speaker labels", speakers))
        add(folder(HistoryId, "history", "Dictation history", history))
        add(StorageItem(NotesId, "audio", "Recordings of notes", notes.sumOf(File::length), notes.maxOfOrNull(File::lastModified) ?: 0))
        recordings.flatMap { it.listFiles().orEmpty().toList() }.plus(testClip).filter(File::isFile).forEach {
            add(StorageItem("audio:${it.parentFile?.name}/${it.name}", "audio", it.name, it.length(), it.lastModified()))
        }
        caches.forEach { (folder, name) -> add(folder("cache:${folder.name}", "cache", name, folder)) }
        val known = (recordings + caches.map { it.first }).map { it.absolutePath }.toSet()
        val other = cacheDir.listFiles().orEmpty().filter { it.absolutePath !in known }
        add(StorageItem(OtherCacheId, "cache", "Temporary files", other.sumOf(::size), other.maxOfOrNull(File::lastModified) ?: 0))
        add(folder(ClipboardId, "clipboard", "Clipboard history", clipboard))
    }.filter { it.bytes > 0 }

    fun usage(items: List<StorageItem>): StorageUsage {
        fun of(vararg kinds: String) = items.filter { it.kind in kinds }.sumOf { it.bytes }
        return StorageUsage(of("model", "voice"), of("history"), of("audio"), of("cache"), of("clipboard"))
    }

    fun delete(id: String): Boolean {
        val kind = id.substringBefore(':')
        val name = id.substringAfter(':', "")
        return when {
            id == OtherCacheId -> {
                val known = (recordings + caches.map { it.first }).map { it.absolutePath }.toSet()
                cacheDir.listFiles().orEmpty().filter { it.absolutePath !in known }.forEach(File::deleteRecursively)
                true
            }
            // The text of a note stays. A recording in work is a new one.
            id == NotesId -> {
                notes.filter { now() - it.lastModified() > BusyMs }.forEach(File::delete)
                true
            }
            kind == "cache" -> caches.firstOrNull { it.first.name == name }?.first?.let(::empty) != null
            kind == "audio" -> audio(name)?.let { it.takeIf { now() - it.lastModified() > BusyMs }?.delete() ?: false } ?: true
            kind == "voice" -> safeName(name) && File(voices, name).deleteRecursively()
            else -> false
        }
    }

    private fun audio(name: String): File? {
        val folder = name.substringBefore('/')
        val file = name.substringAfter('/', "")
        if (!safeName(file)) return null
        if (folder == filesDir.name && file == testClip.name) return testClip.takeIf(File::isFile)
        return recordings.firstOrNull { it.name == folder }?.let { File(it, file) }?.takeIf(File::isFile)
    }

    private fun safeName(name: String) = name.isNotEmpty() && name != "." && name != ".." && '/' !in name && '\\' !in name

    private fun empty(folder: File) = folder.listFiles()?.forEach(File::deleteRecursively)

    private fun folder(id: String, kind: String, name: String, folder: File) =
        StorageItem(id, kind, name, size(folder), folder.walkBottomUp().filter(File::isFile).maxOfOrNull(File::lastModified) ?: 0)

    private fun size(file: File): Long = if (file.isFile) file.length() else file.walkBottomUp().filter(File::isFile).sumOf(File::length)

    companion object {
        const val HistoryId = "history"
        const val ClipboardId = "clipboard"
        const val SpeakersId = "speakers"
        const val NotesId = "audio:notes"
        const val OtherCacheId = "cache:other"
        const val ModelPrefix = "model:"
        const val VoicePrefix = "voice:"
        const val BusyMs = 2 * 60_000L
    }
}
