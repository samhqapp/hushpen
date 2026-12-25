package com.mandalsuraj.hushpen.screens

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.Cloning
import com.mandalsuraj.hushpen.core.NewVoice
import com.mandalsuraj.hushpen.core.VoiceChoice
import com.mandalsuraj.hushpen.data.ReadAloudPrefs
import com.mandalsuraj.hushpen.notes.NoteKind
import com.mandalsuraj.hushpen.notes.Recording
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** The speech a voice is made from. [cut] says that the recording had more than a voice needs. */
@Immutable
data class CloneClip(val file: File, val lengthMs: Long, val cut: Boolean)

interface CloneData {
    /** Null until [load] has looked. */
    val cloning: StateFlow<Cloning?>
    val level: StateFlow<Float>
    val silent: StateFlow<Boolean>
    /** The new voice is heard, not only at work. */
    val heard: StateFlow<Boolean>
    /** What the person probably speaks, the most likely first. */
    val likelyLanguages: List<String>

    /** Gives the languages a voice can have. */
    suspend fun load(): List<VoiceChoice>
    /** [onEnd] is called when the microphone fails. [stopRecording] then says why. */
    suspend fun startRecording(onEnd: () -> Unit)
    suspend fun stopRecording()
    /** The speech in the file at [uri], or in the last recording. An earlier clip stays when this fails. */
    suspend fun clip(uri: String?): CloneClip
    /** What is said in the clip. */
    suspend fun words(): String
    suspend fun make(name: String, words: String, language: String): NewVoice
    suspend fun speak(text: String)
    fun stopSpeaking()
    /** Ends a recording and deletes the temporary files. */
    fun close()
}

@Immutable
data class CloneState(
    val languages: List<VoiceChoice> = emptyList(),
    val recording: Recording? = null,
    /** The clip is being made. */
    val reading: Boolean = false,
    val clip: CloneClip? = null,
    /** The words are being filled in. */
    val listening: Boolean = false,
    val words: String = "",
    val language: String = "",
    val name: String = "",
    val creating: Boolean = false,
    val made: NewVoice? = null,
    val speaking: Boolean = false,
    val notice: String? = null,
) {
    val busy get() = recording != null || reading || creating

    /** What the person has to do before the voice can be made. */
    val todo get() = when {
        clip == null -> "Record or choose a recording first"
        words.isBlank() -> if (listening) "Wait for the words, or type them" else "Enter the words in the recording"
        name.isBlank() -> "Enter a name"
        else -> null
    }
}

/** Makes a voice from a recording. It lives as long as its page, and a failure keeps everything that was entered. */
class CloneViewModel(private val data: CloneData, private val now: () -> Long = System::currentTimeMillis) : ViewModel() {
    val cloning get() = data.cloning
    val level get() = data.level
    val silent get() = data.silent
    val heard get() = data.heard
    private val mutableState = MutableStateFlow(CloneState())
    val state: StateFlow<CloneState> = mutableState
    private var job: Job? = null
    /** Completed with true to use the recording, with false to discard it. */
    private var ending: CompletableDeferred<Boolean>? = null
    /** The words that were filled in, not typed. */
    private var filledIn = ""

    init {
        work {
            val languages = data.load()
            val likely = data.likelyLanguages.firstOrNull { code -> languages.any { it.id == code } }
            mutableState.update { it.copy(languages = languages, language = likely ?: languages.first().id) }
        }
    }

    fun setWords(words: String) = mutableState.update { it.copy(words = words) }

    fun setLanguage(id: String) = mutableState.update { it.copy(language = id) }

    fun setName(name: String) = mutableState.update { it.copy(name = name.take(ReadAloudPrefs.NameLimit)) }

    fun record() = work {
        val end = CompletableDeferred<Boolean>()
        ending = end
        data.startRecording { end.complete(true) }
        mutableState.update { it.copy(recording = Recording("clone", NoteKind.Voice, now())) }
        val keep = withTimeoutOrNull(LONGEST_MS) { end.await() } ?: true
        mutableState.update { it.copy(recording = null, reading = keep) }
        try {
            data.stopRecording()
        } catch (problem: Exception) {
            if (keep) throw problem
        }
        if (keep) take(null)
    }

    fun stopRecording() { ending?.complete(true) }

    fun discard() { ending?.complete(false) }

    fun choose(uri: String) = work { take(uri) }

    private suspend fun take(uri: String?) {
        mutableState.update { it.copy(reading = true) }
        val clip = data.clip(uri)
        // Words that the person typed stay. They may have read them out again.
        mutableState.update { it.copy(clip = clip, reading = false, listening = true, words = if (it.words == filledIn) "" else it.words) }
        viewModelScope.launch {
            val words = try {
                data.words()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                "" // Without a speech model the person types the words.
            }
            // By now there may be another recording, which has its own words.
            if (state.value.clip !== clip) return@launch
            if (state.value.words.isBlank()) {
                filledIn = words
                setWords(words)
            }
            mutableState.update { it.copy(listening = false) }
        }
    }

    fun create() = work {
        val asked = state.value
        if (asked.todo != null) return@work
        mutableState.update { it.copy(creating = true) }
        val made = data.make(asked.name, asked.words, asked.language)
        mutableState.update { it.copy(made = made) }
    }

    /** Reads the words of the recording, so the language is right. */
    fun preview() {
        if (state.value.speaking) return data.stopSpeaking()
        work {
            mutableState.update { it.copy(speaking = true) }
            data.speak(state.value.words)
        }
    }

    /** One thing at a time. */
    private fun work(step: suspend () -> Unit) {
        if (job?.isActive == true) return
        mutableState.update { it.copy(notice = null) }
        job = viewModelScope.launch {
            try {
                step()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: Exception) {
                mutableState.update { it.copy(notice = problem.message ?: "The voice could not be made.") }
            } finally {
                mutableState.update { it.copy(recording = null, reading = false, creating = false, speaking = false) }
            }
        }
    }

    override fun onCleared() = data.close()

    companion object {
        /** A voice needs 5 to 8 seconds of speech. The rest is room to begin and to end. */
        const val LONGEST_MS = 10_000L
    }
}
