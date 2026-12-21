package com.mandalsuraj.hushpen.ime

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

enum class Voice { Cold, Loading, Ready, Unavailable }

data class SpeechSource(
    val model: String,
    val threads: Int = 0,
    val serving: Boolean = false,
    val desktop: String? = null,
    val online: String? = null,
) {
    val remote: Boolean get() = desktop != null || online != null
    val contention: String? get() = if (serving && !remote) "The speech model is serving a desktop." else null
}

sealed interface SpeechRoute {
    data class Local(val model: String) : SpeechRoute
    data object Remote : SpeechRoute
}

internal class VoiceWarmer(
    private val scope: CoroutineScope,
    private val settle: suspend () -> Unit,
    private val load: suspend () -> SpeechRoute,
    private val publish: (Voice, String) -> Unit,
) {
    private var generation = 0
    private var job: Job? = null
    private var current: SpeechSource? = null
    private var voice = Voice.Cold

    fun warm(source: SpeechSource, refusal: String?) {
        val blocked = refusal ?: source.contention
        if (blocked == null && source == current && (voice == Voice.Loading || voice == Voice.Ready)) return
        val previous = job
        clear()
        if (blocked != null) return show(Voice.Unavailable, blocked)
        current = source
        if (source.remote) return show(Voice.Ready)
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
            if (route == SpeechRoute.Local(source.model)) show(Voice.Ready) else clear()
        }
    }

    fun invalidate(loaded: String?) {
        val source = current ?: return
        if (!source.remote && voice == Voice.Ready && loaded != source.model) clear()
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
