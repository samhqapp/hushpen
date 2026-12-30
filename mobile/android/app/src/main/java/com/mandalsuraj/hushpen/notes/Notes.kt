package com.mandalsuraj.hushpen.notes

import android.util.Log
import androidx.compose.runtime.Immutable
import com.mandalsuraj.hushpen.core.SyncNote
import com.mandalsuraj.hushpen.core.SyncPhase
import com.mandalsuraj.hushpen.core.SyncStatus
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

/** The application, as the repository needs it for sync. */
interface NotesHost {
    val notes: Notes
}

interface NoteSync {
    fun noteStoreId(): String
    suspend fun saveNoteForSync(note: Note, updatedMs: Long)
    suspend fun deleteNoteForSync(id: String)
    suspend fun syncedNotes(): List<SyncNote>
}

/** What turns a recording into text. The app's models do it, and tests have their own. */
interface NoteSpeech {
    /** The words of a short part of a recording. */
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
    /** Hears nothing until [unpause], which goes on in the same file. */
    suspend fun pause()
    suspend fun unpause()
    suspend fun stop()
}

/** [sinceMs] is when the sound of now began, or null in a pause. [beforeMs] is how much sound there was before that. */
@Immutable
data class Recording(val id: String, val kind: NoteKind, val sinceMs: Long?, val beforeMs: Long = 0) {
    val paused get() = sinceMs == null

    fun lengthMs(nowMs: Long): Long = beforeMs + if (sinceMs == null) 0 else (nowMs - sinceMs).coerceAtLeast(0)
}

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
    private val sync: NoteSync? = null,
    /**
     * True when there is something to record or to transcribe, and false when all of it is done. Between the two the app must
     * be kept alive: Android stops the work of an app that is not in front.
     */
    private val onWork: (Boolean) -> Unit = {},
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
    private val syncing = Mutex()
    private val working = Mutex()

    private val counting = Any()
    /** The recording is one, and so is each round of transcriptions. */
    @Volatile private var holds = 0
    /** A recording or a transcription is in work. */
    val busy get() = holds > 0

    /** A new recording [always] says so: only from the front may the microphone be used later in the background. */
    private fun hold(always: Boolean = false) = synchronized(counting) { if (holds++ == 0 || always) onWork(true) }

    private fun release() = synchronized(counting) { if (--holds == 0) onWork(false) }

    private suspend fun read() = withContext(io) { changes.withLock { publish() } }

    private fun publish() {
        mutableHandled.value = shelf.handled()
        mutableAll.value = shelf.all()
    }

    /** Reads the notes. A recording that the app left behind when it ended becomes text now. */
    suspend fun resume() {
        control.withLock {
            withContext(io) {
                shelf.all().filter { it.state == NoteState.Recording && it.id != mutableRecording.value?.id }
                    .forEach { finish(it, interrupted = true) }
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
            microphone.start(shelf.audio(note.id)) { scope.launch { stop(note.id) } }
        } catch (problem: Exception) {
            withContext(NonCancellable + io) { shelf.delete(listOf(note.id)) }
            mutableRecording.value = null
            throw problem
        }
        hold(always = true)
        read()
    }

    /** Lets go of the microphone until [unpause]. The recording stays one recording. */
    suspend fun pause() = control.withLock {
        val recording = mutableRecording.value?.takeUnless { it.paused } ?: return@withLock
        withContext(NonCancellable) {
            val length = recording.lengthMs(now())
            microphone.pause()
            mutableRecording.value = recording.copy(sinceMs = null, beforeMs = length)
        }
    }

    suspend fun unpause() = control.withLock {
        val recording = mutableRecording.value?.takeIf { it.paused } ?: return@withLock
        withContext(NonCancellable) {
            microphone.unpause()
            mutableRecording.value = recording.copy(sinceMs = now())
        }
    }

    /** Ends the recording and has it transcribed. */
    suspend fun stop() = stop(null)

    private suspend fun stop(endedId: String?) = control.withLock {
        val recording = mutableRecording.value ?: return@withLock
        // A late microphone failure from a discarded or stopped recording must never stop its successor.
        if (endedId != null && endedId != recording.id) return@withLock
        withContext(NonCancellable + io) {
            // The sound so far is on the disk even when the microphone fails now.
            try { microphone.stop() } catch (cancelled: CancellationException) { throw cancelled } catch (_: Exception) { }
            mutableRecording.value = null
            try {
                shelf.get(recording.id)?.let { finish(it, interrupted = endedId != null) }
                read()
            } finally {
                // The transcription takes over the hold. With a gap Android would not let the app start again in the background.
                transcribeWaiting(held = true)
            }
        }
    }

    /** Ends the recording and forgets it. */
    suspend fun discard() = control.withLock {
        val recording = mutableRecording.value ?: return@withLock
        withContext(NonCancellable + io) {
            try { microphone.stop() } catch (cancelled: CancellationException) { throw cancelled } catch (_: Exception) { }
            mutableRecording.value = null
            try {
                shelf.delete(listOf(recording.id))
                read()
            } finally {
                release()
            }
        }
    }

    private fun finish(note: Note, interrupted: Boolean) {
        val wav = shelf.audio(note.id)
        val length = if (wav.length() > Wav.HEADER) Wav.durationMs(wav) else 0
        if (length == 0L || (!interrupted && length < LEAST_MS)) return shelf.delete(listOf(note.id))
        Wav.repair(wav)
        shelf.put(note.copy(state = NoteState.Waiting, durationMs = length))
    }

    private fun transcribeWaiting(held: Boolean = false) {
        scope.launch {
            var holding = held
            try {
                working.withLock {
                    while (true) {
                        val note = withContext(io) { shelf.all().lastOrNull { it.state == NoteState.Waiting } } ?: break
                        if (!holding) hold()
                        holding = true
                        transcribe(note)
                    }
                }
            } finally {
                if (holding) release()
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
        val turns = if (note.kind == NoteKind.Meeting && speech.canLabel()) turns(note, wav) else emptyList()
        val lines = if (turns.isNullOrEmpty()) emptyList() else byPerson(note, wav, turns)
        val text = if (lines.isNotEmpty()) lines.joinToString("\n\n") { it.text } else speech.tidy(words(note, wav, listOf(Stretch(0, 0, note.durationMs))).single()).trim()
        check(text.isNotBlank()) { "No words were heard in this recording." }
        return note.copy(state = NoteState.Done, title = titleFrom(text), text = text, lines = lines, problem = if (turns == null) NO_LABELS else null)
    }

    /** The person deleted the note while it was in work. */
    private class Deleted : Exception()

    private fun wanted(note: Note) = mutableAll.value.orEmpty().any { it.id == note.id }

    /** The words of each stretch, read in short parts: a dictation has to wait for the part in work. */
    private suspend fun words(note: Note, wav: File, stretches: List<Stretch>): List<String> {
        val total = stretches.sumOf { it.endMs - it.startMs }.coerceAtLeast(1)
        var done = 0L
        val part = File(wav.parentFile, "${note.id}-part.wav")
        try {
            return stretches.map { stretch ->
                val heard = mutableListOf<String>()
                var from = stretch.startMs
                while (from < stretch.endMs) {
                    if (!wanted(note)) throw Deleted()
                    mutableProgress.value = NoteProgress(note.id, done.toFloat() / total, labeling = false)
                    val until = if (stretch.endMs - from <= PART_MS) stretch.endMs else Wav.pause(wav, from + PART_MS / 2, from + PART_MS)
                    Wav.cut(wav, from, until, part)
                    heard += speech.transcribe(part).trim()
                    done += until - from
                    from = until
                }
                heard.filter(String::isNotEmpty).joinToString(" ")
            }
        } finally {
            part.delete()
        }
    }

    /** Null when the speaker model fails. What was said matters more than who said it, so the meeting is still transcribed. */
    private suspend fun turns(note: Note, wav: File): List<Stretch>? {
        fun show(part: Float) { mutableProgress.value = NoteProgress(note.id, part, labeling = true) }
        show(0f)
        val turns = try {
            speech.turns(wav) {
                show(it)
                wanted(note)
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            Log.w("Hushpen", "The speakers of a meeting were not labeled.", problem)
            return null
        }
        return turns ?: throw Deleted()
    }

    private suspend fun byPerson(note: Note, wav: File, turns: List<Stretch>): List<NoteLine> {
        val parts = stretches(turns, note.durationMs)
        val texts = words(note, wav, covering(parts, note.durationMs))
        return joinLines(parts.zip(texts) { part, text -> NoteLine(part.speaker, part.startMs, part.endMs, text) })
            .map { it.copy(text = speech.tidy(it.text).trim()) }.filter { it.text.isNotEmpty() }
    }

    /** Transcribes a recording again, as after a failure or when the speaker model has arrived. */
    suspend fun again(id: String) {
        change(id) { if (it.state == NoteState.Recording) it else it.copy(state = NoteState.Waiting, problem = null) }
        transcribeWaiting()
    }

    suspend fun edit(id: String, edit: NoteEdit) = change(id) { old ->
        require(!edit.wouldBeEmpty(old)) { NoteEdit.EMPTY }
        val source = old.mirroredIn ?: old.titleEditedIn ?: old.bodyEditedIn
        edit.applyTo(old).copy(
            titleEditedIn = if (edit.title != null) source else old.titleEditedIn,
            bodyEditedIn = if (edit.body != null) source else old.bodyEditedIn,
            problem = old.problem?.removeSuffix(CLEAR_CONFLICT)?.trimEnd()?.ifEmpty { null },
        )
    }

    suspend fun name(id: String, speaker: Int, name: String) = change(id) {
        it.copy(names = if (name.isBlank()) it.names - speaker else it.names + (speaker to name.trim()))
    }

    suspend fun delete(ids: Collection<String>) = withContext(io) {
        changes.withLock {
            if (sync != null) {
                val notes = ids.mapNotNull(shelf::get).filterNot { it.localOnly }
                val rows = if (notes.any { it.untracked() }) sync.syncedNotes().associateBy { it.id } else emptyMap()
                for (note in notes) {
                    if (!note.untracked() || note.matches(rows[note.id])) sync.deleteNoteForSync(note.syncId)
                }
            }
            shelf.delete(ids)
            publish()
        }
    }

    private fun Note.pendingIn(source: String) = titleEditedIn == source || bodyEditedIn == source

    // A v2 phone edit lost the same markers that are absent on a brand new note, even after upgrading to v4.
    private fun Note.untracked() = mirroredIn == null && remoteId == null && titleEditedIn == null && bodyEditedIn == null

    private fun Note.matches(row: SyncNote?) = row != null && title == row.title && text == row.body

    private fun Note.mergeRow(row: SyncNote, source: String): Note {
        if (row.title.isBlank() && row.body.isBlank()) return this
        if (row.title == title && row.body == text) return this
        val incoming = NoteEdit(
            title = row.title.takeUnless { titleEditedIn == source },
            body = row.body.takeUnless { bodyEditedIn == source },
        )
        if (incoming.wouldBeEmpty(this)) {
            // Opposite clears cannot both stand. Keep the nonempty synced version and explain why.
            val warning = listOfNotNull(problem, CLEAR_CONFLICT).joinToString("\n")
            return withText(row.body).copy(title = row.title, problem = warning, mirroredIn = source, titleEditedIn = null, bodyEditedIn = null)
        }
        return withText(incoming.body ?: text).copy(title = incoming.title ?: title)
    }

    suspend fun syncNow(exchange: suspend () -> SyncStatus): SyncStatus = syncing.withLock {
        suspend fun round(): SyncStatus {
            var completed = false
            try {
                return exchange().also { completed = it.phase == SyncPhase.SYNCED }
            } finally {
                // An interrupted pull can still have committed some pages.
                mergeSync(completed)
            }
        }
        // Only a complete pull can supply the untouched fields for a new whole-row timestamp.
        prepareSync(includeEdits = false)
        val first = round()
        if (first.phase == SyncPhase.SYNCED && prepareSync(includeEdits = true)) round() else first
    }

    private fun Note.keepLocal(reason: String = DELETE_CONFLICT) = copy(
        localOnly = true, mirroredIn = null, remoteId = null, titleEditedIn = null, bodyEditedIn = null,
        problem = listOfNotNull(problem, reason).joinToString("\n"),
    )

    internal suspend fun prepareSync(includeEdits: Boolean = true) = withContext(io) {
        val mirror = sync ?: return@withContext false
        changes.withLock {
            val source = mirror.noteStoreId()
            val outgoing = shelf.all().filter {
                !it.localOnly && it.state == NoteState.Done && it.mirroredIn != source && (includeEdits || !it.pendingIn(source))
            }
            // A previous merge may have failed after the mirror committed incoming pages.
            val rows = if (outgoing.any { it.pendingIn(source) || it.untracked() }) mirror.syncedNotes().associateBy { it.id } else emptyMap()
            var saved = false
            try {
                for (note in outgoing) {
                    val row = rows[note.syncId]
                    if (note.untracked() && row != null) {
                        // A matching write may have reached the mirror just before the app stopped.
                        shelf.put(if (note.matches(row)) note.copy(mirroredIn = source) else note.keepLocal(UNTRACKED_CONFLICT))
                        continue
                    }
                    if (note.pendingIn(source) && row == null) {
                        shelf.put(note.keepLocal())
                        continue
                    }
                    val next = if (row != null && note.pendingIn(source)) note.mergeRow(row, source) else note
                    if (next.mirroredIn != source) {
                        mirror.saveNoteForSync(next, now())
                        saved = true
                    }
                    shelf.put(next.copy(mirroredIn = source))
                }
            } finally {
                if (outgoing.isNotEmpty()) publish()
            }
            saved
        }
    }

    suspend fun mergeSync(completed: Boolean = true) = withContext(NonCancellable + io) {
        val mirror = sync ?: return@withContext
        changes.withLock {
            val source = mirror.noteStoreId()
            val rows = mirror.syncedNotes().associateBy { it.id }.toMutableMap()
            try {
                for (note in shelf.all()) {
                    if (note.localOnly) continue
                    val row = rows.remove(note.syncId)
                    if (note.state != NoteState.Done) continue
                    val prepared = note.mirroredIn == source
                    if (!prepared && !note.pendingIn(source)) continue
                    if (row == null) {
                        if (note.pendingIn(source)) shelf.put(note.keepLocal()) else shelf.delete(listOf(note.id))
                        continue
                    }
                    val merged = note.mergeRow(row, source)
                    val next = when {
                        merged.title != row.title || merged.text != row.body -> merged.copy(mirroredIn = null)
                        prepared && completed && merged.pendingIn(source) -> merged.copy(titleEditedIn = null, bodyEditedIn = null)
                        else -> merged
                    }
                    if (next != note) shelf.put(next)
                }
                for (row in rows.values) {
                    // Never use an incoming ID as an audio path or navigation route.
                    shelf.put(Note(UUID.randomUUID().toString(), NoteKind.Found, row.title, row.body, row.createdMs, mirroredIn = source, remoteId = row.id))
                }
            } finally {
                publish()
            }
        }
    }

    suspend fun keep(found: FoundNote) = withContext(io) {
        changes.withLock {
            val note = Note(UUID.randomUUID().toString(), NoteKind.Found, found.title, found.text, found.createdMs, source = found.id)
            shelf.handle(found.id, note)
        }
        read()
    }

    suspend fun putAway(found: FoundNote) = withContext(io) {
        changes.withLock { shelf.handle(found.id) }
        read()
    }

    fun audio(id: String): File? = shelf.audio(id).takeIf { it.length() > Wav.HEADER }

    private suspend fun change(id: String, change: (Note) -> Note) = withContext(NonCancellable + io) {
        changes.withLock {
            shelf.get(id)?.let { old ->
                val next = change(old)
                val dirty = old.title != next.title || old.text != next.text || old.state != next.state
                shelf.put(if (dirty) next.copy(mirroredIn = null) else next)
            }
            publish()
        }
    }

    companion object {
        private const val UNTRACKED_CONFLICT = "This note differs from the synced version. Your copy is saved only on this phone."
        const val DELETE_CONFLICT = "Another device deleted this note. Your edits are saved only on this phone."
        const val CLEAR_CONFLICT = "Sync kept the other device’s version because clearing both fields would leave this note empty."
        /** The longest part. A mid-range tablet (Galaxy Tab S9 FE) reads it in about 6 s. */
        private const val PART_MS = 20_000L
        /** A tap on record and stop right after it is a mistake, not a note. */
        const val LEAST_MS = 600L
        /** Two hours, 230 MB on the disk. */
        const val LONGEST_MS = 2 * 60 * 60_000L
        /** Stands on a meeting that has its words and not its speakers. */
        const val NO_LABELS = "The speakers could not be labeled."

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
