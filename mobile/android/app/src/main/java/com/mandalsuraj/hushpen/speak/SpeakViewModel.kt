package com.mandalsuraj.hushpen.speak

import androidx.compose.runtime.Immutable
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

interface SpeakData {
    /** True once the first word is heard. */
    val heard: StateFlow<Boolean>
    suspend fun hasVoice(): Boolean
    /** Returns once a voice is ready, such as one that still downloads. */
    suspend fun awaitVoice()
    suspend fun speak(text: String)
    fun stop()
}

@Immutable
data class SpeakState(val text: String = "", val loading: Boolean = true, val hasVoice: Boolean = true, val speaking: Boolean = false, val notice: String? = null)

/** Reads the text that another app handed over, piece by piece, because the voices take a limited length at once. */
class SpeakViewModel(private val data: SpeakData) : ViewModel() {
    private val mutableState = MutableStateFlow(SpeakState())
    val state: StateFlow<SpeakState> = mutableState
    val heard = data.heard
    private var work: Job? = null

    /** Takes the place of a text that is still read. */
    fun open(text: String) {
        mutableState.update { it.copy(text = text.trim()) }
        speak()
    }

    fun speak() {
        val before = work
        val text = state.value.text
        if (before?.isActive == true) data.stop()
        before?.cancel()
        work = viewModelScope.launch {
            before?.join()
            mutableState.update { it.copy(notice = null, speaking = text.isNotEmpty()) }
            try {
                if (!data.hasVoice()) {
                    mutableState.update { it.copy(loading = false, hasVoice = false, speaking = false) }
                    data.awaitVoice()
                }
                mutableState.update { it.copy(loading = false, hasVoice = true, speaking = text.isNotEmpty()) }
                pieces(text).forEach { data.speak(it) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: Exception) {
                mutableState.update { it.copy(loading = false, notice = problem.message ?: "The text could not be read.") }
            } finally {
                mutableState.update { it.copy(speaking = false) }
            }
        }
    }

    fun stop() {
        if (work?.isActive != true) return
        work?.cancel()
        data.stop()
    }

    override fun onCleared() = stop()

    companion object {
        /** The core takes 20000 bytes, and a letter has up to 4. */
        const val Longest = 5_000

        /** Cuts after a sentence or a line, else at a space, so no word breaks in two. */
        internal fun pieces(text: String, longest: Int = Longest): List<String> = buildList {
            var rest = text.trim()
            while (rest.length > longest) {
                val room = rest.take(longest)
                val end = room.indexOfLast { it in ".!?\n\u3002\uFF01\uFF1F" }.takeIf { it >= longest / 2 }
                    ?: room.indexOfLast(Char::isWhitespace).takeIf { it > 0 }
                    ?: if (room.last().isHighSurrogate()) longest - 2 else longest - 1
                add(rest.take(end + 1).trim())
                rest = rest.drop(end + 1).trim()
            }
            if (rest.isNotEmpty()) add(rest)
        }.filter(String::isNotEmpty)
    }
}
