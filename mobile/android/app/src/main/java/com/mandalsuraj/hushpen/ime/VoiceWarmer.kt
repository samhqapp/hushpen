package com.mandalsuraj.hushpen.ime

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

enum class Voice { Cold, Loading, Ready, Unavailable }

data class SpeechSource(
    val model: String,
    val threads: Int = 0,
    val desktop: String? = null,
    val online: String? = null,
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
    private val publish: (Voice, String) -> Unit,
) {
    private var generation = 0
    private var job: Job? = null
    private var current: SpeechSource? = null
    private var voice = Voice.Cold

    /** The model in [loaded] is most likely still in memory. It counts as ready, and only a check that takes longer shows. */
    fun warm(source: SpeechSource, refusal: String?, loaded: String? = null) {
        if (refusal == null && source == current && (voice == Voice.Loading || voice == Voice.Ready)) return
        val previous = job
        clear()
        if (refusal != null) return show(Voice.Unavailable, refusal)
        current = source
        if (source.remote) return show(Voice.Ready)
        val token = generation
        show(if (loaded == source.model) Voice.Ready else Voice.Loading)
        job = scope.launch {
            val slow = launch {
                delay(CHECK)
                show(Voice.Loading)
            }
            previous?.join()
            settle()
            val route = try {
                load()
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                if (token == generation) show(Voice.Unavailable, error.message ?: "The speech model did not load.")
                return@launch
            } finally {
                slow.cancel()
            }
            if (token != generation) return@launch
            if (route == SpeechRoute.Local(source.model)) show(Voice.Ready) else clear()
        }
    }

    /** While a check runs, its own answer counts. */
    fun invalidate(loaded: String?) {
        val source = current ?: return
        if (!source.remote && voice == Voice.Ready && job?.isActive != true && loaded != source.model) clear()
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

    private companion object {
        /** Milliseconds. A look at a model that is in memory took about 40. */
        const val CHECK = 150L
    }
}
