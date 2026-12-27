package com.mandalsuraj.hushpen.ime

import com.mandalsuraj.hushpen.NO_SPEECH_MODEL
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

enum class Voice { Cold, Downloading, Loading, Ready, Remote, Unavailable }

data class SpeechSource(
    val model: String,
    val threads: Int = 0,
    val desktop: String? = null,
    val online: String? = null,
    val downloading: Boolean = false,
    val installed: Boolean = true,
) {
    val remote: Boolean get() = desktop != null || online != null
}

sealed interface SpeechRoute {
    data class Local(val model: String) : SpeechRoute
    data object Remote : SpeechRoute
}

internal class VoiceWarmer(
    private val scope: CoroutineScope,
    private val settle: suspend () -> Unit,
    private val load: suspend () -> SpeechRoute,
    private val loaded: () -> String?,
    private val publish: (Voice, String) -> Unit,
) {
    private var generation = 0
    private var job: Job? = null
    private var current: SpeechSource? = null
    private var voice = Voice.Cold

    fun warm(source: SpeechSource, refusal: String?) {
        if (refusal == null && source == current && (voice == Voice.Loading || voice == Voice.Ready && loaded() == source.model)) return
        val previous = job
        clear()
        if (refusal != null) return show(Voice.Unavailable, refusal)
        current = source
        if (source.remote) return show(Voice.Remote)
        if (source.downloading) return show(Voice.Downloading)
        if (!source.installed || source.model.isBlank()) return show(Voice.Unavailable, NO_SPEECH_MODEL)
        val token = generation
        show(Voice.Loading)
        job = scope.launch {
            previous?.join()
            settle()
            val route = try {
                load()
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                if (token == generation) show(Voice.Unavailable, error.message ?: "The speech model did not load.")
                return@launch
            }
            if (token != generation) return@launch
            if (route == SpeechRoute.Local(source.model) && loaded() == source.model) show(Voice.Ready) else show(Voice.Cold)
        }
    }

    /** A note or live transcription can also load or release the shared engine. */
    fun engineChanged() {
        val source = current ?: return
        if (source.remote || source.downloading || !source.installed || source.model.isBlank() || voice == Voice.Loading) return
        if (loaded() == source.model) show(Voice.Ready)
        else if (voice == Voice.Ready) show(Voice.Cold)
    }

    fun clear() {
        generation++
        job?.cancel()
        current = null
        show(Voice.Cold)
    }

    private fun show(next: Voice, note: String = "") {
        voice = next
        publish(next, note)
    }
}
