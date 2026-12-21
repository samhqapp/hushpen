package com.mandalsuraj.hushpen

import android.content.Context
import android.app.ActivityManager
import android.os.Build
import com.mandalsuraj.hushpen.core.CleanupOptions
import com.mandalsuraj.hushpen.core.Dictionary
import com.mandalsuraj.hushpen.core.DictionaryEntry
import com.mandalsuraj.hushpen.core.DownloadProgress
import com.mandalsuraj.hushpen.core.Engine
import com.mandalsuraj.hushpen.core.Host
import com.mandalsuraj.hushpen.core.History
import com.mandalsuraj.hushpen.core.HostUnloadRule
import com.mandalsuraj.hushpen.core.NewHistoryEntry
import com.mandalsuraj.hushpen.core.LivePartial
import com.mandalsuraj.hushpen.core.PairedDesktop
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelFacts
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
import com.mandalsuraj.hushpen.core.VoiceChoice
import com.mandalsuraj.hushpen.core.VoiceModel
import com.mandalsuraj.hushpen.core.cleanTextPrompted
import com.mandalsuraj.hushpen.core.cleanupProfiles
import com.mandalsuraj.hushpen.core.onlineCleanup
import com.mandalsuraj.hushpen.core.onlineModels
import com.mandalsuraj.hushpen.core.onlineRewrite
import com.mandalsuraj.hushpen.core.onlineTranscribe
import com.mandalsuraj.hushpen.core.validCleanupPrompt
import com.mandalsuraj.hushpen.data.AudioDecoder
import com.mandalsuraj.hushpen.data.OnlineStore
import com.mandalsuraj.hushpen.data.PcmPlayer
import com.mandalsuraj.hushpen.data.PresetStore
import com.mandalsuraj.hushpen.data.ReadAloudPrefs
import com.mandalsuraj.hushpen.data.RemotePrefs
import com.mandalsuraj.hushpen.data.StorageScanner
import com.mandalsuraj.hushpen.data.cleanupEndpoint
import com.mandalsuraj.hushpen.data.endpoint
import com.mandalsuraj.hushpen.data.missingModels
import com.mandalsuraj.hushpen.data.speechEndpoint
import com.mandalsuraj.hushpen.data.trimmed
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardStore
import com.mandalsuraj.hushpen.data.CleanupPreset
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.data.HistoryStats
import com.mandalsuraj.hushpen.data.OnlinePrefs
import com.mandalsuraj.hushpen.data.StorageItem
import com.mandalsuraj.hushpen.data.StorageUsage
import com.mandalsuraj.hushpen.ime.HapticStrength
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.KeyboardTheme
import com.mandalsuraj.hushpen.ime.MicMode
import com.mandalsuraj.hushpen.ime.RecentEmoji
import com.mandalsuraj.hushpen.ime.SpeechRoute
import com.mandalsuraj.hushpen.ime.SpeechSource
import com.mandalsuraj.hushpen.server.NativeSystemLlm
import com.mandalsuraj.hushpen.server.ServerController
import com.mandalsuraj.hushpen.server.ServerState
import com.mandalsuraj.hushpen.screens.DevicesData
import com.mandalsuraj.hushpen.screens.DictionaryData
import com.mandalsuraj.hushpen.screens.ModelsData
import com.mandalsuraj.hushpen.screens.SettingsData
import java.io.File
import java.util.UUID
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

data class DownloadState(val modelId: String? = null, val done: ULong = 0u, val total: ULong = 0u, val verifying: Boolean = false)

class PhoneRepository(private val context: Context) : ModelsData, SettingsData, DevicesData, DictionaryData {
    private val preferences = context.getSharedPreferences("phone", Context.MODE_PRIVATE)
    private val initialization = Mutex()
    private val speech = Mutex()
    private val cleanupSelection = Mutex()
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
    private val hostHolder = lazy { Host(engine, Build.MODEL.take(32).ifBlank { "Android phone" }, system) }
    val host: Host by hostHolder
    private val mutableServer = MutableStateFlow(ServerState())
    override val serverState: StateFlow<ServerState> = mutableServer
    private val controllerHolder = lazy { ServerController(context.applicationContext, host, mutableServer).also { it.foreground(activityVisible) } }
    val serverController: ServerController by controllerHolder
    private val remoteHolder = lazy { RemoteClient(dataDir.absolutePath) }
    private val remoteClient: RemoteClient by remoteHolder
    private val speakerHolder = lazy { Speaker(dataDir.absolutePath) }
    private val speaker: Speaker by speakerHolder
    @Volatile private var player: PcmPlayer? = null
    private val onlineStore = OnlineStore(context.getSharedPreferences("online", Context.MODE_PRIVATE))
    private val scanner by lazy { StorageScanner(context.filesDir, context.cacheDir, dataDir) }
    private val cleaning = AtomicInteger()
    private val mutableModels = MutableStateFlow<List<Model>>(emptyList())
    override val models: StateFlow<List<Model>> = mutableModels
    private val mutableSelected = MutableStateFlow(preferences.getString("speechModel", "").orEmpty())
    override val selectedModel: StateFlow<String> = mutableSelected
    private val mutableSelectedCleanup = MutableStateFlow(preferences.getString("cleanupModel", "s1-mini").orEmpty())
    override val selectedCleanupModel: StateFlow<String> = mutableSelectedCleanup
    private val mutableCleanup = MutableStateFlow(preferences.getBoolean("cleanup", false))
    override val cleanupEnabled: StateFlow<Boolean> = mutableCleanup
    private val mutableHaptics = MutableStateFlow(preferences.getBoolean("haptics", true))
    override val hapticsEnabled: StateFlow<Boolean> = mutableHaptics
    private val mutableKeyboard = MutableStateFlow(readKeyboardPrefs())
    override val keyboardPrefs: StateFlow<KeyboardPrefs> = mutableKeyboard
    private val emojiChanges = Mutex()
    private val mutableEmoji = MutableStateFlow(RecentEmoji.decode(preferences.getString("kb.recentEmoji", null)))
    val recentEmoji: StateFlow<List<String>> = mutableEmoji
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
    private val mutableDownload = MutableStateFlow(DownloadState())
    override val download: StateFlow<DownloadState> = mutableDownload
    private val mutableSystemAvailable = MutableStateFlow(false)
    override val systemAvailable: StateFlow<Boolean> = mutableSystemAvailable
    private val mutableClients = MutableStateFlow<List<PairedDesktop>>(emptyList())
    override val pairedClients: StateFlow<List<PairedDesktop>> = mutableClients
    private val mutableRules = MutableStateFlow<List<HostUnloadRule>>(emptyList())
    override val allowedRules: StateFlow<List<HostUnloadRule>> = mutableRules
    private val mutableRule = MutableStateFlow<HostUnloadRule>(readRule())
    override val unloadRule: StateFlow<HostUnloadRule> = mutableRule

    override suspend fun initialize() = withContext(Dispatchers.IO) {
        initialization.withLock {
            if (ready) return@withLock
            val data = dataDir.absolutePath
            val memory = ActivityManager.MemoryInfo().also {
                context.getSystemService(ActivityManager::class.java).getMemoryInfo(it)
            }.totalMem.toULong()
            totalMemory = memory
            catalog = ModelRepository.withMemory(data, memory)
            dictionary = Dictionary(data)
            mutableWords.value = dictionary.list()
            val cleanupModels = catalog.models().filter { it.kind == ModelKind.CLEANUP }
            val cleanupModel = cleanupModels.firstOrNull { it.id == mutableSelectedCleanup.value }
                ?: cleanupModels.firstOrNull { it.recommended }
                ?: cleanupModels.firstOrNull()
            mutableSelectedCleanup.value = cleanupModel?.id.orEmpty()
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
            if (mutableSelected.value.isEmpty()) {
                mutableSelected.value = mutableModels.value.firstOrNull { it.kind == ModelKind.SPEECH && it.recommended }?.id.orEmpty()
            }
            mutableLanguages.value = languagesOf(mutableSelected.value)
            mutableSystemAvailable.value = system.available()
            ready = true
            nativeSystem.foreground = activityVisible
            editNative.foreground = activityVisible
        }
    }

    override suspend fun refresh() = withContext(Dispatchers.IO) {
        initialize()
        mutableModels.value = catalog.models()
        mutableSystemAvailable.value = system.available()
        if (hostHolder.isInitialized()) loadHost()
    }

    private fun loadHost() {
        mutableRules.value = host.allowedUnloadRules()
        mutableClients.value = host.pairedClients()
    }

    override suspend fun download(id: String) = withContext(Dispatchers.IO) {
        initialize()
        check(mutableDownload.compareAndSet(DownloadState(), DownloadState(modelId = id))) {
            "A model download is already running."
        }
        try {
            val downloaded = catalog.download(id, object : DownloadProgress {
                override fun bytes(done: ULong, total: ULong) {
                    mutableDownload.value = DownloadState(id, done, total)
                }
                override fun verifying() {
                    mutableDownload.value = mutableDownload.value.copy(verifying = true)
                }
            })
            if (downloaded) {
                mutableModels.value = catalog.models()
                if (catalog.models().any { it.id == id && it.kind == ModelKind.CLEANUP }) {
                    if (catalog.models().none { it.id == mutableSelectedCleanup.value && it.status == ModelStatus.READY }) selectModel(id)
                } else {
                    val selected = catalog.selectionAfterDownload(mutableSelected.value, id)
                    if (selected != mutableSelected.value) selectModel(selected)
                }
            }
            refresh()
        } finally {
            mutableDownload.value = DownloadState()
        }
    }

    override fun cancelDownload() { if (ready) catalog.cancelDownload() }

    fun cancelSpeech() {
        if (engineHolder.isInitialized()) engine.cancel()
        if (remoteHolder.isInitialized()) remoteClient.cancel()
    }

    internal fun shutdown() {
        if (hostHolder.isInitialized()) host.stop()
        if (localHolder.isInitialized()) local.shutdown()
        if (engineHolder.isInitialized()) engine.shutdown()
        if (speakerHolder.isInitialized()) speaker.shutdown()
    }

    suspend fun releaseSpeech() = withContext(Dispatchers.IO) {
        if (engineHolder.isInitialized()) speech.withLock { unloadSpeech() }
    }

    private fun loadSpeech(model: String) {
        if (mutableLoaded.value != model) mutableLoaded.value = null
        try {
            engine.load(model)
        } catch (problem: Exception) {
            mutableLoaded.value = null
            throw problem
        }
        mutableLoaded.value = model
    }

    private fun unloadSpeech() {
        engine.unload()
        mutableLoaded.value = null
    }

    fun setActivityVisible(visible: Boolean) {
        activityVisible = visible
        if (ready) {
            nativeSystem.foreground = activityVisible
            editNative.foreground = activityVisible
        }
        if (controllerHolder.isInitialized()) serverController.foreground(visible)
    }

    override suspend fun verify(id: String): Boolean = withContext(Dispatchers.IO) {
        initialize()
        catalog.verify(id).also { refresh() }
    }

    override suspend fun selectModel(id: String) = withContext(Dispatchers.IO) {
        initialize()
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
            return@withContext
        }
        speech.withLock {
            if (engineHolder.isInitialized()) unloadSpeech()
            if (!preferences.edit().putString("speechModel", id).commit()) {
                preferences.edit().putString("speechModel", mutableSelected.value).commit()
                error("Could not save the speech model.")
            }
            mutableSelected.value = id
            mutableLanguages.value = languagesOf(id)
        }
    }

    fun modelFacts(id: String): ModelFacts? = if (ready) catalog.facts(id) else null

    private fun languagesOf(id: String) = catalog.facts(id)?.languages.orEmpty()

    private fun language() = mutableDictation.value.language.takeIf { it != DictationPrefs.AUTO }

    private fun speechDesktop() = mutableRemote.value.speechDesktop()

    private fun localSpeech() = speechDesktop() == null && mutableOnline.value.speechEndpoint() == null

    fun speechSource() = SpeechSource(
        model = mutableSelected.value,
        threads = mutableDictation.value.threads,
        serving = serverState.value.running,
        desktop = speechDesktop(),
        online = mutableOnline.value.speechEndpoint()?.let { "${it.baseUrl} ${it.model}" },
    )

    suspend fun loadSelectedModel(): SpeechRoute = withContext(Dispatchers.IO) {
        initialize()
        if (!localSpeech()) return@withContext SpeechRoute.Remote
        speech.withLock {
            currentCoroutineContext().ensureActive()
            if (!localSpeech()) return@withLock SpeechRoute.Remote
            speechSource().contention?.let { error(it) }
            val model = mutableSelected.value
            loadSpeech(model)
            SpeechRoute.Local(model)
        }
    }

    suspend fun transcribe(wav: File): String = withContext(Dispatchers.IO) {
        initialize()
        val model = mutableSelected.value
        val prompt = dictionary.prompt(model)
        val desktop = speechDesktop()
        val endpoint = mutableOnline.value.speechEndpoint()
        if (desktop != null) {
            lastModel = model
            return@withContext remoteClient.transcribe(desktop, wav.absolutePath, model, language(), prompt).text
        }
        if (endpoint != null) {
            lastModel = endpoint.model
            return@withContext onlineTranscribe(endpoint, wav.absolutePath, language(), prompt).text
        }
        speech.withLock {
            currentCoroutineContext().ensureActive()
            loadSpeech(model)
            lastModel = model
            currentCoroutineContext().ensureActive()
            engine.transcribeWith(wav.absolutePath, language(), prompt).text
        }
    }

    suspend fun startLive(wav: File, onPartial: (String) -> Unit): ULong = withContext(Dispatchers.IO) {
        initialize()
        check(localSpeech()) { "Live preview needs the model on this phone." }
        speech.withLock {
            val model = mutableSelected.value
            loadSpeech(model)
            lastModel = model
            var waited = 0
            while (wav.length() < 44 && waited < 1_000) {
                delay(10)
                waited += 10
            }
            engine.startLive(wav.absolutePath, language(), dictionary.prompt(model), object : LivePartial {
                override fun text(text: String) = onPartial(text)
            })
        }
    }

    suspend fun finishLive(job: ULong): String = withContext(Dispatchers.IO) { engine.finishLive(job).text }

    suspend fun cleanup(raw: String): String = withContext(Dispatchers.IO) {
        initialize()
        val prefs = mutableDictation.value
        val plan = presetStore.plan(prefs.profile)
        val options = CleanupOptions(prefs.rules, prefs.spokenPunctuation, plan.profile)
        val rules = { cleanTextPrompted(raw, null, options, "") }
        val desktop = mutableRemote.value.cleanupDesktop()
        val endpoint = mutableOnline.value.cleanupEndpoint()
        val cleaned = when {
            !mutableCleanup.value -> rules()
            desktop != null -> orRules(rules) { remoteClient.cleanup(desktop, raw, options, plan.prompt) }
            endpoint != null -> orRules(rules) { onlineCleanup(endpoint, raw, options, plan.prompt, dictionary.list().map { it.phrase }) }
            else -> onDevice { cleanTextPrompted(raw, system, options, plan.prompt) }
        }
        lastOutcome = cleaned.outcome
        dictionary.apply(cleaned.text)
    }

    private inline fun orRules(rules: () -> CleanupResult, work: () -> CleanupResult): CleanupResult = try {
        work()
    } catch (problem: Exception) {
        rules().copy(outcome = "error")
    }

    private suspend fun onDevice(work: () -> CleanupResult): CleanupResult {
        system.setLocal(local)
        if (!nativeSystem.available() && local.ready()) releaseSpeech()
        cleaning.incrementAndGet()
        return try {
            work()
        } finally {
            cleaning.decrementAndGet()
        }
    }

    suspend fun rewrite(text: String, instruction: String): String = withContext(Dispatchers.IO) {
        initialize()
        val edits = mutableSelectedCleanup.value != "s1-mini" && local.ready()
        editSystem.setLocal(if (edits) local else null)
        if (edits && !editNative.available()) releaseSpeech()
        cleaning.incrementAndGet()
        var done = try {
            editSystem.rewrite(text, instruction)
        } finally {
            cleaning.decrementAndGet()
        }
        val desktop = mutableRemote.value.cleanupDesktop()
        if (done.outcome != Used && desktop != null) {
            done = runCatching { remoteClient.rewrite(desktop, text, instruction) }.getOrDefault(done)
        }
        val online = mutableOnline.value
        if (done.outcome != Used && online.enabled && online.baseUrl.isNotBlank() && online.cleanupModel.isNotBlank()) {
            done = onlineRewrite(online.endpoint(online.cleanupModel), text, instruction)
        }
        when (done.outcome) {
            Used -> dictionary.apply(done.text)
            "guard_rejected" -> error("The edit changed too much, so the text was kept.")
            "timeout" -> error("The edit took too long.")
            "error" -> error("The edit failed.")
            else -> error("Edit by voice needs the system model with Hushpen open, a paired desktop, or an online model.")
        }
    }

    override suspend fun setDictationPrefs(prefs: DictationPrefs) = withContext(Dispatchers.IO) {
        initialize()
        val previous = mutableDictation.value
        if (prefs.threads != previous.threads && engineHolder.isInitialized()) speech.withLock {
            engine.setThreads(prefs.threads.toUInt())
            mutableLoaded.value = null
        }
        check(prefs.write(preferences.edit()).commit()) { "Could not save the dictation settings." }
        mutableDictation.value = prefs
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

    override suspend fun setHaptics(enabled: Boolean) = setKeyboardPrefs(mutableKeyboard.value.copy(haptics = enabled))

    override suspend fun setKeyboardPrefs(prefs: KeyboardPrefs) = withContext(Dispatchers.IO) {
        check(prefs.write(preferences.edit()).commit()) { "Could not save the keyboard settings." }
        mutableKeyboard.value = prefs
        mutableHaptics.value = prefs.haptics
    }

    suspend fun useEmoji(emoji: String) = changeEmoji { RecentEmoji.add(it, emoji) }

    suspend fun clearRecentEmoji() = changeEmoji { emptyList() }

    private suspend fun changeEmoji(change: (List<String>) -> List<String>) = withContext(Dispatchers.IO) {
        emojiChanges.withLock {
            val next = change(mutableEmoji.value)
            check(preferences.edit().putString("kb.recentEmoji", RecentEmoji.encode(next)).commit()) { "Could not save recent emoji." }
            mutableEmoji.value = next
        }
    }

    private fun readKeyboardPrefs(): KeyboardPrefs = KeyboardPrefs.read(preferences)

    private inline fun <reified T : Enum<T>> enumOr(name: String?, default: T): T =
        enumValues<T>().firstOrNull { it.name == name } ?: default

    override suspend fun setUnloadRule(rule: HostUnloadRule) = withContext(Dispatchers.IO) {
        initialize()
        host.validateUnloadRule(rule)
        val value = when (rule) {
            HostUnloadRule.KeepLoaded -> "keep"
            is HostUnloadRule.AfterIdle -> "idle"
            HostUnloadRule.WhenMemoryLow -> "memory"
            HostUnloadRule.WhileServerModeOpen -> "foreground"
        }
        check(preferences.edit().putString("unloadRule", value).putInt("idleMinutes", (rule as? HostUnloadRule.AfterIdle)?.minutes?.toInt() ?: 30).commit()) { "Could not save the unload rule." }
        mutableRule.value = rule
    }

    override suspend fun pair(payload: String) = withContext(Dispatchers.IO) {
        initialize()
        host.pair(payload).also { mutableClients.value = host.pairedClients() }
    }

    override suspend fun pairCode(code: String, address: String) = withContext(Dispatchers.IO) {
        initialize()
        host.pairCode(code, address).also { mutableClients.value = host.pairedClients() }
    }

    override suspend fun openPairing() = withContext(Dispatchers.IO) { initialize(); host.openPairing() }
    override suspend fun closePairing() = withContext(Dispatchers.IO) { initialize(); host.closePairing() }
    override suspend fun pairingState() = withContext(Dispatchers.IO) { initialize(); host.pairingState() }
    override suspend fun answerPairing(number: String, approve: Boolean) = withContext(Dispatchers.IO) { initialize(); host.answerPairing(number, approve) }

    override suspend fun forget(id: String) = withContext(Dispatchers.IO) {
        initialize()
        host.forget(id)
        mutableClients.value = host.pairedClients()
    }

    override fun startServing() = Unit
    override fun stopServing() { if (controllerHolder.isInitialized()) serverController.stop() }

    private val historyStore by lazy { History(dataDir.apply { mkdirs() }.absolutePath) }
    @Volatile private var lastModel = ""
    @Volatile private var lastOutcome = "off"
    private val mutablePresets = MutableStateFlow<List<CleanupPreset>>(emptyList())
    val presets: StateFlow<List<CleanupPreset>> = mutablePresets
    private val mutableOnline = MutableStateFlow(onlineStore.read())
    val online: StateFlow<OnlinePrefs> = mutableOnline
    private val mutableRemote = MutableStateFlow(RemotePrefs.read(preferences))
    val remote: StateFlow<RemotePrefs> = mutableRemote
    val speechSources: Flow<SpeechSource> =
        combine(mutableSelected, mutableRemote, mutableOnline, mutableDictation, serverState) { _, _, _, _, _ -> speechSource() }.distinctUntilChanged()
    private val mutableDesktops = MutableStateFlow<List<RemoteDesktop>>(emptyList())
    val desktops: StateFlow<List<RemoteDesktop>> = mutableDesktops

    suspend fun saveHistory(raw: String, text: String, spokenMs: Long, tookMs: Long) = withContext(Dispatchers.IO) {
        if (text.isBlank()) return@withContext
        historyStore.save(NewHistoryEntry(System.currentTimeMillis(), spokenMs.coerceAtLeast(0).toULong(), tookMs.coerceAtLeast(0).toULong(), raw, text, lastModel, language().orEmpty(), lastOutcome))
        Unit
    }

    suspend fun history(query: String, limit: Int, offset: Int): List<HistoryItem> = withContext(Dispatchers.IO) {
        historyStore.list(query, limit.coerceAtLeast(1).toUInt(), offset.coerceAtLeast(0).toUInt()).map {
            HistoryItem(it.id, it.text, it.rawText, it.createdMs, it.spokenMs.toLong(), it.modelId.ifEmpty { null })
        }
    }

    suspend fun deleteHistory(ids: List<String>) = withContext(Dispatchers.IO) { historyStore.deleteMany(ids) }

    suspend fun clearHistory() = withContext(Dispatchers.IO) { historyStore.clear() }

    suspend fun exportHistory(format: String): File = withContext(Dispatchers.IO) {
        val folder = File(context.cacheDir, "export").apply { mkdirs() }
        folder.listFiles()?.forEach(File::delete)
        File(folder, "hushpen-history.${format.lowercase()}").also { historyStore.export(format.lowercase(), it.absolutePath) }
    }

    suspend fun historyStats(sinceMs: Long): HistoryStats = withContext(Dispatchers.IO) {
        historyStore.totals(sinceMs).let { HistoryStats(it.words.toLong(), it.dictations.toLong(), it.spokenMs.toLong()) }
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
        setDictationPrefs(mutableDictation.value.copy(profile = id))
    }

    suspend fun setOnline(prefs: OnlinePrefs) = withContext(Dispatchers.IO) {
        val next = prefs.trimmed()
        check(onlineStore.write(next)) { "Could not save the online settings." }
        mutableOnline.value = next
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

    suspend fun pairDesktop(code: String, address: String): RemoteDesktop = paired { remoteClient.pairCode(code, address, "") }

    suspend fun pairDesktopQr(payload: String): RemoteDesktop = paired { remoteClient.pairQr(payload, "") }

    private suspend fun paired(pair: () -> RemoteDesktop) = withContext(Dispatchers.IO) {
        initialize()
        pair().also { mutableDesktops.value = remoteClient.desktops() }
    }

    suspend fun renameDesktop(id: String, name: String) = withContext(Dispatchers.IO) {
        initialize()
        remoteClient.rename(id, name)
        mutableDesktops.value = remoteClient.desktops()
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

    suspend fun setRemote(prefs: RemotePrefs) = withContext(Dispatchers.IO) {
        check(prefs.write(preferences.edit()).commit()) { "Could not save the desktop settings." }
        mutableRemote.value = prefs
    }

    suspend fun transcribeFile(uri: android.net.Uri, modelId: String?): String = withContext(Dispatchers.IO) {
        initialize()
        val speechModels = catalog.models().filter { it.kind == ModelKind.SPEECH && it.status == ModelStatus.READY }.map { it.id }
        val model = modelId?.takeIf { it in speechModels } ?: mutableSelected.value.takeIf { it in speechModels }
            ?: error("Download a speech model first.")
        val folder = File(context.cacheDir, "import").apply { mkdirs() }
        val type = context.contentResolver.getType(uri)
        val extension = android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(type)
            ?: uri.lastPathSegment?.substringAfterLast('.', "")?.takeIf { it.length in 2..5 && it.all(Char::isLetterOrDigit) }
            ?: "audio"
        val source = File(folder, "${UUID.randomUUID()}.$extension")
        val wav = File(folder, "${source.nameWithoutExtension}-16k.wav")
        try {
            context.contentResolver.openInputStream(uri)?.use { input -> source.outputStream().use(input::copyTo) }
                ?: error("The shared file could not be opened.")
            val prompt = dictionary.prompt(model)
            speech.withLock {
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
        scanner.items(catalog.stored().map { StorageItem("${StorageScanner.ModelPrefix}${it.id}", "model", it.name, it.bytes.toLong(), it.modifiedMs) })
    }

    suspend fun storage(): StorageUsage = scanner.usage(storageItems())

    suspend fun deleteStorage(ids: List<String>) = withContext(Dispatchers.IO) {
        initialize()
        ids.forEach { id ->
            runCatching {
                when {
                    id.startsWith(StorageScanner.ModelPrefix) -> deleteModel(id.removePrefix(StorageScanner.ModelPrefix))
                    id == StorageScanner.HistoryId -> {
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
    }

    private fun deleteModel(id: String) {
        if (mutableDownload.value.modelId == id) return
        if (id == mutableSelectedCleanup.value) {
            if (cleaning.get() > 0) return
            if (localHolder.isInitialized()) local.unload()
        }
        if (!speech.tryLock()) return
        try {
            if (engineHolder.isInitialized()) unloadSpeech()
            catalog.delete(id)
        } finally {
            speech.unlock()
        }
    }

    private val mutableVoices = MutableStateFlow<List<VoiceModel>>(emptyList())
    val voiceModels: StateFlow<List<VoiceModel>> = mutableVoices
    private val mutableVoiceDownload = MutableStateFlow(DownloadState())
    val voiceDownload: StateFlow<DownloadState> = mutableVoiceDownload
    private val mutableReadAloud = MutableStateFlow(ReadAloudPrefs.read(preferences))
    val readAloud: StateFlow<ReadAloudPrefs> = mutableReadAloud

    suspend fun loadVoices() = withContext(Dispatchers.IO) { mutableVoices.value = speaker.models() }

    suspend fun voiceChoices(modelId: String): List<VoiceChoice> = withContext(Dispatchers.IO) { speaker.voices(modelId) }

    suspend fun setReadAloud(prefs: ReadAloudPrefs) = withContext(Dispatchers.IO) {
        check(prefs.write(preferences.edit()).commit()) { "Could not save the read aloud settings." }
        mutableReadAloud.value = prefs
    }

    suspend fun downloadVoice(id: String) = withContext(Dispatchers.IO) {
        check(mutableVoiceDownload.compareAndSet(DownloadState(), DownloadState(modelId = id))) { "A voice download is already running." }
        try {
            speaker.download(id, object : DownloadProgress {
                override fun bytes(done: ULong, total: ULong) {
                    mutableVoiceDownload.value = DownloadState(id, done, total)
                }
                override fun verifying() {
                    mutableVoiceDownload.value = mutableVoiceDownload.value.copy(verifying = true)
                }
            })
        } finally {
            mutableVoiceDownload.value = DownloadState()
            mutableVoices.value = speaker.models()
        }
    }

    fun cancelVoiceDownload() { if (speakerHolder.isInitialized()) speaker.cancelDownload() }

    suspend fun deleteVoice(id: String) = withContext(Dispatchers.IO) {
        try {
            speaker.delete(id)
        } finally {
            mutableVoices.value = speaker.models()
        }
    }

    suspend fun speak(text: String): Unit = withContext(Dispatchers.IO) {
        val prefs = mutableReadAloud.value
        val scope = this
        val output = PcmPlayer { scope.isActive }
        player = output
        try {
            speaker.speak(prefs.model, text, prefs.voice.ifEmpty { null }, prefs.speed, output)
            output.finish()
        } finally {
            output.release()
            if (player === output) player = null
        }
    }

    fun stopSpeaking() {
        if (speakerHolder.isInitialized()) speaker.stop()
        player?.stop()
    }

    suspend fun releaseVoice() = withContext(Dispatchers.IO) { if (speakerHolder.isInitialized()) speaker.unload() }

    private companion object {
        const val Used = "used"
    }

    private fun readRule(): HostUnloadRule = when (preferences.getString("unloadRule", "keep")) {
        "idle" -> HostUnloadRule.AfterIdle(preferences.getInt("idleMinutes", 30).toUInt())
        "memory" -> HostUnloadRule.WhenMemoryLow
        "foreground" -> HostUnloadRule.WhileServerModeOpen
        else -> HostUnloadRule.KeepLoaded
    }
}
