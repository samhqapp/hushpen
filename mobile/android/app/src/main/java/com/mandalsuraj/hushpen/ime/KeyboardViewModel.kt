package com.mandalsuraj.hushpen.ime

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.SystemClock
import android.util.Log
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.BuildConfig
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.Dictation
import com.mandalsuraj.hushpen.core.DictationEffect
import com.mandalsuraj.hushpen.core.DictationEvent
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

data class KeyboardState(
    val phase: String = "idle",
    val notice: String = "",
    val shift: Boolean = false,
    val symbols: Boolean = false,
    val canUndo: Boolean = false,
    val canDictate: Boolean = true,
    val capsLock: Boolean = false,
)

class KeyboardViewModel(
    private val context: Context,
    private val repository: PhoneRepository,
) : ViewModel() {
    private val mutableState = MutableStateFlow(KeyboardState())
    val state = mutableState.asStateFlow()
    val prefs = repository.keyboardPrefs
    private var machine = Dictation(MAX_MINUTES)
    private val events = Channel<Pair<Dictation, DictationEvent>>(Channel.UNLIMITED)
    private val microphone = Microphone(context)
    private val audio = mutableMapOf<ULong, File>()
    private val jobs = mutableMapOf<ULong, Job>()
    private var insert: ((String) -> Boolean)? = null
    val inputOpen: Boolean get() = insert != null
    private var activeCapture: ULong? = null
    private var stopping: Job? = null
    private var deadline: Job? = null
    private var autoShifted = false
    private var lastShiftTap = 0L
    private var warming: Job? = null
    private var release: Job? = null
    private val folder = File(context.cacheDir, "dictation")

    init {
        viewModelScope.launch {
            for ((owner, event) in events) {
                if (owner !== machine) continue
                try {
                    for (effect in owner.handle(event, now())) {
                        if (owner !== machine) break
                        execute(owner, effect)
                    }
                    if (owner === machine) mutableState.value = mutableState.value.copy(phase = owner.snapshot(now()).state)
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    if (owner !== machine) continue
                    mutableState.value = mutableState.value.copy(notice = error.message ?: "Dictation failed.")
                    val snapshot = owner.snapshot(now())
                    events.trySend(owner to if (snapshot.state == "transcribing") {
                        DictationEvent.TranscribeFailed(snapshot.session)
                    } else DictationEvent.CaptureFailed)
                } finally {
                    if (owner === machine) schedule(owner)
                }
            }
        }
    }

    fun openInput(canDictate: Boolean, deliver: (String) -> Boolean) {
        closeInput()
        insert = deliver
        autoShifted = false
        mutableState.value = KeyboardState(canDictate = canDictate)
    }

    fun closeInput() {
        insert = null
        deadline?.cancel()
        deadline = null
        jobs.values.forEach { it.cancel() }
        jobs.clear()
        repository.cancelSpeech()
        val previous = machine
        machine = Dictation(MAX_MINUTES)
        previous.close()
        val files = audio.values.toList()
        audio.clear()
        activeCapture = null
        val previousStop = stopping
        stopping = viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            withContext(NonCancellable) {
                previousStop?.join()
                runCatching { microphone.stop() }
                    .onFailure { Log.w("Hushpen", "Microphone shutdown failed.", it) }
                withContext(Dispatchers.IO) { files.forEach(File::delete) }
            }
        }
        scheduleRelease()
    }

    /** Loads the selected speech model ahead of use, so Finish goes straight to transcription. */
    fun warm() {
        release?.cancel()
        release = null
        if (!state.value.canDictate || warming?.isActive == true) return
        if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) return
        if (repository.serverState.value.running) return
        warming = viewModelScope.launch {
            try {
                stopping?.join()
                repository.loadSelectedModel()
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                Log.i("Hushpen", "Speech model preload skipped.", error)
            }
        }
    }

    /** Keeps the model loaded for the chosen idle time after the keyboard closes. */
    private fun scheduleRelease() {
        release?.cancel()
        val minutes = prefs.value.warmMinutes
        release = viewModelScope.launch {
            if (minutes > 0) delay(minutes * 60_000L)
            releaseNow()
        }
    }

    /** Frees the model now unless a dictation is running. Used for low memory too. */
    fun releaseNow() {
        if (inputOpen && state.value.phase in BusyPhases) return
        warming?.cancel()
        viewModelScope.launch {
            stopping?.join()
            runCatching { repository.releaseSpeech() }
                .onFailure { Log.w("Hushpen", "Speech release failed.", it) }
        }
    }

    /** Called when the same editor restarts input, so a running dictation keeps going. */
    fun refreshInput(canDictate: Boolean) {
        if (state.value.canDictate != canDictate) mutableState.value = state.value.copy(canDictate = canDictate)
    }

    fun toggle() = dictate(DictationEvent.Toggle)
    fun holdDown() = dictate(DictationEvent.HoldDown)
    fun holdUp() = send(DictationEvent.HoldUp)
    fun cancel() = send(DictationEvent.Cancel)
    fun recover() = send(DictationEvent.Recover)

    /** One tap shifts the next letter. A quick second tap locks capitals, as on iOS. */
    fun shiftTap() {
        val now = SystemClock.uptimeMillis()
        val current = state.value
        autoShifted = false
        mutableState.value = when {
            current.capsLock -> current.copy(capsLock = false, shift = false)
            current.shift && prefs.value.capsLock && now - lastShiftTap < DOUBLE_TAP_MS -> current.copy(capsLock = true, shift = false)
            else -> current.copy(shift = !current.shift)
        }
        lastShiftTap = now
    }

    /** Follows the editor's capitalization at the cursor, but never undoes a shift the user set. */
    fun autoShift(on: Boolean) {
        val current = state.value
        if (current.capsLock) return
        if (!prefs.value.autoCap) {
            if (autoShifted && current.shift) mutableState.value = current.copy(shift = false)
            autoShifted = false
            return
        }
        if (on && !current.shift) {
            autoShifted = true
            mutableState.value = current.copy(shift = true)
        } else if (!on && current.shift && autoShifted) {
            autoShifted = false
            mutableState.value = current.copy(shift = false)
        }
    }

    fun symbols() {
        mutableState.value = mutableState.value.copy(symbols = !state.value.symbols)
    }

    fun typed() {
        autoShifted = false
        mutableState.value = mutableState.value.copy(shift = false, canUndo = false)
        lastShiftTap = 0L
    }

    fun setUndo(available: Boolean) {
        mutableState.value = mutableState.value.copy(canUndo = available)
    }

    fun notice(text: String) {
        mutableState.value = mutableState.value.copy(notice = text)
    }

    private fun dictate(event: DictationEvent) {
        if (!inputOpen) return
        if (!state.value.canDictate) {
            notice("Dictation is off in password fields.")
            return
        }
        send(event)
    }

    private fun send(event: DictationEvent) {
        if (inputOpen) events.trySend(machine to event)
    }

    private fun schedule(owner: Dictation) {
        deadline?.cancel()
        deadline = null
        if (!inputOpen) return
        val milliseconds = owner.nextWakeMs(now())?.toLong() ?: return
        deadline = viewModelScope.launch {
            delay(milliseconds)
            if (owner === machine && inputOpen) events.trySend(owner to DictationEvent.Tick)
        }
    }

    private suspend fun execute(owner: Dictation, effect: DictationEffect) {
        when (effect) {
            is DictationEffect.StartCapture -> {
                stopping?.join()
                if (owner !== machine) return
                check(context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                    "Allow the microphone in Hushpen first."
                }
                mutableState.value = mutableState.value.copy(notice = "", canUndo = false)
                folder.mkdirs()
                val file = File.createTempFile("session-", ".wav", folder)
                audio[effect.session] = file
                val test = File(context.filesDir, "ime-test.wav")
                if (BuildConfig.DEBUG && test.isFile) {
                    withContext(Dispatchers.IO) { test.copyTo(file, overwrite = true) }
                } else {
                    microphone.start(file, MAX_MINUTES.toLong() * 60 * Microphone.SAMPLE_RATE * 2) { error ->
                        viewModelScope.launch {
                            if (owner === machine) notice(error.message ?: "Microphone capture failed.")
                        }
                        events.trySend(owner to DictationEvent.CaptureFailed)
                    }
                    activeCapture = effect.session
                }
            }
            is DictationEffect.StopCapture -> {
                try {
                    stopCapture(effect.session)
                } catch (error: Exception) {
                    dropAudio(effect.session)
                    throw error
                }
                if (!effect.keep) dropAudio(effect.session)
            }
            is DictationEffect.HoldCapture -> stopCapture(effect.session)
            is DictationEffect.DropAudio -> dropAudio(effect.session)
            is DictationEffect.Transcribe -> {
                val file = audio[effect.session] ?: error("The recording is missing.")
                jobs[effect.session] = viewModelScope.launch {
                    try {
                        val text = repository.transcribe(file)
                        events.send(owner to DictationEvent.Transcribed(effect.session, text))
                    } catch (error: CancellationException) {
                        throw error
                    } catch (error: Exception) {
                        if (owner === machine) notice(error.message ?: "Speech recognition failed.")
                        events.send(owner to DictationEvent.TranscribeFailed(effect.session))
                    }
                }
            }
            is DictationEffect.CancelTranscribe -> {
                repository.cancelSpeech()
                jobs.remove(effect.session)?.cancel()
            }
            is DictationEffect.Clean -> {
                jobs[effect.session] = viewModelScope.launch {
                    try {
                        val text = repository.cleanup(effect.raw)
                        events.send(owner to DictationEvent.Cleaned(effect.session, text))
                    } catch (error: CancellationException) {
                        throw error
                    } catch (error: Exception) {
                        if (owner === machine) notice(error.message ?: "Text cleanup failed.")
                        events.send(owner to DictationEvent.Cleaned(effect.session, effect.raw))
                    }
                }
            }
            is DictationEffect.StopLlm -> jobs.remove(effect.session)?.cancel()
            is DictationEffect.Insert -> {
                val inserted = !effect.copy && (insert?.invoke(effect.text) == true)
                events.send(owner to if (inserted) DictationEvent.Inserted(effect.session) else DictationEvent.InsertFailed(effect.session))
            }
            is DictationEffect.SaveRow -> {
                jobs.remove(effect.session)
                dropAudio(effect.session)
            }
            is DictationEffect.Notify -> notice(effect.code)
            is DictationEffect.MaxDurationWarning -> notice("${effect.secondsLeft} seconds left.")
            is DictationEffect.Cue, is DictationEffect.UpdatePasteLast, DictationEffect.PasteLast -> Unit
            is DictationEffect.Edit -> error("Keyboard editing is unavailable.")
        }
    }

    private suspend fun stopCapture(session: ULong) {
        if (activeCapture == session) {
            activeCapture = null
            microphone.stop()
        }
    }

    private suspend fun dropAudio(session: ULong) {
        stopCapture(session)
        audio.remove(session)?.let { file -> withContext(Dispatchers.IO) { file.delete() } }
    }

    private fun now() = SystemClock.elapsedRealtime().toULong()

    override fun onCleared() {
        closeInput()
        microphone.close { }
        machine.close()
        events.close()
    }

    companion object {
        private const val MAX_MINUTES: ULong = 6u
        private const val DOUBLE_TAP_MS = 350L
        private val BusyPhases = setOf("listening", "transcribing", "cleaning", "inserting")
    }
}
