package com.mandalsuraj.hushpen.notes

import androidx.compose.runtime.Immutable
import org.json.JSONArray
import org.json.JSONObject

enum class NoteKind { Voice, Meeting, Found }

/** Null keeps the latest stored field. An empty string clears it. */
data class NoteEdit(val title: String? = null, val body: String? = null) {
    fun wouldBeEmpty(note: Note) = (title ?: note.title).isBlank() && (body ?: note.text).isBlank()

    fun applyTo(note: Note): Note {
        val updated = body?.let(note::withText) ?: note
        return if (title == null) updated else updated.copy(title = title.trim())
    }

    companion object {
        const val EMPTY = "Add a title or some text to save this note."

        fun changes(originalTitle: String, originalBody: String, title: String, body: String): NoteEdit? {
            val changedTitle = title.takeUnless { it.trim() == originalTitle.trim() }
            val changedBody = body.takeUnless { it == originalBody }
            if (changedTitle == null && changedBody == null) return null
            return NoteEdit(changedTitle, changedBody)
        }
    }
}

/** [Waiting] has a recording and no text yet. A note stays [Failed] with its recording, so nothing spoken is lost. */
enum class NoteState { Recording, Waiting, Done, Failed }

/** What one person said without a break. [speaker] counts from 0 in the order in which people first speak. */
@Immutable
data class NoteLine(val speaker: Int, val startMs: Long, val endMs: Long, val text: String)

@Immutable
data class Note(
    val id: String,
    val kind: NoteKind,
    val title: String,
    val text: String,
    val createdMs: Long,
    val durationMs: Long = 0,
    val state: NoteState = NoteState.Done,
    val lines: List<NoteLine> = emptyList(),
    /** The names the person gave to speakers, by their number. */
    val names: Map<Int, String> = emptyMap(),
    /** The dictation a found note comes from. */
    val source: String? = null,
    val problem: String? = null,
    val mirroredIn: String? = null,
    val remoteId: String? = null,
    /** The mirror whose next incoming row must keep each local edit. */
    val titleEditedIn: String? = null,
    val bodyEditedIn: String? = null,
    /** A remote deletion won while edits were still pending. Keep the recording and edits on this phone. */
    val localOnly: Boolean = false,
) {
    val syncId get() = remoteId ?: id

    fun withText(body: String): Note {
        if (text == body) return this
        val paragraphs = body.split("\n\n")
        val updated = if (paragraphs.size == lines.size) {
            lines.mapIndexed { index, line -> line.copy(text = paragraphs[index]) }
        } else emptyList()
        return copy(text = body, lines = updated)
    }

    val speakers: List<Int> get() = lines.map { it.speaker }.distinct().sorted()
    /** One voice needs no label. */
    val labeled get() = speakers.size > 1

    fun nameOf(speaker: Int) = names[speaker]?.takeIf(String::isNotBlank) ?: "Speaker ${speaker + 1}"

    /** What Copy and Share give away. */
    fun plain(): String = if (!labeled) text else lines.joinToString("\n\n") { "${nameOf(it.speaker)}: ${it.text}" }
}

/** The first words of a note as its title, cut at the end of a sentence or between words. */
fun titleFrom(text: String, most: Int = 60): String {
    val line = text.trim().lineSequence().firstOrNull().orEmpty()
    val sentence = Regex("^.*?[.!?\u3002\uFF01\uFF1F](?=\\s|$)").find(line)?.value ?: line
    val plain = sentence.trim().trimEnd('.', ',', ';', ':', '\u3002')
    if (plain.length <= most) return plain
    val cut = plain.take(most + 1).substringBeforeLast(' ', plain.take(most)).trimEnd(',', ';', ':', ' ')
    return "$cut\u2026"
}

internal fun encodeLines(lines: List<NoteLine>): String = JSONArray().apply {
    lines.forEach { put(JSONArray().put(it.speaker).put(it.startMs).put(it.endMs).put(it.text)) }
}.toString()

internal fun decodeLines(text: String?): List<NoteLine> = if (text.isNullOrEmpty()) emptyList() else JSONArray(text).let { all ->
    List(all.length()) { index -> all.getJSONArray(index).let { NoteLine(it.getInt(0), it.getLong(1), it.getLong(2), it.getString(3)) } }
}

internal fun encodeNames(names: Map<Int, String>): String = JSONObject().apply { names.forEach { (speaker, name) -> put("$speaker", name) } }.toString()

internal fun decodeNames(text: String?): Map<Int, String> = if (text.isNullOrEmpty()) emptyMap() else JSONObject(text).let { all ->
    all.keys().asSequence().mapNotNull { key -> key.toIntOrNull()?.let { it to all.getString(key) } }.toMap()
}
