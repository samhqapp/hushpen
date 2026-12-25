package com.mandalsuraj.hushpen.notes

import androidx.compose.runtime.Immutable
import com.mandalsuraj.hushpen.data.HistoryItem
import java.io.File
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** What turns a recording into text. The app's models do it, and tests have their own. */
interface NoteSpeech {
    /** The words of a recording of any length. */
    suspend fun transcribe(wav: File): String
    suspend fun tidy(text: String): String
    /** Whether the model that tells speakers apart is on the device. */
    fun canLabel(): Boolean
    /** Who speaks when. The work ends, with null, soon after [onStep] returns false. */
    suspend fun turns(wav: File, onStep: (Float) -> Boolean): List<Stretch>?
}

/** The microphone of a note. */
interface NoteMicrophone {
    val level: StateFlow<Float>
    /** Android keeps the sound from the app, as during a call. */
    val silent: StateFlow<Boolean>
    /** [onEnd] is called when the recording ended by itself, at its longest or because of a failure. */
    suspend fun start(file: File, onEnd: () -> Unit)
    suspend fun stop()
}

@Immutable
data class Recording(val id: String, val kind: NoteKind, val startedMs: Long)

/** The note in work, and how much of it is done. */
@Immutable
data class NoteProgress(val id: String, val part: Float, val labeling: Boolean)

/**
 * The notes of this device. It records them, and turns one recording after the other into text. A recording that was not
 * finished when the app ended is picked up by [resume].
 */
class Notes(
    private val shelf: NoteShelf,
    private val speech: NoteSpeech,
    private val microphone: NoteMicrophone,
    private val scope: CoroutineScope,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val now: () -> Long = System::currentTimeMillis,
    /** Starts and ends what keeps a recording alive while the app is not in front. */
    private val onRecording: (Recording?) -> Unit = {},
) {
    private val mutableAll = MutableStateFlow<List<Note>?>(null)
    /** The newest first. Null until they are read. */
    val all: StateFlow<List<Note>?> = mutableAll
    private val mutableHandled = MutableStateFlow<Set<String>>(emptySet())
    val handled: StateFlow<Set<String>> = mutableHandled
    private val mutableRecording = MutableStateFlow<Recording?>(null)
    val recording: StateFlow<Recording?> = mutableRecording
    private val mutableProgress = MutableStateFlow<NoteProgress?>(null)
    val progress: StateFlow<NoteProgress?> = mutableProgress
    val level get() = microphone.level
    val silent get() = microphone.silent

    private val control = Mutex()
    private val changes = Mutex()
    private val working = Mutex()

    private suspend fun read() = withContext(io) {
        mutableHandled.value = shelf.handled()
        mutableAll.value = shelf.all()
    }

    /** Reads the notes. A recording that the app left behind when it ended becomes text now. */
    suspend fun resume() {
        control.withLock {
            withContext(io) {
                shelf.all().filter { it.state == NoteState.Recording && it.id != mutableRecording.value?.id }.forEach { finish(it) }
            }
        }
        read()
        transcribeWaiting()
    }

    suspend fun record(kind: NoteKind) = control.withLock {
        if (mutableRecording.value != null) return@withLock
        val note = Note(UUID.randomUUID().toString(), kind, "", "", now(), state = NoteState.Recording)
        // The note is there before the first sound, so a phone that runs out of power loses no recording.
        withContext(io) { shelf.put(note) }
        val recording = Recording(note.id, kind, note.createdMs)
        mutableRecording.value = recording
        try {
            microphone.start(shelf.audio(note.id)) { scope.launch { stop() } }
        } catch (problem: Exception) {
            withContext(NonCancellable + io) { shelf.delete(listOf(note.id)) }
            mutableRecording.value = null
            throw problem
        }
        onRecording(recording)
        read()
    }

    /** Ends the recording and has it transcribed. */
    suspend fun stop() = control.withLock {
        val recording = mutableRecording.value ?: return@withLock
        withContext(NonCancellable + io) {
            // The sound so far is on the disk even when the microphone fails now.
            try { microphone.stop() } catch (cancelled: CancellationException) { throw cancelled } catch (_: Exception) { }
            mutableRecording.value = null
            onRecording(null)
            shelf.get(recording.id)?.let { finish(it) }
            read()
        }
        transcribeWaiting()
    }

    /** Ends the recording and forgets it. */
    suspend fun discard() = control.withLock {
        val recording = mutableRecording.value ?: return@withLock
        withContext(NonCancellable + io) {
            try { microphone.stop() } catch (cancelled: CancellationException) { throw cancelled } catch (_: Exception) { }
            mutableRecording.value = null
            onRecording(null)
            shelf.delete(listOf(recording.id))
            read()
        }
    }

    private fun finish(note: Note) {
        val wav = shelf.audio(note.id)
        val length = if (wav.length() > Wav.HEADER) Wav.durationMs(wav) else 0
        if (length < LEAST_MS) return shelf.delete(listOf(note.id))
        Wav.repair(wav)
        shelf.put(note.copy(state = NoteState.Waiting, durationMs = length))
    }

    private fun transcribeWaiting() {
        scope.launch {
            working.withLock {
                while (true) transcribe(withContext(io) { shelf.all().lastOrNull { it.state == NoteState.Waiting } } ?: break)
            }
        }
    }

    private suspend fun transcribe(note: Note) {
        mutableProgress.value = NoteProgress(note.id, 0f, labeling = false)
        val done = try {
            withContext(io) { write(note) }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Deleted) {
            return
        } catch (problem: Exception) {
            note.copy(state = NoteState.Failed, problem = problem.message ?: "This recording could not be transcribed.")
        } finally {
            mutableProgress.value = null
        }
        // The person may have deleted it, or given it a name, while it was in work.
        change(note.id) { done.copy(title = it.title.ifBlank { done.title }, names = it.names) }
    }

    private suspend fun write(note: Note): Note {
        val wav = shelf.audio(note.id)
        check(wav.isFile) { "The recording was deleted." }
        val lines = if (note.kind == NoteKind.Meeting && speech.canLabel()) byPerson(note, wav) else emptyList()
        val text = if (lines.isNotEmpty()) lines.joinToString("\n\n") { it.text } else speech.tidy(speech.transcribe(wav).trim()).trim()
        check(text.isNotBlank()) { "No words were heard in this recording." }
        return note.copy(state = NoteState.Done, title = titleFrom(text), text = text, lines = lines, problem = null)
    }

    /** The person deleted the note while it was in work. */
    private class Deleted : Exception()

    private suspend fun byPerson(note: Note, wav: File): List<NoteLine> {
        fun wanted() = mutableAll.value.orEmpty().any { it.id == note.id }
        fun show(part: Float, labeling: Boolean) { mutableProgress.value = NoteProgress(note.id, part, labeling) }
        show(0f, labeling = true)
        val turns = speech.turns(wav) {
            show(it, labeling = true)
            wanted()
        } ?: throw Deleted()
        val parts = stretches(turns, note.durationMs)
        val heard = covering(parts, note.durationMs)
        val total = heard.sumOf { it.endMs - it.startMs }.coerceAtLeast(1)
        var done = 0L
        val cut = File(wav.parentFile, "${note.id}-part.wav")
        try {
            return joinLines(parts.zip(heard) { part, whole ->
                if (!wanted()) throw Deleted()
                show(done.toFloat() / total, labeling = false)
                Wav.cut(wav, whole.startMs, whole.endMs, cut)
                val text = speech.transcribe(cut).trim()
                done += whole.endMs - whole.startMs
                NoteLine(part.speaker, part.startMs, part.endMs, text)
            }).map { it.copy(text = speech.tidy(it.text).trim()) }.filter { it.text.isNotEmpty() }
        } finally {
            cut.delete()
        }
    }

    /** Transcribes a recording again, as after a failure or when the speaker model has arrived. */
    suspend fun again(id: String) {
        change(id) { if (it.state == NoteState.Recording) it else it.copy(state = NoteState.Waiting, problem = null) }
        transcribeWaiting()
    }

    suspend fun rename(id: String, title: String) = change(id) { it.copy(title = title.trim()) }

    suspend fun name(id: String, speaker: Int, name: String) = change(id) {
        it.copy(names = if (name.isBlank()) it.names - speaker else it.names + (speaker to name.trim()))
    }

    suspend fun delete(ids: Collection<String>) = withContext(io) {
        changes.withLock { shelf.delete(ids) }
        read()
    }

    suspend fun keep(found: FoundNote) = withContext(io) {
        changes.withLock {
            shelf.put(Note(UUID.randomUUID().toString(), NoteKind.Found, found.title, found.text, found.createdMs, source = found.id))
            shelf.handle(found.id)
        }
        read()
    }

    suspend fun putAway(found: FoundNote) = withContext(io) {
        shelf.handle(found.id)
        read()
    }

    fun audio(id: String): File? = shelf.audio(id).takeIf { it.length() > Wav.HEADER }

    private suspend fun change(id: String, change: (Note) -> Note) = withContext(NonCancellable + io) {
        changes.withLock { shelf.get(id)?.let { shelf.put(change(it)) } }
        read()
    }

    companion object {
        /** A tap on record and stop right after it is a mistake, not a note. */
        const val LEAST_MS = 600L
        /** Two hours, 230 MB on the disk. */
        const val LONGEST_MS = 2 * 60 * 60_000L

        fun matching(notes: List<Note>, query: String): List<Note> {
            val words = query.trim().split(' ').filter(String::isNotEmpty)
            return if (words.isEmpty()) notes else notes.filter { note ->
                val all = "${note.title}\n${note.plain()}"
                words.all { all.contains(it, ignoreCase = true) }
            }
        }

        fun found(history: List<HistoryItem>, handled: Set<String>) = NoteFinder.findAll(history, handled)
    }
}
