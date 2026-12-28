package com.mandalsuraj.hushpen.screens

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.SpeakerModel
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.notes.FoundNote
import com.mandalsuraj.hushpen.notes.Note
import com.mandalsuraj.hushpen.notes.NoteEdit
import com.mandalsuraj.hushpen.notes.NoteKind
import com.mandalsuraj.hushpen.notes.NoteProgress
import com.mandalsuraj.hushpen.notes.NoteState
import com.mandalsuraj.hushpen.notes.Notes
import com.mandalsuraj.hushpen.notes.Recording
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext

interface NotesData {
    val all: StateFlow<List<Note>?>
    val handled: StateFlow<Set<String>>
    val recording: StateFlow<Recording?>
    val progress: StateFlow<NoteProgress?>
    val level: StateFlow<Float>
    val silent: StateFlow<Boolean>
    /** The model that labels the speakers. */
    val labels: StateFlow<SpeakerModel>
    suspend fun resume()
    suspend fun history(): List<HistoryItem>
    suspend fun record(kind: NoteKind)
    suspend fun pause()
    suspend fun unpause()
    suspend fun stop()
    suspend fun discard()
    suspend fun again(id: String)
    suspend fun edit(id: String, edit: NoteEdit)
    suspend fun name(id: String, speaker: Int, name: String)
    suspend fun delete(ids: Collection<String>)
    suspend fun keep(found: FoundNote)
    suspend fun putAway(found: FoundNote)
    fun audio(id: String): File?
}

@Immutable
data class NotesState(
    /** The notes are read, so an empty list really means that there are none. */
    val loaded: Boolean = false,
    val query: String = "",
    /** All that fit the search, without the one that is being recorded. */
    val notes: List<Note> = emptyList(),
    /** Dictations that read like a note. A search leaves them out. */
    val found: List<FoundNote> = emptyList(),
)

/** Voice notes, meetings, and the notes found among the dictations. */
class NotesViewModel(private val data: NotesData) : ViewModel() {
    private val query = MutableStateFlow("")
    private val history = MutableStateFlow<List<HistoryItem>>(emptyList())
    private val mutableNotice = MutableStateFlow<String?>(null)
    val notice: StateFlow<String?> = mutableNotice
    val recording get() = data.recording
    val progress get() = data.progress
    val level get() = data.level
    val silent get() = data.silent
    val labels get() = data.labels

    private val found: Flow<List<FoundNote>> = combine(history, data.handled) { items, handled -> Notes.found(items, handled) }

    val state: StateFlow<NotesState> = combine(data.all, query, found) { all, query, found ->
        val kept = all.orEmpty().filter { it.state != NoteState.Recording }
        NotesState(all != null, query, Notes.matching(kept, query), if (query.isBlank()) found else emptyList())
    }.stateIn(viewModelScope, SharingStarted.Eagerly, NotesState())

    fun refresh() = run {
        data.resume()
        history.value = data.history()
    }

    fun search(text: String) = query.update { text }

    fun record(kind: NoteKind) = run { data.record(kind) }
    fun togglePause() = run { if (data.recording.value?.paused == true) data.unpause() else data.pause() }
    fun stop() = run { data.stop() }
    fun discard() = run { data.discard() }
    fun again(id: String) = run { data.again(id) }
    fun edit(id: String, edit: NoteEdit) = run { data.edit(id, edit) }
    fun name(id: String, speaker: Int, name: String) = run { data.name(id, speaker, name) }
    fun delete(id: String) = run { data.delete(listOf(id)) }
    fun keep(found: FoundNote) = run { data.keep(found) }
    fun putAway(found: FoundNote) = run { data.putAway(found) }

    /** Every note, whatever the search shows. Null while they are not read yet. */
    val all get() = data.all

    suspend fun audio(id: String): File? = withContext(Dispatchers.IO) { data.audio(id) }

    private fun run(action: suspend () -> Unit): Deferred<Boolean> = viewModelScope.async {
        try {
            mutableNotice.value = null
            action()
            true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            mutableNotice.value = problem.message ?: "The notes could not be changed."
            false
        }
    }

    companion object {
        /** So many of the newest dictations are looked through for notes. */
        const val LOOKED_THROUGH = 200
    }
}
