package com.mandalsuraj.hushpen

import android.content.Context
import android.app.ActivityManager
import android.net.Uri
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.Immutable
import com.mandalsuraj.hushpen.core.CleanupOptions
import com.mandalsuraj.hushpen.core.CleanupPart
import com.mandalsuraj.hushpen.core.CleanupParts
import com.mandalsuraj.hushpen.core.ClonedVoice
import com.mandalsuraj.hushpen.core.Dictionary
import com.mandalsuraj.hushpen.core.DictionaryEntry
import com.mandalsuraj.hushpen.core.DownloadProgress
import com.mandalsuraj.hushpen.core.Engine
import com.mandalsuraj.hushpen.core.Transcript
import com.mandalsuraj.hushpen.core.History
import com.mandalsuraj.hushpen.core.HistoryEntry
import com.mandalsuraj.hushpen.core.LargeModel
import com.mandalsuraj.hushpen.core.ModelDetails
import com.mandalsuraj.hushpen.core.NewHistoryEntry
import com.mandalsuraj.hushpen.core.LivePartial
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.core.ModelRepository
import com.mandalsuraj.hushpen.core.LocalCleanup
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.core.SystemCleanup
import com.mandalsuraj.hushpen.core.CleanupResult
import com.mandalsuraj.hushpen.core.RemoteClient
import com.mandalsuraj.hushpen.core.RemoteDesktop
import com.mandalsuraj.hushpen.core.Speaker
import com.mandalsuraj.hushpen.core.SpeechSink
import com.mandalsuraj.hushpen.speak.SystemVoice
import com.mandalsuraj.hushpen.speak.SystemVoices
import com.mandalsuraj.hushpen.core.SpeakerLabels
import com.mandalsuraj.hushpen.core.StepProgress
import com.mandalsuraj.hushpen.core.SyncNote
import com.mandalsuraj.hushpen.core.SyncPhase
import com.mandalsuraj.hushpen.core.SyncStatus
import com.mandalsuraj.hushpen.core.VoiceChoice
import com.mandalsuraj.hushpen.core.VoiceModel
import com.mandalsuraj.hushpen.core.cleanTextPrompted
import com.mandalsuraj.hushpen.core.cleanupProfiles
import com.mandalsuraj.hushpen.core.cancelOnlineCleanup
import com.mandalsuraj.hushpen.core.onlineCleanup
import com.mandalsuraj.hushpen.core.onlineCleanupParts
import com.mandalsuraj.hushpen.core.onlineModels
import com.mandalsuraj.hushpen.core.onlineRewrite
import com.mandalsuraj.hushpen.core.onlineTranscribe
import com.mandalsuraj.hushpen.core.validCleanupPrompt
import com.mandalsuraj.hushpen.data.AudioDecoder
import com.mandalsuraj.hushpen.data.OnlineStore
import com.mandalsuraj.hushpen.data.PcmPlayer
import com.mandalsuraj.hushpen.data.PlaybackSession
import com.mandalsuraj.hushpen.data.PresetStore
import com.mandalsuraj.hushpen.data.ReadAloudPrefs
import com.mandalsuraj.hushpen.data.RemotePrefs
import com.mandalsuraj.hushpen.data.StorageScanner
import com.mandalsuraj.hushpen.data.cleanupEndpoint
import com.mandalsuraj.hushpen.data.cleanupMissing
import com.mandalsuraj.hushpen.data.endpoint
import com.mandalsuraj.hushpen.data.missingModels
import com.mandalsuraj.hushpen.data.speechEndpoint
import com.mandalsuraj.hushpen.data.trimmed
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardStore
import com.mandalsuraj.hushpen.data.CleanupPreset
import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.data.HistoryPrefs
import com.mandalsuraj.hushpen.data.OnlinePrefs
import com.mandalsuraj.hushpen.data.StorageItem
import com.mandalsuraj.hushpen.data.StorageUsage
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.MicSettings
import com.mandalsuraj.hushpen.ime.MicTuner
import com.mandalsuraj.hushpen.ime.RecentEmoji
import com.mandalsuraj.hushpen.ime.SpeechRoute
import com.mandalsuraj.hushpen.ime.SpeechSource
import com.mandalsuraj.hushpen.notes.Note
import com.mandalsuraj.hushpen.notes.NoteState
import com.mandalsuraj.hushpen.notes.NoteSync
import com.mandalsuraj.hushpen.notes.NotesHost
import com.mandalsuraj.hushpen.notes.Stretch
import com.mandalsuraj.hushpen.screens.DictionaryData
import com.mandalsuraj.hushpen.screens.ModelsData
import com.mandalsuraj.hushpen.screens.SettingsData
import java.io.File
import java.util.UUID
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

/** [bytes] is what the download takes. It is 0 until the app has looked. */
data class SpeakerModel(val ready: Boolean = false, val bytes: Long = 0) {
    /** The app has looked, and it is not here. */
    val missing get() = !ready && bytes > 0
}

/** What NeuTTS has besides its own voices: the [extras] to download, and the voices the person made with an earlier version. */
@Immutable
data class NeuttsParts(val extras: List<VoiceModel>, val ownVoices: List<ClonedVoice>)

class PhoneRepository(private val context: Context) : ModelsData, SettingsData, DictionaryData, NoteSync {
    private val preferences = context.getSharedPreferences("phone", Context.MODE_PRIVATE)
    /** The first steps were gone through, or were never needed. */
    var welcomed: Boolean
        get() = preferences.getBoolean(WELCOMED, false)
        set(value) = preferences.edit().putBoolean(WELCOMED, value).apply()
    private val initialization = Mutex()
    private val turns = SpeechTurns {
        if (engineHolder.isInitialized()) engine.cancel()
        if (remoteHolder.isInitialized()) remoteClient.cancel()
    }
    /** One user of the speech engine at a time. A device test holds it to keep the model from loading. */
    internal val speech get() = turns.engine
    private val cleanupSelection = Mutex()
    private val selection = Mutex()
    // All three paths share native cancellation counters, including the last stop retry.
    private val cleanups = Mutex()
    private val settings = Mutex()
    @Volatile private var ready = false
    @Volatile private var activityVisible = false
    private lateinit var catalog: ModelRepository
    private lateinit var nativeSystem: NativeSystemLlm
    private lateinit var system: SystemCleanup
    private lateinit var editNative: NativeSystemLlm
    private lateinit var editSystem: SystemCleanup
    private lateinit var dictionary: Dictionary
    private lateinit var presetStore: PresetStore
    private val dataDir get() = File(context.filesDir, "hushpen")
    private val engineHolder = lazy { Engine(dataDir.absolutePath).also { it.setThreads(mutableDictation.value.threads.toUInt()) } }
    val engine: Engine by engineHolder
    private val localHolder = lazy {
        LocalCleanup(dataDir.absolutePath, totalMemory).also { local ->
            local.setMemoryBudget(totalMemory)
            mutableSelectedCleanup.value.takeIf { it.isNotEmpty() }?.let(local::setModel)
        }
    }
    private val local: LocalCleanup by localHolder
    private val remoteHolder = lazy { RemoteClient(dataDir.absolutePath) }
    private val remoteClient: RemoteClient by remoteHolder
    private val speakerHolder = lazy { Speaker.withMemory(dataDir.absolutePath, totalMemory) }
    private val speaker: Speaker by speakerHolder
    private val labelHolder = lazy { SpeakerLabels(dataDir.absolutePath) }
    private val labeler: SpeakerLabels by labelHolder
    private val mutableLabels = MutableStateFlow(SpeakerModel())
    /** The models that label the speakers of a meeting. */
    val speakerLabels: StateFlow<SpeakerModel> = mutableLabels
    private val playback = PlaybackSession()
    private val onlineStore = OnlineStore(context.getSharedPreferences("online", Context.MODE_PRIVATE))
    private val scanner by lazy { StorageScanner(context.filesDir, context.cacheDir, dataDir) }
    private val cleaning = AtomicInteger()
    private val mutableModels = MutableStateFlow<List<Model>>(emptyList())
    override val models: StateFlow<List<Model>> = mutableModels
    private val mutableTooLarge = MutableStateFlow<List<LargeModel>>(emptyList())
    override val tooLarge: StateFlow<List<LargeModel>> = mutableTooLarge
    private val mutableSelected = MutableStateFlow(preferences.getString("speechModel", "").orEmpty())
    override val selectedModel: StateFlow<String> = mutableSelected
    private val mutableMoved = MutableStateFlow<String?>(null)
    override val modelNotice: StateFlow<String?> = mutableMoved
    private val mutableSelectedCleanup = MutableStateFlow(preferences.getString("cleanupModel", "").orEmpty())
    override val selectedCleanupModel: StateFlow<String> = mutableSelectedCleanup
    private val mutableCleanup = MutableStateFlow(preferences.getBoolean("cleanup", false))
    override val cleanupEnabled: StateFlow<Boolean> = mutableCleanup
    private val mutableKeyboard = MutableStateFlow(readKeyboardPrefs())
    override val keyboardPrefs: StateFlow<KeyboardPrefs> = mutableKeyboard
    private val emojiChanges = Mutex()
    private val mutableEmoji = MutableStateFlow(RecentEmoji.decode(preferences.getString("kb.recentEmoji", null)))
    override val recentEmoji: StateFlow<List<String>> = mutableEmoji
    private val mutableTones = MutableStateFlow(RecentEmoji.decodeTones(preferences.getString("kb.emojiTones", null)))
    val emojiTones: StateFlow<Map<String, String>> = mutableTones
    private val mutableLoaded = MutableStateFlow<String?>(null)
    val loadedSpeech: StateFlow<String?> = mutableLoaded
    private val mutableDictation = MutableStateFlow(DictationPrefs.read(preferences))
    override val dictationPrefs: StateFlow<DictationPrefs> = mutableDictation
    private val mutableLanguages = MutableStateFlow<List<SpeechLanguage>>(emptyList())
    override val speechLanguages: StateFlow<List<SpeechLanguage>> = mutableLanguages
    private val mutableWords = MutableStateFlow<List<DictionaryEntry>>(emptyList())
    override val words: StateFlow<List<DictionaryEntry>> = mutableWords
    @Volatile var totalMemory: ULong = 0u
        private set
    private val downloadFiles = DownloadFiles()
    private val mutableDownload = downloadFiles.progress
    override val download: StateFlow<Map<String, DownloadState>> = mutableDownload
    private val mutableSystemAvailable = MutableStateFlow(false)
    override val systemAvailable: StateFlow<Boolean> = mutableSystemAvailable

    override suspend fun initialize() = withContext(Dispatchers.IO) {
        initialization.withLock {
            if (ready) return@withLock
            val data = dataDir.absolutePath
            val memory = ActivityManager.MemoryInfo().also {
                context.getSystemService(ActivityManager::class.java).getMemoryInfo(it)
            }.totalMem.toULong()
            totalMemory = memory
            catalog = ModelRepository.withMemory(data, memory)
            catalog.setLanguages(spokenLanguages(mutableDictation.value.language))
            dictionary = Dictionary(data)
            mutableWords.value = dictionary.list()
            mutableSelectedCleanup.value = startCleanup(catalog.models(), mutableSelectedCleanup.value)?.id.orEmpty()
            nativeSystem = NativeSystemLlm().also {
                it.enabled = mutableCleanup.value
                it.foreground = activityVisible
            }
            system = SystemCleanup(nativeSystem)
            editNative = NativeSystemLlm().also { it.foreground = activityVisible }
            editSystem = SystemCleanup(editNative)
            presetStore = PresetStore(preferences, cleanupProfiles().map { CleanupPreset(it.key, it.label, it.prompt, true) }, ::validCleanupPrompt)
            mutablePresets.value = presetStore.list()
            if (mutableRemote.value.enabled) mutableDesktops.value = remoteClient.desktops()
            mutableModels.value = catalog.models()
            mutableTooLarge.value = catalog.tooLarge()
            leaveRetiredModel()
            if (mutableSelected.value.isEmpty()) {
                val first = unsavedSpeech(mutableModels.value)
                mutableSelected.value = first?.id.orEmpty()
                // An earlier version did not save the model it recommended. A downloaded one stays, whatever is recommended now.
                if (first?.status == ModelStatus.READY) preferences.edit().putString("speechModel", first.id).apply()
            }
            mutableLanguages.value = languagesOf(mutableSelected.value)
            mutableSystemAvailable.value = system.available()
            readSpeakerModel()
            ready = true
            nativeSystem.foreground = activityVisible
            editNative.foreground = activityVisible
        }
    }

    /** An update can stop offering the chosen speech model. Another downloaded one takes its place, and the pages say so until the person has seen it. */
    private fun leaveRetiredModel() {
        val before = mutableSelected.value
        val usable = catalog.usableSpeech(before)
        if (usable != before) {
            mutableSelected.value = usable
            preferences.edit().putString("speechModel", usable).putBoolean(SPEECH_MOVED, true).commit()
        }
        if (!preferences.getBoolean(SPEECH_MOVED, false)) return
        // The selection can also be the recommended model, which is not there before its download.
        val name = mutableModels.value.firstOrNull { it.id == usable && it.status == ModelStatus.READY }?.name
        mutableMoved.value = movedNotice(name, catalog.stored().any { it.retired })
    }

    override fun seenModelNotice() {
        if (mutableMoved.value == null) return
        mutableMoved.value = null
        preferences.edit().remove(SPEECH_MOVED).apply()
    }

    override suspend fun refresh() = withContext(Dispatchers.IO) {
        initialize()
        mutableModels.value = catalog.models()
        if (mutableMoved.value != null) leaveRetiredModel()
        mutableLanguages.value = languagesOf(mutableSelected.value)
        mutableSystemAvailable.value = system.available()
    }

    override suspend fun download(id: String) = withContext(Dispatchers.IO) {
        initialize()
        downloadFiles.begin(id)
        if (id == SPEAKER_LABELS) return@withContext try {
            labeler.download(reporting(id))
            readSpeakerModel()
        } finally {
            downloadFiles.finish(id)
        }
        if (isVoice(id)) return@withContext try {
            val before = mutableReadAloud.value
            if (speaker.download(id, onlineStore.modelToken().ifEmpty { null }, reporting(id))) {
                // Persist the first usable voice for the keyboard, even after leaving Read Aloud.
                val next = before.among(speaker.models().filter { it.ready }.map { it.id })
                if (next != before) setReadAloud(next, expected = before)
            }
            Unit
        } finally {
            downloadFiles.finish(id)
            readVoices()
        }
        try {
            val speechBefore = mutableSelected.value
            val cleanupBefore = mutableSelectedCleanup.value
            val downloaded = catalog.download(id, reporting(id))
            if (downloaded) selection.withLock<Unit> {
                mutableModels.value = catalog.models()
                if (catalog.models().any { it.id == id && it.kind == ModelKind.CLEANUP }) {
                    if (cleanupBefore == mutableSelectedCleanup.value && catalog.models().none { it.id == cleanupBefore && it.status == ModelStatus.READY }) selectLocked(id)
                } else if (speechBefore == mutableSelected.value) {
                    val selected = catalog.selectionAfterDownload(mutableSelected.value, id)
                    // The recommended model is in use before its download, but not saved yet.
                    if (selected != mutableSelected.value || preferences.getString("speechModel", "").isNullOrEmpty()) selectLocked(selected)
                }
            }
            refresh()
        } finally {
            downloadFiles.finish(id)
        }
    }

    private suspend fun reporting(id: String): DownloadProgress {
        val work = currentCoroutineContext()
        return object : DownloadProgress {
            override fun cancelled() = !work.isActive
            override fun queued() = downloadFiles.report(id, DownloadState(id, queued = true))
            override fun bytes(done: ULong, total: ULong) {
                downloadFiles.report(id, DownloadState(id, done, total))
            }
            override fun verifying() {
                downloadFiles.report(id, mutableDownload.value.getValue(id).copy(verifying = true))
            }
        }
    }

    private fun readSpeakerModel() {
        mutableLabels.value = SpeakerModel(labeler.ready(), labeler.bytes().toLong())
    }

    suspend fun deleteSpeakerModel() = withContext(Dispatchers.IO) {
        labeler.delete()
        readSpeakerModel()
    }

    fun cancelDownload(id: String) {
        if (id == SPEAKER_LABELS && labelHolder.isInitialized()) labeler.cancelDownload()
        if (speakerHolder.isInitialized()) speaker.stopDownload(id)
        if (ready) catalog.stopDownload(id)
    }

    /** Ends the dictation in work, and never a recording that the app reads. */
    fun cancelSpeech() = turns.cancel()

    internal fun shutdown() {
        if (localHolder.isInitialized()) local.shutdown()
        if (engineHolder.isInitialized()) {
            mutableLoaded.value = null
            engine.shutdown()
        }
        if (speakerHolder.isInitialized()) speaker.shutdown()
    }

    suspend fun releaseSpeech() = withContext(Dispatchers.IO) {
        if (engineHolder.isInitialized()) speech.withLock { unloadSpeech() }
    }

    private fun loadSpeech(model: String) {
        mutableLoaded.value = null
        try {
            engine.load(model)
        } catch (problem: Exception) {
            mutableLoaded.value = null
            // The keyboard and a note answer this code with a button that opens the Models page.
            if (catalog.models().none { it.id == model && it.status == ModelStatus.READY }) throw IllegalStateException(NO_SPEECH_MODEL, problem)
            throw problem
        }
        mutableLoaded.value = model
    }

    private fun unloadSpeech() {
        mutableLoaded.value = null
        engine.unload()
    }

    fun setActivityVisible(visible: Boolean) {
        activityVisible = visible
        if (ready) {
            nativeSystem.foreground = activityVisible
            editNative.foreground = activityVisible
        }
    }

    override suspend fun verify(id: String): Boolean = withContext(Dispatchers.IO) {
        initialize()
        catalog.verify(id).also { refresh() }
    }

    override suspend fun selectModel(id: String) = withContext(Dispatchers.IO) {
        initialize()
        selection.withLock { selectLocked(id) }
    }

    private suspend fun selectLocked(id: String) {
        catalog.modelPath(id)
        if (catalog.models().any { it.id == id && it.kind == ModelKind.CLEANUP }) {
            cleanupSelection.withLock {
                val previous = mutableSelectedCleanup.value
                if (!preferences.edit().putString("cleanupModel", id).commit()) {
                    preferences.edit().putString("cleanupModel", previous).commit()
                    error("Could not save the cleanup model.")
                }
                try {
                    if (localHolder.isInitialized()) local.setModel(id)
                } catch (problem: Exception) {
                    preferences.edit().putString("cleanupModel", previous).commit()
                    throw problem
                }
                mutableSelectedCleanup.value = id
            }
            return
        }
        turns.use {
            if (engineHolder.isInitialized()) unloadSpeech()
            if (!preferences.edit().putString("speechModel", id).commit()) {
                preferences.edit().putString("speechModel", mutableSelected.value).commit()
                error("Could not save the speech model.")
            }
            mutableSelected.value = id
            // The language list has those of every TinyASR pack, so a language of another pack must not stay chosen.
            val chosen = mutableDictation.value
            if (id.startsWith(TINY_ASR) && chosen.language != DictationPrefs.AUTO && chosen.language !in codesOf(id)) {
                val prefs = chosen.withLanguage(DictationPrefs.AUTO)
                check(prefs.write(preferences.edit()).commit()) { "Could not save the dictation settings." }
                mutableDictation.value = prefs
            }
            mutableLanguages.value = languagesOf(id)
        }
    }

    override fun details(id: String): ModelDetails? = if (ready) catalog.details(id) else null

    override fun languages(id: String): List<String> = if (ready) catalog.facts(id)?.languages.orEmpty().map { it.name } else emptyList()

    /** With TinyASR also the languages of its other downloaded packs. Choosing one of them changes the pack. */
    private fun languagesOf(id: String): List<SpeechLanguage> {
        val own = catalog.facts(id)?.languages.orEmpty()
        if (!id.startsWith(TINY_ASR)) return own
        return (own + tinyPacks().flatMap { catalog.facts(it)?.languages.orEmpty() }).distinctBy { it.code }
            .sortedWith(compareByDescending<SpeechLanguage> { it.code == "en" }.thenBy { it.name })
    }

    private fun codesOf(id: String) = catalog.facts(id)?.languages.orEmpty().map { it.code }

    private fun tinyPacks() = catalog.models().filter { it.id.startsWith(TINY_ASR) && it.status == ModelStatus.READY }.map { it.id }

    /** What the person speaks, for the recommended model: the language chosen for dictation, then those of the phone. */
    private fun spokenLanguages(chosen: String): List<String> {
        val phone = context.resources.configuration.locales
        return listOf(chosen).filter { it != DictationPrefs.AUTO } + (0 until phone.size()).map { phone[it].toLanguageTag() }
    }

    /** Uses the pack for a newly chosen language, and recommends by it. Another kind of model stays in use. */
    private suspend fun followLanguage(language: String) {
        catalog.setLanguages(spokenLanguages(language))
        packFor(language, mutableSelected.value, tinyPacks().associateWith(::codesOf))?.let { selectModel(it) }
        mutableModels.value = catalog.models()
    }

    private fun language() = mutableDictation.value.language.takeIf { it != DictationPrefs.AUTO }

    private fun speechDesktop() = mutableRemote.value.speechDesktop()

    private fun localSpeech() = speechDesktop() == null && mutableOnline.value.speechEndpoint() == null

    fun speechSource() = SpeechSource(
        model = mutableSelected.value,
        threads = mutableDictation.value.threads,
        desktop = speechDesktop(),
        online = mutableOnline.value.speechEndpoint()?.let { "${it.baseUrl} ${it.model}" },
        downloading = mutableSelected.value in mutableDownload.value,
        installed = mutableModels.value.any { it.id == mutableSelected.value && it.status == ModelStatus.READY },
    )

    suspend fun loadSelectedModel(): SpeechRoute = withContext(Dispatchers.IO) {
        initialize()
        if (!localSpeech()) return@withContext SpeechRoute.Remote
        turns.use {
            currentCoroutineContext().ensureActive()
            if (!localSpeech()) return@use SpeechRoute.Remote
            val model = mutableSelected.value
            loadSpeech(model)
            SpeechRoute.Local(model)
        }
    }

    suspend fun transcribe(wav: File): String = transcript(wav).text

    suspend fun transcript(wav: File): Transcript = withContext(Dispatchers.IO) {
        initialize()
        val model = mutableSelected.value
        val prompt = dictionary.prompt(model)
        val desktop = speechDesktop()
        val endpoint = mutableOnline.value.speechEndpoint()
        if (desktop != null) {
            lastModel = model
            return@withContext turns.first { remoteClient.transcribe(desktop, wav.absolutePath, model, language(), prompt) }
        }
        if (endpoint != null) {
            lastModel = endpoint.model
            return@withContext onlineTranscribe(endpoint, wav.absolutePath, language(), prompt)
        }
        turns.use {
            currentCoroutineContext().ensureActive()
            loadSpeech(model)
            lastModel = model
            currentCoroutineContext().ensureActive()
            engine.transcribeWith(wav.absolutePath, language(), prompt)
        }
    }

    /** Notes stay on this device even when the keyboard sends dictations elsewhere. Dictation still goes first. */
    suspend fun transcribeRecording(wav: File): String = withContext(Dispatchers.IO) {
        initialize()
        turns.read(again = true, prepare = {
            val model = mutableSelected.value
            check(catalog.models().any { it.id == model && it.status == ModelStatus.READY }) { NO_SPEECH_MODEL }
            loadSpeech(model)
        }) {
            currentCoroutineContext().ensureActive()
            engine.importFile(wav.absolutePath, language(), dictionary.prompt(mutableSelected.value)).text
        }
    }

    /** Cleans a note with the rules alone. A cleanup model may shorten a long text, and nobody watches it here. */
    suspend fun tidy(text: String): String = withContext(Dispatchers.IO) {
        initialize()
        val prefs = mutableDictation.value
        val options = CleanupOptions(prefs.rules, prefs.spokenPunctuation, presetStore.plan(prefs.profile).profile)
        dictionary.apply(cleanTextPrompted(text, null, options, "").text)
    }

    /** Who speaks when in [wav], or null once [onStep] returned false. The speech model leaves the memory first: both together are too much for a small phone. */
    suspend fun speakerTurns(wav: File, onStep: (Float) -> Boolean): List<Stretch>? = withContext(Dispatchers.IO) {
        releaseSpeech()
        val work = currentCoroutineContext()
        labeler.turns(wav.absolutePath, object : StepProgress {
            override fun step(part: Float) = work.isActive && onStep(part)
        })?.map { Stretch(it.speaker.toInt(), it.startMs.toLong(), it.endMs.toLong()) }
    }

    suspend fun startLive(wav: File, onPartial: (String) -> Unit): ULong = withContext(Dispatchers.IO) {
        initialize()
        check(localSpeech()) { "Live preview needs a speech model on this device." }
        turns.use {
            val model = mutableSelected.value
            loadSpeech(model)
            lastModel = model
            var waited = 0
            while (wav.length() < 44 && waited < 1_000) {
                delay(10)
                waited += 10
            }
            currentCoroutineContext().ensureActive()
            engine.startLive(wav.absolutePath, language(), dictionary.prompt(model), object : LivePartial {
                override fun text(text: String) = onPartial(text)
            }).also { turns.live(true) }
        }
    }

    suspend fun finishLive(job: ULong): Transcript = withContext(Dispatchers.IO) {
        try {
            engine.finishLive(job)
        } finally {
            turns.live(false)
        }
    }

    suspend fun cleanup(raw: String, heard: String = ""): String = withContext(Dispatchers.IO) {
        initialize()
        dictionary.snippet(raw)?.let {
            lastOutcome = "off"
            return@withContext it
        }
        val prefs = mutableDictation.value
        val plan = presetStore.plan(prefs.profile)
        val code = heard.takeUnless { it.isBlank() || it == "und" || it == DictationPrefs.AUTO }
            ?: prefs.language
        val options = CleanupOptions(prefs.rules, prefs.spokenPunctuation, plan.profile, language = code)
        val rules = { cleanTextPrompted(raw, null, options, "") }
        val desktop = mutableRemote.value.cleanupDesktop()
        val endpoint = mutableOnline.value.cleanupEndpoint()
        val cleaned = cleanups.runCleanup({ endCleanup(system) }) {
            when {
                !mutableCleanup.value -> rules()
                desktop != null -> orRules(rules) { remoteClient.cleanup(desktop, raw, options, plan.prompt) }
                endpoint != null -> orRules(rules) { onlineCleanup(endpoint, raw, options, plan.prompt, dictionary.cleanupWords()) }
                else -> onDevice(options, plan.prompt) { cleanTextPrompted(raw, system, options, plan.prompt) }
            }
        }
        lastOutcome = cleaned.outcome
        dictionary.apply(cleaned.text)
    }

    private inline fun orRules(rules: () -> CleanupResult, work: () -> CleanupResult): CleanupResult = try {
        work()
    } catch (problem: Exception) {
        rules().copy(outcome = "error")
    }

    private fun logTimings() {
        if (localHolder.isInitialized()) local.timings().forEach { Log.i("Hushpen", timingLine(it)) }
    }

    /** No recording brings the speech model back into the memory while the cleanup model is there. */
    private suspend fun <T> beside(needed: Boolean, work: () -> T): T = turns.first {
        if (needed) speech.withLock {
            if (engineHolder.isInitialized()) unloadSpeech()
            runModel(work)
        } else runModel(work)
    }

    private suspend fun <T> runModel(work: () -> T): T {
        currentCoroutineContext().ensureActive()
        cleaning.incrementAndGet()
        return try {
            work()
        } finally {
            cleaning.decrementAndGet()
            logTimings()
        }
    }

    /** Whether the chosen language and speech model give English text. */
    private fun dictatesEnglish(): Boolean {
        val speech = mutableSelected.value
        return mutableDictation.value.language in setOf(DictationPrefs.AUTO, "en") &&
            (!speech.startsWith(TINY_ASR) || speech == "${TINY_ASR}en")
    }

    private suspend fun onDevice(options: CleanupOptions, prompt: String, work: () -> CleanupResult): CleanupResult {
        local.setEnglish(dictatesEnglish())
        system.setLocal(local)
        return beside(local.ready() && (local.goesFirst(options, prompt) || !nativeSystem.available()), work)
    }

    /**
     * Cleans written text that the person selected, also while cleanup after dictation is off.
     * It takes the same way as a dictation, part by part. A part that fails keeps its words.
     */
    fun cleanSelection(text: String): Flow<CleanStep> = channelFlow {
        initialize()
        val follow = object : CleanupParts {
            private var count = 0
            private var number = 0
            private var since = SystemClock.elapsedRealtime()

            override fun begin(count: UInt) {
                this.count = count.toInt()
                trySend(CleanStep.Parts(this.count))
            }

            override fun done(part: CleanupPart) {
                val now = SystemClock.elapsedRealtime()
                number++
                logTimings()
                Log.i("Hushpen", "Cleanup part $number of $count: ${now - since} ms, ${part.original.length} characters, ${part.outcome}")
                since = now
                val kept = part.outcome != Used && part.outcome != "off"
                trySend(CleanStep.Part(part.original, if (kept) part.original else dictionary.apply(part.text), kept))
            }
        }
        // A cancelled cleanup still has the model until its work ends.
        cleanups.runCleanup({ endCleanup(editSystem) }) {
            val plan = presetStore.plan(mutableDictation.value.profile)
            val options = CleanupOptions(rules = true, spokenPunctuation = false, profile = plan.profile, selectedText = true)
            val desktop = mutableRemote.value.cleanupDesktop()
            val endpoint = mutableOnline.value.cleanupEndpoint()
            val done = when {
                desktop != null -> remoteClient.cleanupParts(desktop, text, options, plan.prompt, follow)
                endpoint != null -> onlineCleanupParts(endpoint, text, options, plan.prompt, dictionary.cleanupWords(), follow)
                else -> {
                    local.setEnglish(dictatesEnglish())
                    val here = local.ready()
                    editSystem.setLocal(if (here) local else null)
                    beside(here && (local.goesFirst(options, plan.prompt) || !editNative.available())) { editSystem.cleanParts(text, options, plan.prompt, follow) }
                }
            }
            val here = desktop == null && endpoint == null
            val otherLanguage = here && !editNative.available() && local.otherLanguage(text)
            send(CleanStep.End(selectionProblem(done.outcome, here, installed = !here || local.ready() || editNative.available(), otherLanguage = otherLanguage)))
        }
    }.buffer(Channel.UNLIMITED).flowOn(Dispatchers.IO)

    private fun endCleanup(here: SystemCleanup) {
        here.cancel()
        if (here === editSystem) editNative.cancel() else nativeSystem.cancel()
        if (localHolder.isInitialized()) local.cancel()
        if (remoteHolder.isInitialized()) remoteClient.cancelCleanup()
        cancelOnlineCleanup()
    }

    suspend fun rewrite(text: String, instruction: String): String = withContext(Dispatchers.IO) {
        initialize()
        val done = cleanups.runCleanup({ endCleanup(editSystem) }) {
            val edits = mutableSelectedCleanup.value !in CLEANUP_ONLY && local.ready()
            editSystem.setLocal(if (edits) local else null)
            val result = beside(edits && !editNative.available()) { editSystem.rewrite(text, instruction) }
            val desktop = mutableRemote.value.cleanupDesktop()
            val online = mutableOnline.value
            val enabled = online.enabled && online.baseUrl.isNotBlank() && online.cleanupModel.isNotBlank()
            finishRewrite(
                result,
                desktop = desktop?.let { id -> { remoteClient.rewrite(id, text, instruction) } },
                online = if (enabled) ({ onlineRewrite(online.endpoint(online.cleanupModel), text, instruction) }) else null,
            )
        }
        when (done.outcome) {
            Used -> dictionary.apply(done.text)
            "guard_rejected" -> error("The edit changed too much, so the text was kept.")
            "timeout" -> error("The edit took too long.")
            "error" -> error("The edit failed.")
            else -> error(NO_EDIT_MODEL)
        }
    }

    override suspend fun updateDictation(change: (DictationPrefs) -> DictationPrefs) = settings.withLock {
        withContext(Dispatchers.IO) {
            initialize()
            val previous = mutableDictation.value
            val prefs = change(previous)
            if (prefs.threads != previous.threads && engineHolder.isInitialized()) turns.use {
                engine.setThreads(prefs.threads.toUInt())
                mutableLoaded.value = null
            }
            if (prefs.language != previous.language) followLanguage(prefs.language)
            check(prefs.write(preferences.edit()).commit()) { "Could not save the dictation settings." }
            mutableDictation.value = prefs
        }
    }

    override suspend fun addWord(phrase: String, heardAs: String?) = changeWords { dictionary.add(phrase, heardAs) }
    override suspend fun updateWord(id: Long, phrase: String, heardAs: String?) = changeWords { dictionary.update(id, phrase, heardAs) }
    override suspend fun deleteWord(id: Long) = changeWords { dictionary.delete(id) }

    private suspend fun changeWords(change: () -> Unit) = withContext(Dispatchers.IO) {
        initialize()
        try {
            change()
        } finally {
            mutableWords.value = dictionary.list()
        }
    }

    override suspend fun setCleanup(enabled: Boolean) = withContext(Dispatchers.IO) {
        initialize()
        cleanupSelection.withLock {
            if (!preferences.edit().putBoolean("cleanup", enabled).commit()) {
                preferences.edit().putBoolean("cleanup", mutableCleanup.value).commit()
                error("Could not save cleanup.")
            }
            nativeSystem.enabled = enabled
            if (!enabled) system.setLocal(null)
            mutableCleanup.value = enabled
            mutableSystemAvailable.value = system.available()
        }
    }

    /**
     * The app and the keyboard both change these, so every change starts from the newest value and keeps its turn.
     * A change shows at once. When it cannot be saved, the old value comes back.
     */
    override suspend fun updateKeyboard(change: (KeyboardPrefs) -> KeyboardPrefs) = settings.withLock {
        val before = mutableKeyboard.value
        val after = change(before)
        if (after == before) return@withLock
        mutableKeyboard.value = after
        withContext(NonCancellable + Dispatchers.IO) {
            if (after.write(preferences.edit()).commit()) return@withContext
            before.write(preferences.edit()).apply()
            mutableKeyboard.value = before
            error("Could not save the keyboard settings.")
        }
    }

    /** Tries each microphone setting while the person talks. Returns the best one, or nothing when no speech was heard. */
    override suspend fun tuneMicrophone(onStep: (Int, Int) -> Unit): MicSettings? {
        val trials = MicTuner.run(context, onStep)
        return if (MicTuner.heard(trials)) MicTuner.best(trials) else null
    }

    override suspend fun clearClipboard() = withContext(Dispatchers.IO) { ClipboardStore(context).use { it.clear(keepPinned = false) } }

    suspend fun useEmoji(emoji: String) = changeEmoji { RecentEmoji.add(it, emoji) }

    override suspend fun clearRecentEmoji() = changeEmoji { emptyList() }

    private suspend fun changeEmoji(change: (List<String>) -> List<String>) = withContext(Dispatchers.IO) {
        emojiChanges.withLock {
            val next = change(mutableEmoji.value)
            check(preferences.edit().putString("kb.recentEmoji", RecentEmoji.encode(next)).commit()) { "Could not save recent emoji." }
            mutableEmoji.value = next
        }
    }

    /** Remembers the skin tone picked for [emoji], so the panel shows that one from now on. */
    suspend fun setEmojiTone(emoji: String, toned: String) = withContext(Dispatchers.IO) {
        emojiChanges.withLock {
            val next = mutableTones.value + (emoji to toned)
            check(preferences.edit().putString("kb.emojiTones", JSONObject(next).toString()).commit()) { "Could not save the skin tone." }
            mutableTones.value = next
        }
    }

    private fun readKeyboardPrefs(): KeyboardPrefs = KeyboardPrefs.read(preferences)

    private val historyStore by lazy { History(dataDir.apply { mkdirs() }.absolutePath) }
    @Volatile private var lastModel = ""
    @Volatile private var lastOutcome = "off"
    private val mutableHistory = MutableStateFlow(HistoryPrefs.read(preferences))
    override val historyPrefs: StateFlow<HistoryPrefs> = mutableHistory
    private val mutablePresets = MutableStateFlow<List<CleanupPreset>>(emptyList())
    override val presets: StateFlow<List<CleanupPreset>> = mutablePresets
    private val mutableOnline = MutableStateFlow(onlineStore.read())
    val online: StateFlow<OnlinePrefs> = mutableOnline
    private val mutableRemote = MutableStateFlow(RemotePrefs.read(preferences))
    val remote: StateFlow<RemotePrefs> = mutableRemote
    val speechSources: Flow<SpeechSource> =
        combine(mutableSelected, mutableRemote, mutableOnline, mutableDictation, mutableModels, mutableDownload.map { it.keys }.distinctUntilChanged()) {
            speechSource()
        }.distinctUntilChanged()

    /** For what follows from other values. It lives as long as the app, like this repository. */
    private val derived = CoroutineScope(Dispatchers.Default)
    override val needsCleanupModel: StateFlow<Boolean> = combine(mutableCleanup, mutableModels, mutableSelectedCleanup, mutableRemote, mutableOnline) { on, models, chosen, remote, online ->
        cleanupMissing(on, models, chosen, remote, online)
    }.stateIn(derived, SharingStarted.Eagerly, false)
    override val remoteSpeech: StateFlow<Boolean> = speechSources.map { it.remote }.stateIn(derived, SharingStarted.Eagerly, speechSource().remote)
    override val ignoredBy: StateFlow<String?> = combine(mutableModels, mutableSelected, mutableOnline) { models, chosen, online ->
        models.firstOrNull { it.id == chosen }?.name?.takeIf { online.speechEndpoint() == null && !it.startsWith("Whisper", ignoreCase = true) }
    }.stateIn(derived, SharingStarted.Eagerly, null)
    private val mutableDesktops = MutableStateFlow<List<RemoteDesktop>>(emptyList())
    val desktops: StateFlow<List<RemoteDesktop>> = mutableDesktops

    private val mutableChanges = MutableStateFlow(0)
    /** Counts every change of the history, so Home, History and Stats read it again, also while the keyboard adds to it. */
    val historyChanges: StateFlow<Int> = mutableChanges

    private suspend fun <T> changeHistory(change: () -> T): T = withContext(Dispatchers.IO) { change().also { mutableChanges.update { it + 1 } } }

    suspend fun saveHistory(raw: String, text: String, spokenMs: Long, tookMs: Long) {
        if (text.isNotBlank()) changeHistory {
            historyStore.save(NewHistoryEntry(System.currentTimeMillis(), spokenMs.coerceAtLeast(0).toULong(), tookMs.coerceAtLeast(0).toULong(), raw, text, lastModel, language().orEmpty(), lastOutcome))
        }
    }

    suspend fun history(query: String, limit: Int, offset: Int): List<HistoryItem> = withContext(Dispatchers.IO) {
        historyStore.list(query, limit.coerceAtLeast(1).toUInt(), offset.coerceAtLeast(0).toUInt()).map(::item)
    }

    suspend fun historyItem(id: String): HistoryItem? = withContext(Dispatchers.IO) { historyStore.get(id)?.let(::item) }

    private fun item(entry: HistoryEntry) = HistoryItem(
        entry.id, entry.text, entry.rawText, entry.createdMs, entry.spokenMs.toLong(), entry.modelId.ifEmpty { null },
        entry.tookMs.toLong(), entry.words.toInt(), entry.language, entry.cleanup,
    )

    /** One line for each dictation since [sinceMs]: when, how many words and how long. The statistics are counted from it. */
    suspend fun activity(sinceMs: Long): List<Activity> = withContext(Dispatchers.IO) {
        historyStore.activity(sinceMs).map { Activity(it.createdMs, it.words.toInt(), it.spokenMs.toLong()) }
    }

    suspend fun deleteHistory(ids: List<String>) = changeHistory { historyStore.deleteMany(ids) }

    override suspend fun clearHistory() = changeHistory { historyStore.clear() }

    override suspend fun updateHistory(change: (HistoryPrefs) -> HistoryPrefs) = settings.withLock {
        withContext(Dispatchers.IO) {
            val prefs = change(mutableHistory.value)
            check(prefs.write(preferences.edit()).commit()) { "Could not save the history settings." }
            mutableHistory.value = prefs
            pruneHistory()
        }
    }

    /** Deletes what is older than "Keep History" allows. */
    suspend fun pruneHistory() {
        val days = mutableHistory.value.keepDays
        if (days > 0) changeHistory { historyStore.prune(System.currentTimeMillis() - days * 24L * 60 * 60 * 1000) }
    }

    override suspend fun storageBytes() = storage().total

    suspend fun exportHistory(format: String): File = withContext(Dispatchers.IO) {
        val folder = File(context.cacheDir, "export").apply { mkdirs() }
        folder.listFiles()?.forEach(File::delete)
        File(folder, "hushpen-history.${format.lowercase()}").also { historyStore.export(format.lowercase(), it.absolutePath) }
    }

    suspend fun lastText(): String? = withContext(Dispatchers.IO) { historyStore.lastText() }

    suspend fun savePreset(preset: CleanupPreset): CleanupPreset = withContext(Dispatchers.IO) {
        initialize()
        presetStore.save(preset).also { mutablePresets.value = presetStore.list() }
    }

    suspend fun deletePreset(id: String) = withContext(Dispatchers.IO) {
        initialize()
        presetStore.delete(id)
        mutablePresets.value = presetStore.list()
        if (mutableDictation.value.profile == id && mutablePresets.value.none { it.id == id }) selectPreset(PresetStore.Fallback)
    }

    suspend fun selectPreset(id: String) {
        initialize()
        require(mutablePresets.value.any { it.id == id }) { "That preset no longer exists." }
        updateDictation { it.copy(profile = id) }
    }

    /** Every key typed in a field saves, so the writes keep their turn. */
    suspend fun setOnline(prefs: OnlinePrefs) = settings.withLock {
        withContext(Dispatchers.IO) {
            val next = prefs.trimmed()
            check(onlineStore.write(next)) { "Could not save the online settings." }
            mutableOnline.value = next
        }
    }

    suspend fun testOnline(prefs: OnlinePrefs): String = withContext(Dispatchers.IO) {
        initialize()
        val next = prefs.trimmed()
        val listed = onlineModels(next.endpoint(""))
        val missing = next.missingModels(listed)
        if (missing.isEmpty()) "Connected. ${listed.size} models listed." else "Connected, but the server does not list ${missing.joinToString(" or ")}."
    }

    suspend fun loadDesktops() = withContext(Dispatchers.IO) {
        initialize()
        mutableDesktops.value = remoteClient.desktops()
    }

    suspend fun pairDesktop(code: String, address: String): RemoteDesktop = withContext(Dispatchers.IO) {
        initialize()
        remoteClient.pairCode(code, address, "").also { mutableDesktops.value = remoteClient.desktops() }
    }

    suspend fun pairDesktopQr(payload: String): RemoteDesktop = withContext(Dispatchers.IO) {
        initialize()
        remoteClient.pairQr(payload, "").also { mutableDesktops.value = remoteClient.desktops() }
    }

    suspend fun forgetDesktop(id: String) = withContext(Dispatchers.IO) {
        initialize()
        remoteClient.forget(id)
        mutableDesktops.value = remoteClient.desktops()
        setRemote(mutableRemote.value.without(id))
    }

    suspend fun pingDesktop(id: String): Int = withContext(Dispatchers.IO) {
        initialize()
        remoteClient.ping(id).toInt()
    }

    /** A null code creates a group. Pairing alone never starts sync. */
    suspend fun startSync(code: String?) = withContext(Dispatchers.IO) { remoteClient.startSync(code) }

    suspend fun syncCode(): String? = withContext(Dispatchers.IO) { remoteClient.syncCode() }

    val lastSynced get() = preferences.getLong("lastSynced", 0L)

    suspend fun syncStatus() = withContext(Dispatchers.IO) { remoteClient.syncStatus() }

    suspend fun stopSync() = withContext(Dispatchers.IO) {
        remoteClient.stopSync()
        preferences.edit().remove("lastSynced").apply()
    }

    /** Mirror only local edits to finished notes. Recordings stay in the native store. */
    override fun noteStoreId() = historyStore.syncId()

    override suspend fun saveNoteForSync(note: Note, updatedMs: Long) = withContext(Dispatchers.IO) {
        if (note.state == NoteState.Done) {
            historyStore.syncSaveNote(SyncNote(note.syncId, note.title, note.text, note.createdMs, updatedMs))
        }
    }

    override suspend fun deleteNoteForSync(id: String) = withContext(Dispatchers.IO) { historyStore.syncDeleteNote(id) }

    override suspend fun syncedNotes(): List<SyncNote> = withContext(Dispatchers.IO) { historyStore.syncNotes() }

    suspend fun syncNow(id: String?): SyncStatus = withContext(Dispatchers.IO) {
        val notes = (context as? NotesHost)?.notes
        val status = try {
            val exchange = { remoteClient.syncNow(historyStore, id) }
            notes?.syncNow(exchange) ?: exchange()
        } finally {
            // Received pages may have committed before the connection failed.
            mutableChanges.update { it + 1 }
        }
        if (status.phase == SyncPhase.SYNCED) preferences.edit().putLong("lastSynced", System.currentTimeMillis()).apply()
        status
    }

    suspend fun setRemote(prefs: RemotePrefs) = withContext(Dispatchers.IO) {
        check(prefs.write(preferences.edit()).commit()) { "Could not save the desktop settings." }
        mutableRemote.value = prefs
    }

    /** Copies a file that another app hands over, or gives null when it cannot be opened. The copy keeps the ending, which names the format. */
    private fun copyIn(uri: Uri, folder: File): File? {
        folder.mkdirs()
        val type = context.contentResolver.getType(uri)
        val extension = android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(type)
            ?: uri.lastPathSegment?.substringAfterLast('.', "")?.takeIf { it.length in 2..5 && it.all(Char::isLetterOrDigit) }
            ?: "audio"
        val copy = File(folder, "${UUID.randomUUID()}.$extension")
        // Android's own words for a file that was not handed over name packages and addresses.
        val copied = runCatching { context.contentResolver.openInputStream(uri)?.use { input -> copy.outputStream().use(input::copyTo) } }.getOrNull()
        if (copied == null) copy.delete()
        return copy.takeIf { copied != null }
    }

    suspend fun transcribeFile(uri: Uri, modelId: String?): String = withContext(Dispatchers.IO) {
        initialize()
        val speechModels = catalog.models().filter { it.kind == ModelKind.SPEECH && it.status == ModelStatus.READY }.map { it.id }
        val model = modelId?.takeIf { it in speechModels } ?: mutableSelected.value.takeIf { it in speechModels }
            ?: error(NO_MODEL)
        val folder = File(context.cacheDir, "import")
        val source = copyIn(uri, folder) ?: error("The shared file could not be opened.")
        val wav = File(folder, "${source.nameWithoutExtension}-16k.wav")
        try {
            val prompt = dictionary.prompt(model)
            turns.read(again = false) {
                try {
                    loadSpeech(model)
                    val text = try {
                        engine.importFile(source.absolutePath, language(), prompt).text
                    } catch (problem: Exception) {
                        currentCoroutineContext().ensureActive()
                        val scope = this@withContext
                        runCatching { AudioDecoder.toWav(source, wav) { !scope.isActive } }.getOrElse { throw problem }
                        currentCoroutineContext().ensureActive()
                        engine.importFile(wav.absolutePath, language(), prompt).text
                    }
                    dictionary.apply(text)
                } finally {
                    if (model != mutableSelected.value) unloadSpeech()
                }
            }
        } finally {
            source.delete()
            wav.delete()
        }
    }

    suspend fun storageItems(): List<StorageItem> = withContext(Dispatchers.IO) {
        initialize()
        val models = catalog.stored().map { StorageItem("${StorageScanner.ModelPrefix}${it.id}", "model", it.name, it.bytes.toLong(), it.modifiedMs, it.retired) }
        scanner.items(models, speaker.models().associate { it.id to it.name })
    }

    suspend fun storage(): StorageUsage = scanner.usage(storageItems())

    suspend fun deleteStorage(ids: List<String>) = withContext(Dispatchers.IO) {
        initialize()
        downloadFiles.delete(ids) { deleteItems(ids) }
    }

    private suspend fun deleteItems(ids: List<String>) {
        ids.forEach { id ->
            runCatching {
                when {
                    id.startsWith(StorageScanner.ModelPrefix) -> deleteModel(id.removePrefix(StorageScanner.ModelPrefix))
                    id == StorageScanner.SpeakersId -> deleteSpeakerModel()
                    id == StorageScanner.HistoryId -> changeHistory {
                        historyStore.clear()
                        historyStore.compact()
                    }
                    id == StorageScanner.ClipboardId -> ClipboardStore(context).run {
                        try {
                            clear(false)
                        } finally {
                            close()
                        }
                    }
                    id.startsWith(StorageScanner.VoicePrefix) && speakerHolder.isInitialized() -> speaker.delete(id.removePrefix(StorageScanner.VoicePrefix))
                    else -> scanner.delete(id)
                }
            }
        }
        mutableModels.value = catalog.models()
        readVoices()
        // The notice says whether the old file is still there.
        if (mutableMoved.value != null) leaveRetiredModel()
    }

    override suspend fun delete(id: String) = deleteStorage(listOf(StorageScanner.ModelPrefix + id))

    private suspend fun deleteModel(id: String) {
        if (id == mutableSelectedCleanup.value) {
            if (cleaning.get() > 0) return
            if (localHolder.isInitialized()) local.unload()
        }
        turns.use {
            if (id == mutableSelected.value && engineHolder.isInitialized()) unloadSpeech()
            catalog.delete(id)
        }
    }

    private val mutableVoices = MutableStateFlow<List<VoiceModel>>(emptyList())
    val voiceModels: StateFlow<List<VoiceModel>> = mutableVoices
    private val mutableReadAloud = MutableStateFlow(ReadAloudPrefs.read(preferences))
    val readAloud: StateFlow<ReadAloudPrefs> = mutableReadAloud

    private val mutableParts = MutableStateFlow<NeuttsParts?>(null)
    /** Null until [loadVoices] has looked. */
    val neuttsParts: StateFlow<NeuttsParts?> = mutableParts
    private val mutableToken = MutableStateFlow(onlineStore.hasModelToken())
    /** A Hugging Face token is saved. The token itself stays in here. */
    val hasModelToken: StateFlow<Boolean> = mutableToken

    /** An empty [token] removes the saved one. */
    suspend fun setModelToken(token: String) = withContext(Dispatchers.IO) {
        check(onlineStore.writeModelToken(token)) { "Could not save the token." }
        mutableToken.value = token.isNotBlank()
    }

    /** The models come last: the page waits for them, and then has everything. */
    private fun readVoices() {
        mutableParts.value = NeuttsParts(speaker.extras(ReadAloudPrefs.OwnVoicesModel), speaker.clonedVoices())
        mutableVoices.value = speaker.models()
        if (knownVoices != null) readSystemVoices()
    }

    suspend fun loadVoices() = withContext(Dispatchers.IO) { readVoices() }

    suspend fun renameClonedVoice(id: String, name: String) = withContext(Dispatchers.IO) {
        speaker.renameVoice(id, name.trim())
        readVoices()
    }

    suspend fun deleteClonedVoice(id: String) = withContext(Dispatchers.IO) {
        endSpeaking()
        speaker.deleteVoice(id)
        readVoices()
        if (mutableReadAloud.value.voice == id) setReadAloud(mutableReadAloud.value.copy(voice = ""))
    }

    /** The voices cannot change while one of them speaks, and a stop takes a moment. */
    private suspend fun endSpeaking(stopped: () -> Boolean = { false }): Long {
        val turn = playback.stop()
        withTimeoutOrNull(5_000) { while (playback.busy && !stopped()) delay(50) }
        check(!playback.busy || stopped()) { "Read aloud is still stopping. Try again in a moment." }
        return turn
    }

    suspend fun voiceChoices(modelId: String): List<VoiceChoice> = withContext(Dispatchers.IO) { speaker.voices(modelId) }

    private val voiceSelection = Mutex()

    suspend fun setReadAloud(prefs: ReadAloudPrefs, expected: ReadAloudPrefs? = null) = withContext(Dispatchers.IO) {
        voiceSelection.withLock {
            if (expected != null && expected != mutableReadAloud.value) return@withLock
            check(prefs.write(preferences.edit()).commit()) { "Could not save the read aloud settings." }
            mutableReadAloud.value = prefs
            if (knownVoices != null) readSystemVoices()
        }
    }

    /** A voice model or an extra of one. Only the pages for reading aloud start such a download, and they have the lists by then. */
    fun voiceModel(id: String) = (mutableVoices.value + mutableParts.value?.extras.orEmpty()).firstOrNull { it.id == id }

    fun isVoice(id: String) = voiceModel(id) != null

    suspend fun deleteVoice(id: String) = withContext(Dispatchers.IO) {
        try {
            downloadFiles.delete(listOf(StorageScanner.VoicePrefix + id)) { speaker.delete(id) }
        } finally {
            readVoices()
        }
    }

    private val mutableHeard = MutableStateFlow(false)

    /** True while the voice is heard. Before that it loads and makes the first words, which takes seconds. */
    val voiceHeard: StateFlow<Boolean> = mutableHeard

    suspend fun speak(text: String, prefs: ReadAloudPrefs = mutableReadAloud.value): Unit = withContext(Dispatchers.IO) {
        val scope = this
        // Only one voice speaks. The newest request wins, also over another app that reads with the system voice.
        val turn = endSpeaking()
        // The chosen voice model can be gone, such as after a clean-up in Storage.
        val with = prefs.among(speaker.models().filter { it.ready }.map { it.id })
        val output = PcmPlayer({ mutableHeard.value = true }) { scope.isActive }
        val generation = speaker.stopGeneration()
        playback.play(turn = turn, stop = {
            output.stop()
            if (speakerHolder.isInitialized()) speaker.stop()
        }) {
            try {
                speaker.speakSince(generation, with.model, text, with.voice.ifEmpty { null }, with.speed, output)
                output.finish()
            } finally {
                output.release()
                mutableHeard.value = false
            }
        }
    }

    fun stopSpeaking() {
        playback.stop()
    }

    /** The last [systemVoices], without a wait. Null before the first call. */
    @Volatile var knownVoices: SystemVoices? = null
        private set

    /** The voices of every downloaded voice model, for the system voice engine. */
    suspend fun systemVoices(): SystemVoices = withContext(Dispatchers.IO) {
        initialize()
        readSystemVoices()
    }

    private fun readSystemVoices(): SystemVoices {
        val voices = speaker.models().filter { it.ready }.flatMap { model ->
            speaker.voices(model.id).filter { it.language.isNotEmpty() }.map { SystemVoice(model.id, it.id, it.name, it.language) }
        }
        val prefs = mutableReadAloud.value.among(voices.map { it.model }.distinct())
        val own = voices.filter { it.model == prefs.model }
        val languages = voices.map { it.language } + listOf("en-US") + if (speaker.models().any { it.id == ReadAloudPrefs.OwnVoicesModel }) speaker.voiceLanguages().map { it.language } else emptyList()
        return SystemVoices(voices, own.firstOrNull { it.id == prefs.voice } ?: own.firstOrNull(), languages.toSet()).also { knownVoices = it }
    }

    /**
     * Gives the audio of [text] to [sink] for the system voice engine, which plays it. It ends what the app itself reads.
     * That takes a moment, so [stopped] is asked again before the voice starts.
     */
    suspend fun synthesize(text: String, voice: SystemVoice, speed: Float, stopped: () -> Boolean, sink: SpeechSink): Unit = withContext(Dispatchers.IO) {
        if (stopped()) return@withContext
        val turn = endSpeaking(stopped)
        if (stopped()) return@withContext
        val generation = speaker.stopGeneration()
        playback.play(turn = turn, stop = speaker::stop) {
            if (!stopped()) speaker.speakSince(generation, voice.model, text, voice.id, speed, sink)
        }
    }

    private companion object {
        const val NO_MODEL = "Download a speech model first."
        const val SPEECH_MOVED = "speechMoved"
        const val Used = "used"
    }
}

/** The ids of the TinyASR models start with this. Each one is a pack for a few languages. */
internal const val TINY_ASR = "tinyasr-"

/** Cleanup models that cannot edit by voice. */
private val CLEANUP_ONLY = setOf("s1-mini", "kirinki-edit-14m")

/** What earlier versions recommended, the newest first. */
private val EarlierDefaults = listOf("cohere-transcribe-2-nano-q8_0", "parakeet-v3-q4_k")

/** The speech model to use while none is saved: one that is downloaded, or else the recommended one. */
internal fun unsavedSpeech(models: List<Model>): Model? {
    val speech = models.filter { it.kind == ModelKind.SPEECH }
    val here = speech.filter { it.status == ModelStatus.READY }
    return here.firstOrNull { it.recommended }
        ?: EarlierDefaults.firstNotNullOfOrNull { id -> here.firstOrNull { it.id == id } }
        ?: here.lastOrNull()
        ?: speech.firstOrNull { it.recommended }
}

/**
 * The cleanup model to start with: the [saved] one while it is on the phone, else S1-mini, else the recommended one.
 * An older version saved its default model even when only S1-mini was downloaded.
 */
internal fun startCleanup(models: List<Model>, saved: String): Model? {
    val cleanup = models.filter { it.kind == ModelKind.CLEANUP }
    val here = cleanup.filter { it.status == ModelStatus.READY || it.status == ModelStatus.NEEDS_VERIFICATION }
    return here.firstOrNull { it.id == saved }
        ?: here.firstOrNull { it.id == "s1-mini" }
        ?: cleanup.firstOrNull { it.recommended }
        ?: cleanup.firstOrNull()
}

/** The downloaded TinyASR pack for [language], or null when the model in use stays. [packs] has the languages of each. */
internal fun packFor(language: String, selected: String, packs: Map<String, List<String>>): String? {
    if (language == DictationPrefs.AUTO || !selected.startsWith(TINY_ASR) || language in packs[selected].orEmpty()) return null
    return packs.entries.firstOrNull { language in it.value }?.key
}

/** Says that the chosen speech model left the app. [name] is the one in use now, if any is downloaded. */
internal fun movedNotice(name: String?, fileLeft: Boolean): String =
    "Your speech model was too slow to load on phones and tablets, so Hushpen no longer offers it. " +
        (if (name != null) "Hushpen now uses $name." else "Choose another one in Models.") +
        if (fileLeft) " The old file is still in Storage, where you can delete it." else ""

/** The name under which the speaker model downloads, beside the ids of the catalog. */
const val SPEAKER_LABELS = "speaker-labels"
internal const val WELCOMED = "app.welcomed"

/** What fails when no speech model is downloaded, and when nothing can do Edit by Voice. */
internal const val NO_SPEECH_MODEL = "ENGINE_NO_MODEL"
internal const val NO_EDIT_MODEL = "EDIT_NO_MODEL"

/** What fails when nothing can clean up selected text. */
internal const val NO_CLEANUP_MODEL = "CLEANUP_NO_MODEL"

/**
 * Why a cleanup may not replace the selected text, or null for a finished one. [here] is false for a paired computer or
 * an online model, and [installed] is false when this device has no model for it. [otherLanguage] is true when the
 * model here reads English only and the text is in another language.
 */
internal fun selectionProblem(outcome: String, here: Boolean, installed: Boolean, otherLanguage: Boolean = false): String? = when (outcome) {
    "used" -> null
    in setOf("unavailable", "off") if here && !installed -> NO_CLEANUP_MODEL
    "unavailable" if otherLanguage -> "This cleanup model reads English only, so the text was kept."
    "unavailable" -> if (here) "The cleanup model is busy or needs more free memory, so the text was kept." else "The cleanup model did not answer, so the text was kept."
    "guard_rejected" -> "The cleanup changed too much, so the text was kept."
    "off" -> "There was nothing to clean up."
    "timeout" -> "The cleanup took too long, so the text was kept."
    else -> "The cleanup failed, so the text was kept."
}
