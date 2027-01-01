package com.mandalsuraj.hushpen.ime

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.SystemClock
import android.util.Log
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.CleanStep
import com.mandalsuraj.hushpen.BuildConfig
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.Dictation
import com.mandalsuraj.hushpen.core.DictationEffect
import com.mandalsuraj.hushpen.core.DictationEvent
import com.mandalsuraj.hushpen.core.Gif
import com.mandalsuraj.hushpen.ime.clipboard.Clip
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardHub
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardProvider
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.firstOrNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

data class KeyboardState(
    val phase: String = "idle",
    val retrySession: ULong? = null,
    val notice: String = "",
    /** Counts the notices, so the bar shows the same one again when it happens again. */
    val noticed: Int = 0,
    val retryNotice: Int? = null,
    val shift: Boolean = false,
    val symbols: Boolean = false,
    val canUndo: Boolean = false,
    /** Whether this keyboard changed the text of the field, and whether its Undo key was the last to do so. */
    val changed: Boolean = false,
    val undone: Boolean = false,
    val canDictate: Boolean = true,
    val capsLock: Boolean = false,
    val hasSelection: Boolean = false,
    val editing: Boolean = false,
    /** Selected text is being cleaned up. No dictation starts meanwhile. */
    val cleaning: Boolean = false,
    /** A cancelled cleanup has not stopped yet. The microphone and the cleanup tools wait for it. */
    val cancelling: Boolean = false,
    /** The part that is being cleaned up, and how many there are. */
    val part: Int = 0,
    val parts: Int = 0,
    val speaking: Boolean = false,
    val canSpeak: Boolean = true,
    val voice: Voice = Voice.Cold,
    val voiceNote: String = "",
    /** Suggestions for the word at the cursor. */
    val words: List<String> = emptyList(),
) {
    internal val offersRetry get() = canDictate && retrySession != null && (notice.isEmpty() || retryNotice == noticed)

    internal fun expireNotice(id: Int) = if (noticed == id) copy(notice = "") else this
}

internal fun MutableStateFlow<KeyboardState>.postNotice(scope: CoroutineScope, text: String): Job? {
    val next = value.copy(notice = text, noticed = value.noticed + 1)
    value = next
    // A failed dictation sets its retry session after its own notice. Only later notices expire.
    if (text.isEmpty() || next.retrySession == null) return null
    return scope.launch {
        delay(noticeMs(text))
        value = value.expireNotice(next.noticed)
    }
}

internal class NoticeTimer(
    private val scope: CoroutineScope,
    private val state: MutableStateFlow<KeyboardState>,
) {
    private var restore: Job? = null

    fun post(text: String) {
        restore?.cancel()
        restore = state.postNotice(scope, text)
    }

    /** Ends any pending retry-restore timer and clears a notice posted while cleanup ran. */
    fun clear() {
        restore?.cancel()
        restore = null
        if (state.value.notice.isNotEmpty()) state.value = state.value.copy(notice = "")
    }

    fun cancel() {
        restore?.cancel()
        restore = null
    }
}

/**
 * The one cleanup of selected text. A cancelled one ends only when the model has stopped, and a model
 * that is still loading has to finish that first. Until then it stays [busy], in this field and in the
 * next one, so no new work starts, and [state] says that the controls wait.
 */
internal class CleanupJob(private val scope: CoroutineScope, private val state: MutableStateFlow<KeyboardState>) {
    private var job: Job? = null

    val busy get() = job != null

    fun start(work: suspend () -> Unit) {
        job = scope.launch { work() }
    }

    /** The work is through. */
    fun done() {
        job = null
        state.value = state.value.copy(cleaning = false, cancelling = false)
    }

    /** Cancels the work and shows that at once. [onStopped] runs when the model has stopped. */
    fun cancel(showCancelled: () -> Unit = {}, onStopped: () -> Unit) {
        val running = job?.takeIf { it.isActive } ?: return
        running.cancel()
        state.value = state.value.copy(cleaning = false, cancelling = true)
        showCancelled()
        scope.launch {
            running.join()
            if (job !== running) return@launch
            job = null
            state.value = state.value.copy(cancelling = false)
            onStopped()
        }
    }

    /** The state of a field that has just opened. */
    fun carried(fresh: KeyboardState) = fresh.copy(cancelling = busy)
}

class KeyboardViewModel(
    private val context: Context,
    private val repository: PhoneRepository,
) : ViewModel(), KeyModel {
    private val mutableState = MutableStateFlow(KeyboardState())
    val state = mutableState.asStateFlow()
    val prefs = repository.keyboardPrefs
    val cleanup = repository.cleanupEnabled
    val presets = repository.presets
    val dictation = repository.dictationPrefs
    val languages = repository.speechLanguages
    val models = repository.models
    val selectedModel = repository.selectedModel
    val needsCleanupModel = repository.needsCleanupModel
    val recentEmoji = repository.recentEmoji
    val emojiTones = repository.emojiTones
    val voiceHeard = repository.voiceHeard
    private val mutablePartial = MutableStateFlow("")
    val partial = mutablePartial.asStateFlow()
    val clipboard = ClipboardHub(context, viewModelScope) { prefs.value }
    internal val gifs = Gifs(viewModelScope, ClipboardProvider.gifs(context), { checkNotNull(GifSource.open)() }, { inputOpen && prefs.value.gifs })
    private val mutableSending = MutableStateFlow<String?>(null)

    /** The GIF that still loads before it goes to the app. */
    val sending = mutableSending.asStateFlow()
    private var delivery: Job? = null
    var editor: KeyboardEditor? = null

    /** The steps of one dictation. It is made for the first one, not each time the keyboard opens. */
    private var machine: Dictation? = null
    private val events = Channel<Pair<Dictation, DictationEvent>>(Channel.UNLIMITED)
    private val microphone = Microphone(context)
    val level = microphone.level
    val silent = microphone.silent
    private val audio = mutableMapOf<ULong, File>()
    private val jobs = mutableMapOf<ULong, Job>()
    private var insert: ((String) -> Boolean)? = null
    val inputOpen: Boolean get() = insert != null
    private var activeCapture: ULong? = null

    /** When the microphone began to listen. */
    var since = 0L
        private set
    private var closing: Job? = null
    private var stopping: Job? = null
    private var deadline: Job? = null
    private var autoShifted = false
    private var lastShiftTap = 0L
    private var symbolTyped = false
    private var searching = false
    private var shiftAfterSearch = false
    private var wanted = false
    private var release: Job? = null
    private var releasing: Job? = null
    private val warmer = VoiceWarmer(
        viewModelScope,
        settle = {
            stopping?.join()
            releasing?.cancelAndJoin()
        },
        load = { repository.loadSelectedModel() },
        loaded = { repository.loadedSpeech.value },
        publish = { voice, note -> mutableState.value = state.value.copy(voice = voice, voiceNote = note) },
    )
    private val folder = File(context.cacheDir, "dictation")
    private val takes = mutableMapOf<ULong, Take>()
    private val lives = mutableMapOf<ULong, Deferred<ULong?>>()
    private val saving = Mutex()
    private val pictures = Mutex()
    private val cues = DictationCues()
    private val audioManager: AudioManager? = context.getSystemService(AudioManager::class.java)
    private var focus: AudioFocusRequest? = null
    private var last: String? = null
    private var speech: Job? = null
    private val tidy = CleanupJob(viewModelScope, mutableState)

    private class Take(val edit: String?, val start: Int) {
        val started = SystemClock.elapsedRealtime()
        var stopped = 0L
        var raw = ""
        var language = ""
    }

    init {
        // The first call into the core loads its libraries. Without this the first key press or panel would wait for them.
        viewModelScope.launch {
            try {
                repository.initialize()
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                Log.w("Hushpen", "The keyboard did not get its models and presets.", error)
            }
            EmojiData.load(context)
        }
        viewModelScope.launch {
            repository.speechSources.collect {
                if (wanted) {
                    if (state.value.phase in BusyPhases || state.value.cleaning) warmer.clear() else warm()
                }
            }
        }
        viewModelScope.launch { repository.loadedSpeech.collect { warmer.engineChanged() } }
        viewModelScope.launch { prefs.map { it.gifs }.distinctUntilChanged().collect { if (!it) endGifs() } }
        viewModelScope.launch {
            for ((owner, event) in events) {
                if (owner !== machine || !accepts(event, owner.snapshot(now()).state)) continue
                try {
                    for (effect in owner.handle(event, now())) {
                        if (owner !== machine) break
                        execute(owner, effect)
                    }
                    if (owner === machine) {
                        val busy = state.value.phase in BusyPhases
                        val snapshot = owner.snapshot(now())
                        val retry = snapshot.recoverableSession?.takeIf {
                            snapshot.state == "failed" && it == snapshot.session && audio[it]?.isFile == true
                        }
                        val current = state.value
                        mutableState.value = current.copy(
                            phase = snapshot.state,
                            retrySession = retry,
                            retryNotice = if (retry != null && retry != current.retrySession) current.noticed else current.retryNotice,
                        )
                        if (busy && wanted && state.value.phase !in BusyPhases) warm()
                    }
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    if (owner !== machine) continue
                    notice(error.message ?: "Dictation failed.")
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
        gifs.opened()
        autoShifted = false
        symbolTyped = false
        searching = false
        mutableState.value = tidy.carried(KeyboardState(canDictate = canDictate, canSpeak = state.value.canSpeak, speaking = state.value.speaking, noticed = state.value.noticed))
    }

    /**
     * Android says more than once that an input ends. Only the first time has something to close. A field that may come
     * back gets [grace] milliseconds for it, and [refreshInput] then goes on where it was.
     */
    fun closeInput(grace: Long = 0) {
        closing?.cancel()
        if (!inputOpen && machine == null) return
        if (grace > 0) {
            closing = viewModelScope.launch {
                delay(grace)
                closeInput()
            }
            return
        }
        insert = null
        notices.cancel()
        stopCleaning()
        endGifs()
        wanted = false
        warmer.clear()
        deadline?.cancel()
        deadline = null
        // Only the keyboard's own work ends here. The app may be reading a recording at the same time.
        val speaking = lives.isNotEmpty() || jobs.values.any { it.isActive }
        jobs.values.forEach { it.cancel() }
        jobs.clear()
        if (speaking) repository.cancelSpeech()
        machine?.close()
        machine = null
        lives.values.forEach(::endLive)
        lives.clear()
        takes.clear()
        mutablePartial.value = ""
        releaseFocus()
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
        wanted = true
        // A cleanup of selected text needs the memory. The speech model comes back after it.
        if (state.value.phase in BusyPhases || state.value.cleaning || tidy.busy) return
        warmer.warm(repository.speechSource(), refusal())
    }

    private fun refusal(): String? = when {
        !state.value.canDictate -> "Dictation is off in password fields."
        context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED -> NO_MICROPHONE
        else -> null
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
        if (!repository.speechSource().remote) warmer.clear()
        releasing = viewModelScope.launch {
            stopping?.join()
            runCatching { repository.releaseSpeech() }
                .onFailure { Log.w("Hushpen", "Speech release failed.", it) }
        }
    }

    /** Called when the same editor restarts input, so a running dictation keeps going. */
    fun refreshInput(canDictate: Boolean) {
        closing?.cancel()
        if (state.value.canDictate != canDictate) mutableState.value = state.value.copy(canDictate = canDictate)
    }

    override fun update(change: (KeyboardPrefs) -> KeyboardPrefs) = settle { repository.updateKeyboard(change) }
    fun useEmoji(emoji: String) = settle { repository.useEmoji(emoji) }
    fun setEmojiTone(emoji: String, toned: String) = settle { repository.setEmojiTone(emoji, toned) }
    fun loadStickers() = settle(pictures) { Stickers.load(context) }
    fun deleteSticker(file: File) = settle(pictures) { Stickers.delete(context, file) }

    fun sendSticker(file: File) {
        viewModelScope.launch {
            if (editor?.pasteImage(file, ClipboardProvider.type(file.name)) != true) notice("The sticker could not be sent here.")
        }
    }

    /** A second tap on a GIF that still loads takes it back. */
    internal fun sendGif(gif: Gif) {
        delivery?.cancel()
        if (sending.value == gif.id) {
            mutableSending.value = null
            return
        }
        mutableSending.value = gif.id
        delivery = viewModelScope.launch {
            try {
                if (editor?.pasteImage(gifs.file(gif), "image/gif") != true) notice("The GIF could not be sent here.")
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                notice("The GIF did not load.")
            }
            mutableSending.value = null
        }
    }

    private fun endGifs() {
        delivery?.cancel()
        mutableSending.value = null
        gifs.clear()
    }

    fun addStickers() {
        try {
            context.startActivity(Intent(context, StickerPickerActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (error: RuntimeException) {
            Log.w("Hushpen", "The picture picker did not open.", error)
            notice("The picture picker did not open.")
        }
    }

    fun setCleanup(enabled: Boolean) = settle { repository.setCleanup(enabled) }
    fun selectPreset(id: String) = settle { repository.selectPreset(id) }
    fun setLanguage(code: String) = settle { repository.updateDictation { it.withLanguage(code) } }

    private fun settle(turn: Mutex = saving, change: suspend () -> Unit) {
        viewModelScope.launch {
            try {
                turn.withLock { change() }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                notice(error.message ?: "The setting was not saved.")
            }
        }
    }

    fun setSelection(selected: Boolean) {
        if (state.value.hasSelection != selected) mutableState.value = state.value.copy(hasSelection = selected)
    }

    fun pasteLast() = send(DictationEvent.PasteLast)

    fun editSelection() {
        if (editor?.selectedText().isNullOrEmpty()) notice("Select text to edit by voice.") else toggle()
    }

    /** Cleans up the selected text and puts each part in its place as soon as it is finished. The microphone stays off. */
    fun cleanSelection() {
        if (!inputOpen || tidy.busy || state.value.phase in BusyPhases) return
        val text = editor?.selectedText().orEmpty()
        if (text.isBlank()) return notice("Select text to clean up.")
        if (text.length > LONGEST_SELECTION) return notice("Select less text. The limit is 20,000 characters.")
        notices.cancel()
        mutableState.value = state.value.copy(cleaning = true, part = 0, parts = 0, notice = "")
        cleaned = 0
        warmer.clear()
        tidy.start {
            val result = try {
                cleanParts(text)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                val changed = editor?.endParts() == true
                if (changed) cleanedNotice(state.value.parts - cleaned, state.value.parts) else error.message ?: "The cleanup failed, so the text was kept."
            }
            tidy.done()
            tidied(result)
        }
    }

    private val notices = NoticeTimer(viewModelScope, mutableState)

    /** Says how a cleanup ended, and makes the keyboard ready for the next dictation. */
    private fun tidied(result: String) {
        if (result.isEmpty()) notices.clear() else notices.post(result)
        if (wanted) warm()
    }

    /** How many parts of the running cleanup are through, without those that kept their words after a failure. */
    private var cleaned = 0

    /** Returns what the bar says at the end. */
    private suspend fun cleanParts(text: String): String {
        val target = editor ?: return SELECTION_CHANGED
        val start = target.selectionStart()
        target.beginParts(text)
        val whole = StringBuilder()
        var place = PartPlace.Done
        var problem: String? = null
        repository.cleanSelection(text).firstOrNull { step ->
            when (step) {
                is CleanStep.Parts -> mutableState.value = state.value.copy(part = 1, parts = step.count)
                is CleanStep.Part -> {
                    whole.append(step.text)
                    // A field that closed for a turn of the screen may be back in a moment.
                    closing?.join()
                    if (place == PartPlace.Done) place = target.placePart(step.original, step.text)
                    if (place == PartPlace.Changed) return@firstOrNull true
                    if (!step.kept) cleaned++
                    mutableState.value = state.value.run { copy(part = (part + 1).coerceAtMost(parts)) }
                }
                is CleanStep.End -> problem = step.problem
            }
            false
        }
        closing?.join()
        val parts = state.value.parts
        val changed = target.endParts()
        return when {
            changed -> cleanedNotice(parts - cleaned, parts)
            place == PartPlace.Changed -> SELECTION_CHANGED
            whole.toString() == text -> problem ?: "Nothing to clean up."
            // This field did not take the parts one by one.
            target.replaceSelection(text, start, whole.toString()) -> cleanedNotice(parts - cleaned, parts)
            else -> SELECTION_CHANGED
        }
    }

    /** The finished parts stay, and Undo still brings back the whole text. */
    fun cancelCleaning() {
        val showCancelled = {
            val changed = editor?.endParts() == true
            tidied(if (changed) cleanedNotice(state.value.parts - cleaned, state.value.parts) else "")
        }
        tidy.cancel(showCancelled) { if (wanted) warm() }
    }

    /** A field that closes ends its cleanup. Until the model has stopped, the next field waits too. */
    private fun stopCleaning() = tidy.cancel { if (wanted) warm() }

    fun readAloud() {
        if (state.value.speaking) {
            repository.stopSpeaking()
            speech?.cancel()
            return
        }
        val text = editor?.selectedText().orEmpty()
        if (text.isBlank()) return notice("Select text to read aloud.")
        speech = viewModelScope.launch {
            notices.cancel()
            mutableState.value = state.value.copy(speaking = true, notice = "")
            try {
                repository.speak(text)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                val message = error.message ?: "Read aloud failed."
                if (unavailable(message)) mutableState.value = state.value.copy(canSpeak = false)
                notice(message)
            } finally {
                mutableState.value = state.value.copy(speaking = false)
            }
        }
    }

    fun paste(clip: Clip) {
        viewModelScope.launch {
            val target = editor ?: return@launch
            if (clip.image) {
                val file = clipboard.file(clip)
                if (file == null || !target.pasteImage(file, clip.mime ?: "image/jpeg")) notice("The image could not be pasted here.")
            } else {
                val text = clipboard.text(clip)
                if (text == null || !target.paste(text)) notice("The text could not be pasted.")
            }
        }
    }

    override fun toggle() = dictate(DictationEvent.Toggle)
    override fun finish() = send(DictationEvent.HomeToggle)
    override fun holdDown() = dictate(DictationEvent.HoldDown)
    override fun holdUp() = send(DictationEvent.HoldUp)
    fun cancel() = send(DictationEvent.Cancel)
    fun recover() = send(DictationEvent.Recover)

    fun retry(session: ULong) {
        val current = state.value
        if (current.canDictate && current.retrySession == session && machine?.snapshot(now())?.recoverableSession == session) {
            send(DictationEvent.Recover)
        }
    }

    /** One tap shifts the next letter. A quick second tap locks capitals, as on iOS. */
    override fun shiftTap() {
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
        if (searching) {
            shiftAfterSearch = on
            return
        }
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

    /** The emoji search types small letters. The text field gets its own shift back afterwards. */
    fun searchKeys(on: Boolean) {
        if (on == searching) return
        if (on) shiftAfterSearch = autoShifted && state.value.shift
        searching = on
        mutableState.value = state.value.copy(shift = false, capsLock = false, symbols = false)
        if (!on) autoShift(shiftAfterSearch)
    }

    override fun symbols() {
        symbolTyped = false
        mutableState.value = mutableState.value.copy(symbols = !state.value.symbols)
    }

    override fun letters() {
        mutableState.value = mutableState.value.copy(symbols = false)
    }

    /** As on iOS, a space after a number or sign brings the letters back, and an apostrophe does so at once. */
    fun typed(text: String = "") {
        val current = state.value
        val letters = text == "'" || text == " " && symbolTyped
        autoShifted = false
        symbolTyped = current.symbols && text != " "
        mutableState.value = current.copy(shift = false, canUndo = false, symbols = current.symbols && !letters)
        lastShiftTap = 0L
    }

    fun setWords(words: List<String>) {
        mutableState.value = mutableState.value.copy(words = words)
    }

    fun setUndo(available: Boolean) {
        mutableState.value = mutableState.value.copy(canUndo = available)
    }

    fun changed(undone: Boolean = false) {
        mutableState.value = mutableState.value.copy(changed = true, undone = undone)
    }

    fun notice(text: String) {
        notices.post(text)
    }

    /** Listens at once, also while the model still loads. Only a model that cannot load stops it, with the reason. */
    private fun dictate(event: DictationEvent) {
        if (!inputOpen || tidy.busy) return
        refusal()?.let { return notice(it) }
        if (state.value.voice == Voice.Unavailable && state.value.phase !in BusyPhases) {
            notice(state.value.voiceNote)
            return warm()
        }
        send(event)
    }

    private fun send(event: DictationEvent) {
        if (!inputOpen) return
        val current = machine ?: Dictation(prefs.value.maxMinutes.toULong()).also { machine = it }
        events.trySend(current to event)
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
                check(context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) { NO_MICROPHONE }
                val selection = editor?.selectedText().orEmpty()
                takes[effect.session] = Take(selection.ifEmpty { null }, editor?.selectionStart() ?: -1)
                mutablePartial.value = ""
                notices.cancel()
                mutableState.value = mutableState.value.copy(notice = "", canUndo = false, editing = selection.isNotEmpty())
                folder.mkdirs()
                val file = File.createTempFile("session-", ".wav", folder)
                audio[effect.session] = file
                val test = File(context.filesDir, "ime-test.wav")
                if (BuildConfig.DEBUG && test.isFile) {
                    withContext(Dispatchers.IO) { test.copyTo(file, overwrite = true) }
                } else {
                    val settings = prefs.value
                    if (settings.muteOthers) requestFocus()
                    // The core ends a long dictation on time and keeps its words. Hitting this limit is a failure, so it lies later.
                    val limit = (settings.maxMinutes * 60 + 30L) * Microphone.SAMPLE_RATE * 2
                    microphone.start(file, limit, MicSettings.of(settings)) { error ->
                        viewModelScope.launch {
                            if (owner === machine) notice(error.message ?: "Microphone capture failed.")
                        }
                        events.trySend(owner to DictationEvent.CaptureFailed)
                    }
                    // The keyboard closed meanwhile. Its stop waited for this start and turns the microphone off.
                    if (owner !== machine) return
                    activeCapture = effect.session
                    if (settings.livePreview) lives[effect.session] = startLive(owner, effect.session, file)
                }
                since = SystemClock.elapsedRealtime()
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
                if (state.value.retrySession == effect.session) {
                    notices.cancel()
                    mutableState.value = state.value.copy(notice = "")
                }
                jobs[effect.session] = viewModelScope.launch {
                    try {
                        val live = lives.remove(effect.session)?.await()
                        val transcript = if (live == null) {
                            repository.transcript(file)
                        } else try {
                            repository.finishLive(live)
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (error: Exception) {
                            Log.w("Hushpen", "Live dictation failed. Retrying the recording.", error)
                            repository.transcript(file)
                        }
                        takes[effect.session]?.language = transcript.language
                        events.send(owner to DictationEvent.Transcribed(effect.session, transcript.text))
                    } catch (error: CancellationException) {
                        throw error
                    } catch (error: Exception) {
                        if (owner === machine) notice(error.message ?: "Speech recognition failed.")
                        events.send(owner to DictationEvent.TranscribeFailed(effect.session))
                    }
                }
            }
            is DictationEffect.CancelTranscribe -> {
                lives.remove(effect.session)?.let(::endLive)
                repository.cancelSpeech()
                jobs.remove(effect.session)?.cancel()
            }
            is DictationEffect.Clean -> {
                jobs[effect.session] = viewModelScope.launch {
                    try {
                        val take = takes[effect.session]
                        take?.raw = effect.raw
                        val edit = take?.edit
                        val text = if (edit != null) repository.rewrite(edit, effect.raw)
                            else repository.cleanup(effect.raw, take?.language.orEmpty())
                        events.send(owner to DictationEvent.Cleaned(effect.session, text))
                    } catch (error: CancellationException) {
                        throw error
                    } catch (error: Exception) {
                        val edit = takes[effect.session]?.edit
                        if (owner === machine) notice(error.message ?: if (edit != null) "The rewrite failed." else "Text cleanup failed.")
                        events.send(owner to DictationEvent.Cleaned(effect.session, edit ?: effect.raw))
                    }
                }
            }
            is DictationEffect.StopLlm -> jobs.remove(effect.session)?.cancel()
            is DictationEffect.Insert -> {
                // A field that closed for a turn of the screen may be back in a moment. Another one does not get the words.
                closing?.join()
                if (owner !== machine) return
                val take = takes[effect.session]
                val edit = take?.edit
                val inserted = !effect.copy && when {
                    edit == null -> insert?.invoke(effect.text) == true
                    edit == effect.text -> true
                    else -> editor?.replaceSelection(edit, take.start, effect.text) == true
                }
                if (!inserted && edit != null && owner === machine) notice(SELECTION_CHANGED)
                events.send(owner to if (inserted) DictationEvent.Inserted(effect.session) else DictationEvent.InsertFailed(effect.session))
            }
            is DictationEffect.SaveRow -> {
                jobs.remove(effect.session)
                dropAudio(effect.session)
                val take = takes.remove(effect.session)
                val text = effect.text
                // Words that the field refused are "failed" and still go into the history.
                if (take != null && take.edit == null && effect.status != "cancelled" && !text.isNullOrBlank()) {
                    val stopped = take.stopped.takeIf { it > 0 } ?: take.started
                    val spoken = stopped - take.started
                    val took = SystemClock.elapsedRealtime() - stopped
                    viewModelScope.launch {
                        runCatching { repository.saveHistory(take.raw.ifEmpty { text }, text, spoken, took) }
                            .onFailure { Log.w("Hushpen", "History save failed.", it) }
                    }
                }
                if (owner === machine) mutableState.value = state.value.copy(editing = false)
            }
            is DictationEffect.Notify -> if (saysMore(effect.code, state.value.notice)) notice(effect.code)
            is DictationEffect.MaxDurationWarning -> notice("${effect.secondsLeft} seconds left.")
            is DictationEffect.Cue -> if (prefs.value.cue) cues.play(effect.name, prefs.value.soundVolume)
            is DictationEffect.UpdatePasteLast -> last = effect.text
            DictationEffect.PasteLast -> {
                val text = last ?: runCatching { repository.lastText() }.getOrNull().also { last = it }
                when {
                    text.isNullOrBlank() -> notice("Nothing to paste yet.")
                    insert?.invoke(text) != true -> notice("The text could not be inserted.")
                }
            }
            is DictationEffect.Edit -> error("Keyboard editing is unavailable.")
        }
    }

    private fun startLive(owner: Dictation, session: ULong, file: File): Deferred<ULong?> = viewModelScope.async {
        try {
            // The bar shows one line, so the end of a long text is enough.
            repository.startLive(file) { text -> if (owner === machine && activeCapture == session) mutablePartial.value = text.takeLast(PREVIEW) }
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            Log.i("Hushpen", "Live preview skipped.", error)
            null
        }
    }

    private fun endLive(live: Deferred<ULong?>) {
        viewModelScope.launch {
            runCatching { live.await() }
            repository.cancelSpeech()
        }
    }

    private suspend fun stopCapture(session: ULong) {
        if (activeCapture == session) {
            activeCapture = null
            takes[session]?.stopped = SystemClock.elapsedRealtime()
            try {
                microphone.stop()
            } finally {
                releaseFocus()
            }
        }
    }

    private fun requestFocus() {
        val manager = audioManager ?: return
        val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANT).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
            .setOnAudioFocusChangeListener { }
            .build()
        if (manager.requestAudioFocus(request) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) focus = request
    }

    private fun releaseFocus() {
        focus?.let { audioManager?.abandonAudioFocusRequest(it) }
        focus = null
    }

    private suspend fun dropAudio(session: ULong) {
        stopCapture(session)
        lives.remove(session)?.let(::endLive)
        if (state.value.retrySession == session) mutableState.value = state.value.copy(retrySession = null)
        audio.remove(session)?.let { file -> withContext(Dispatchers.IO) { file.delete() } }
    }

    private fun now() = SystemClock.elapsedRealtime().toULong()

    override fun onCleared() {
        closeInput()
        microphone.close { }
        clipboard.stop()
        cues.release()
        repository.stopSpeaking()
        editor = null
        events.close()
        // The app can live on without the keyboard. The timer that frees the model ends with this one, so it goes now.
        CoroutineScope(Dispatchers.IO).launch {
            runCatching { repository.releaseSpeech() }
                .onFailure { Log.w("Hushpen", "Speech release failed.", it) }
        }
    }

    companion object {
        internal fun unavailable(message: String) = message.contains("not available", ignoreCase = true) ||
            message.contains("unavailable", ignoreCase = true)

        private const val SELECTION_CHANGED = "The selection changed, so nothing was replaced."

        /** The core only knows that a step failed. The reason this keyboard [shown] already must stay. */
        internal fun saysMore(code: String, shown: String) = barNotice(shown) == null || shown != SELECTION_CHANGED && code != "ENGINE_CRASHED" && code != "CAPTURE_FAILED"

        internal fun accepts(event: DictationEvent, phase: String): Boolean = when (event) {
            DictationEvent.HomeToggle -> phase == "listening"
            DictationEvent.Toggle, DictationEvent.HoldDown -> phase == "listening" || phase !in BusyPhases
            else -> true
        }

        /** As on the iPhone. A phone needs minutes for this much. */
        private const val LONGEST_SELECTION = 20_000
        private const val DOUBLE_TAP_MS = 350L
        private const val PREVIEW = 400
        private val BusyPhases = setOf("listening", "transcribing", "cleaning", "inserting")
    }
}
