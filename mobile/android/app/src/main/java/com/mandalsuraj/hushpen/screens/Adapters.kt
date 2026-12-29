package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.notes.FoundNote
import com.mandalsuraj.hushpen.notes.NoteEdit
import com.mandalsuraj.hushpen.notes.NoteKind
import com.mandalsuraj.hushpen.notes.Notes

class RepositoryHome(private val repository: PhoneRepository) : HomeData {
    override suspend fun activity() = repository.activity(sinceMs = 0)
    override suspend fun recent() = repository.history("", limit = HomeViewModel.RECENT, offset = 0)
    override suspend fun storage() = repository.storage()
}

class RepositoryNotes(private val repository: PhoneRepository, private val notes: Notes) : NotesData {
    override val all get() = notes.all
    override val handled get() = notes.handled
    override val recording get() = notes.recording
    override val progress get() = notes.progress
    override val level get() = notes.level
    override val silent get() = notes.silent
    override val labels get() = repository.speakerLabels
    override suspend fun resume() {
        repository.initialize()
        notes.resume()
    }
    override suspend fun history() = repository.history("", NotesViewModel.LOOKED_THROUGH, 0)
    override suspend fun record(kind: NoteKind) = notes.record(kind)
    override suspend fun pause() = notes.pause()
    override suspend fun unpause() = notes.unpause()
    override suspend fun stop() = notes.stop()
    override suspend fun discard() = notes.discard()
    override suspend fun again(id: String) = notes.again(id)
    override suspend fun edit(id: String, edit: NoteEdit) = notes.edit(id, edit)
    override suspend fun name(id: String, speaker: Int, name: String) = notes.name(id, speaker, name)
    override suspend fun delete(ids: Collection<String>) = notes.delete(ids)
    override suspend fun keep(found: FoundNote) = notes.keep(found)
    override suspend fun putAway(found: FoundNote) = notes.putAway(found)
    override fun audio(id: String) = notes.audio(id)
}

class RepositoryStorage(private val repository: PhoneRepository) : StorageData {
    override suspend fun storage() = repository.storage()
    override suspend fun storageItems() = repository.storageItems()
    override suspend fun deleteStorage(ids: List<String>) = repository.deleteStorage(ids)
}

class RepositoryHistory(private val repository: PhoneRepository) : HistoryData {
    override suspend fun history(query: String, limit: Int, offset: Int) = repository.history(query, limit, offset)
    override suspend fun item(id: String) = repository.historyItem(id)
    override suspend fun deleteHistory(ids: List<String>) = repository.deleteHistory(ids)
    override suspend fun exportHistory(format: String) = repository.exportHistory(format)
}
