package com.mandalsuraj.hushpen.screens

import android.content.Context
import android.net.Uri
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.VoiceChoice
import com.mandalsuraj.hushpen.notes.FoundNote
import com.mandalsuraj.hushpen.notes.NoteKind
import com.mandalsuraj.hushpen.notes.Notes
import com.mandalsuraj.hushpen.notes.PhoneMicrophone
import java.io.File
import java.util.Locale
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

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
    override suspend fun rename(id: String, title: String) = notes.rename(id, title)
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

/** Each visit to the page has a folder of its own, so the end of one deletes nothing of the next. [background] outlives the page. */
internal class RepositoryClone(context: Context, private val repository: PhoneRepository, private val background: CoroutineScope) : CloneData {
    private val folder = File(visits(context.cacheDir), UUID.randomUUID().toString())
    private val take = File(folder, "take.wav")
    private val clip = File(folder, "clip.wav")
    private val microphone = PhoneMicrophone(context, repository)
    /** Held while a voice is made from the clip, which goes on without the page. */
    private val making = Mutex()
    override val cloning get() = repository.cloning
    override val level get() = microphone.level
    override val silent get() = microphone.silent
    override val heard get() = repository.voiceHeard
    override val likelyLanguages get() = listOf(repository.dictationPrefs.value.language, Locale.getDefault().language, "en")

    override suspend fun load(): List<VoiceChoice> {
        repository.initialize()
        repository.loadVoices()
        return repository.voiceLanguages()
    }

    override suspend fun startRecording(onEnd: () -> Unit) {
        withContext(Dispatchers.IO) { folder.mkdirs() }
        microphone.start(take, onEnd)
    }

    override suspend fun stopRecording() = microphone.stop()

    override suspend fun clip(uri: String?): CloneClip = try {
        val made = repository.makeClip(if (uri == null) Uri.fromFile(take) else Uri.parse(uri), clip)
        CloneClip(clip, made.durationMs.toLong(), made.cut)
    } finally {
        take.delete()
    }

    // Not transcribeRecording: that one may send the sound to a computer or a server, and it takes only 16 kHz. The clip has 24 kHz.
    override suspend fun words() = repository.transcribeFile(Uri.fromFile(clip), null)

    override suspend fun make(name: String, words: String, language: String) = making.withLock {
        repository.makeVoice(name, words, language, clip).also { folder.deleteRecursively() }
    }

    override suspend fun speak(text: String) = repository.speak(text)

    override fun stopSpeaking() = repository.stopSpeaking()

    override fun close() {
        stopSpeaking()
        background.launch(Dispatchers.IO) {
            making.withLock {
                try {
                    microphone.stop()
                } finally {
                    folder.deleteRecursively()
                }
            }
        }
    }

    companion object {
        /** The recordings of every visit. [com.mandalsuraj.hushpen.PhoneApplication] empties it when the app starts, for a visit that ended with the app. */
        fun visits(cacheDir: File) = File(cacheDir, "voice")
    }
}

class RepositoryHistory(private val repository: PhoneRepository) : HistoryData {
    override suspend fun history(query: String, limit: Int, offset: Int) = repository.history(query, limit, offset)
    override suspend fun item(id: String) = repository.historyItem(id)
    override suspend fun deleteHistory(ids: List<String>) = repository.deleteHistory(ids)
    override suspend fun exportHistory(format: String) = repository.exportHistory(format)
}
