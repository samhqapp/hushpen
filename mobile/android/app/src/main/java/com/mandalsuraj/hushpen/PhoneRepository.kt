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
import com.mandalsuraj.hushpen.core.cleanTextWith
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
import com.mandalsuraj.hushpen.server.NativeSystemLlm
import com.mandalsuraj.hushpen.server.ServerController
import com.mandalsuraj.hushpen.server.ServerState
import com.mandalsuraj.hushpen.screens.DevicesData
import com.mandalsuraj.hushpen.screens.DictionaryData
import com.mandalsuraj.hushpen.screens.ModelsData
import com.mandalsuraj.hushpen.screens.SettingsData
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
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
    private lateinit var local: LocalCleanup
    private lateinit var dictionary: Dictionary
    lateinit var engine: Engine
        private set
    lateinit var host: Host
        private set
    lateinit var serverController: ServerController
        private set
    override val serverState: StateFlow<ServerState> get() = serverController.state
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
            val data = File(context.filesDir, "hushpen").absolutePath
            val memory = ActivityManager.MemoryInfo().also {
                context.getSystemService(ActivityManager::class.java).getMemoryInfo(it)
            }.totalMem.toULong()
            totalMemory = memory
            catalog = ModelRepository.withMemory(data, memory)
            engine = Engine(data)
            engine.setThreads(mutableDictation.value.threads.toUInt())
            dictionary = Dictionary(data)
            mutableWords.value = dictionary.list()
            local = LocalCleanup(data, memory)
            local.setMemoryBudget(memory)
            val cleanupModels = catalog.models().filter { it.kind == ModelKind.CLEANUP }
            val cleanupModel = cleanupModels.firstOrNull { it.id == mutableSelectedCleanup.value }
                ?: cleanupModels.firstOrNull { it.recommended }
                ?: cleanupModels.firstOrNull()
            cleanupModel?.let { local.setModel(it.id) }
            mutableSelectedCleanup.value = cleanupModel?.id.orEmpty()
            nativeSystem = NativeSystemLlm().also {
                it.enabled = mutableCleanup.value
                it.foreground = activityVisible
            }
            system = SystemCleanup(nativeSystem)
            system.setLocal(if (mutableCleanup.value) local else null)
            host = Host(engine, Build.MODEL.take(32).ifBlank { "Android phone" }, system)
            serverController = ServerController(context.applicationContext, host)
            mutableModels.value = catalog.models()
            if (mutableSelected.value.isEmpty()) {
                mutableSelected.value = mutableModels.value.firstOrNull { it.kind == ModelKind.SPEECH && it.recommended }?.id.orEmpty()
            }
            mutableLanguages.value = languagesOf(mutableSelected.value)
            mutableRules.value = host.allowedUnloadRules()
            mutableSystemAvailable.value = system.available()
            mutableClients.value = host.pairedClients()
            ready = true
            nativeSystem.foreground = activityVisible
            serverController.foreground(activityVisible)
        }
    }

    override suspend fun refresh() = withContext(Dispatchers.IO) {
        initialize()
        mutableModels.value = catalog.models()
        mutableSystemAvailable.value = system.available()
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

    fun cancelSpeech() { if (ready) engine.cancel() }

    internal fun shutdown() {
        if (ready) {
            host.stop()
            local.shutdown()
            engine.shutdown()
        }
    }

    suspend fun releaseSpeech() = withContext(Dispatchers.IO) {
        if (ready) speech.withLock { host.releaseLocalModel() }
    }

    fun setActivityVisible(visible: Boolean) {
        activityVisible = visible
        if (ready) {
            nativeSystem.foreground = activityVisible
            serverController.foreground(visible)
        }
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
                    local.setModel(id)
                } catch (problem: Exception) {
                    preferences.edit().putString("cleanupModel", previous).commit()
                    throw problem
                }
                mutableSelectedCleanup.value = id
            }
            return@withContext
        }
        speech.withLock {
            engine.unload()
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

    suspend fun loadSelectedModel() = withContext(Dispatchers.IO) {
        initialize()
        speech.withLock { engine.load(mutableSelected.value) }
    }

    suspend fun transcribe(wav: File): String = withContext(Dispatchers.IO) {
        initialize()
        speech.withLock {
            currentCoroutineContext().ensureActive()
            val model = mutableSelected.value
            engine.load(model)
            currentCoroutineContext().ensureActive()
            engine.transcribeWith(wav.absolutePath, language(), dictionary.prompt(model)).text
        }
    }

    suspend fun startLive(wav: File, onPartial: (String) -> Unit): ULong = withContext(Dispatchers.IO) {
        initialize()
        speech.withLock {
            val model = mutableSelected.value
            engine.load(model)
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
        val enabled = mutableCleanup.value
        if (enabled && !nativeSystem.available() && local.ready()) releaseSpeech()
        val cleaned = cleanTextWith(raw, if (enabled) system else null, CleanupOptions(prefs.rules, prefs.spokenPunctuation, prefs.profile)).text
        dictionary.apply(cleaned)
    }

    override suspend fun setDictationPrefs(prefs: DictationPrefs) = withContext(Dispatchers.IO) {
        initialize()
        val previous = mutableDictation.value
        if (prefs.threads != previous.threads) speech.withLock { engine.setThreads(prefs.threads.toUInt()) }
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
            system.setLocal(if (enabled) local else null)
            mutableCleanup.value = enabled
            mutableSystemAvailable.value = system.available()
        }
    }

    override suspend fun setHaptics(enabled: Boolean) = setKeyboardPrefs(mutableKeyboard.value.copy(haptics = enabled))

    override suspend fun setKeyboardPrefs(prefs: KeyboardPrefs) = withContext(Dispatchers.IO) {
        check(preferences.edit()
            .putBoolean("kb.sound", prefs.sound)
            .putBoolean("haptics", prefs.haptics)
            .putString("kb.hapticStrength", prefs.hapticStrength.name)
            .putBoolean("kb.popups", prefs.popups)
            .putBoolean("kb.autoCap", prefs.autoCap)
            .putBoolean("kb.doubleSpace", prefs.doubleSpace)
            .putBoolean("kb.capsLock", prefs.capsLock)
            .putBoolean("kb.trackpad", prefs.trackpad)
            .putBoolean("kb.numberHints", prefs.numberHints)
            .putString("kb.theme", prefs.theme.name)
            .putString("kb.micMode", prefs.micMode.name)
            .putBoolean("kb.autoStart", prefs.autoStart)
            .putInt("kb.warmMinutes", prefs.warmMinutes)
            .putBoolean("kb.trailingSpace", prefs.trailingSpace)
            .commit()) { "Could not save the keyboard settings." }
        mutableKeyboard.value = prefs
        mutableHaptics.value = prefs.haptics
    }

    private fun readKeyboardPrefs(): KeyboardPrefs {
        val defaults = KeyboardPrefs()
        fun flag(key: String, default: Boolean) = preferences.getBoolean(key, default)
        return KeyboardPrefs(
            sound = flag("kb.sound", defaults.sound),
            haptics = flag("haptics", defaults.haptics),
            hapticStrength = enumOr(preferences.getString("kb.hapticStrength", null), defaults.hapticStrength),
            popups = flag("kb.popups", defaults.popups),
            autoCap = flag("kb.autoCap", defaults.autoCap),
            doubleSpace = flag("kb.doubleSpace", defaults.doubleSpace),
            capsLock = flag("kb.capsLock", defaults.capsLock),
            trackpad = flag("kb.trackpad", defaults.trackpad),
            numberHints = flag("kb.numberHints", defaults.numberHints),
            theme = enumOr(preferences.getString("kb.theme", null), defaults.theme),
            micMode = enumOr(preferences.getString("kb.micMode", null), defaults.micMode),
            autoStart = flag("kb.autoStart", defaults.autoStart),
            warmMinutes = preferences.getInt("kb.warmMinutes", defaults.warmMinutes).coerceIn(0, 60),
            trailingSpace = flag("kb.trailingSpace", defaults.trailingSpace),
        )
    }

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
        if (serverController.state.value.running) {
            serverController.updateRule(rule)
        }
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
        serverController.stop()
        mutableClients.value = host.pairedClients()
    }

    override fun startServing() = serverController.start(mutableRule.value)
    override fun stopServing() = serverController.stop()

    private val dataDir get() = File(context.filesDir, "hushpen")
    private val historyStore by lazy { History(dataDir.absolutePath) }
    private val mutablePresets = MutableStateFlow(builtInPresets())
    val presets: StateFlow<List<CleanupPreset>> = mutablePresets
    private val mutableOnline = MutableStateFlow(OnlinePrefs())
    val online: StateFlow<OnlinePrefs> = mutableOnline

    private fun builtInPresets() = DictationPrefs.Profiles.map { CleanupPreset(it, it.replaceFirstChar(Char::uppercase), "", true) }

    suspend fun saveHistory(raw: String, text: String, spokenMs: Long, tookMs: Long) = withContext(Dispatchers.IO) {
        if (text.isBlank()) return@withContext
        historyStore.save(NewHistoryEntry(System.currentTimeMillis(), spokenMs.coerceAtLeast(0).toULong(), tookMs.coerceAtLeast(0).toULong(), raw, text, mutableSelected.value, language().orEmpty(), if (mutableCleanup.value) "used" else "off"))
        Unit
    }

    suspend fun history(query: String, limit: Int, offset: Int): List<HistoryItem> = withContext(Dispatchers.IO) {
        historyStore.page(query, null, (limit + offset).coerceAtLeast(1).toUInt()).entries.drop(offset).map {
            HistoryItem(it.id, it.text, it.rawText, it.createdMs, it.spokenMs.toLong(), it.modelId.ifEmpty { null })
        }
    }

    suspend fun deleteHistory(ids: List<String>) = withContext(Dispatchers.IO) { ids.forEach(historyStore::delete) }

    suspend fun clearHistory() = withContext(Dispatchers.IO) { historyStore.clear() }

    suspend fun exportHistory(format: String): File = withContext(Dispatchers.IO) {
        val folder = File(context.cacheDir, "export").apply { mkdirs() }
        File(folder, "hushpen-history.$format").apply {
            writeText(history("", 100_000, 0).joinToString("\n\n") { it.text })
        }
    }

    suspend fun historyStats(sinceMs: Long): HistoryStats = withContext(Dispatchers.IO) {
        val rows = historyStore.activity(sinceMs)
        HistoryStats(rows.sumOf { it.words.toLong() }, rows.size.toLong(), rows.sumOf { it.spokenMs.toLong() })
    }

    suspend fun lastText(): String? = history("", 1, 0).firstOrNull()?.text

    suspend fun rewrite(text: String, instruction: String): String = text

    suspend fun savePreset(preset: CleanupPreset) {
        mutablePresets.value = mutablePresets.value.filterNot { it.id == preset.id } + preset
    }

    suspend fun deletePreset(id: String) {
        mutablePresets.value = mutablePresets.value.filterNot { it.id == id && !it.builtIn }
    }

    suspend fun selectPreset(id: String) = setDictationPrefs(mutableDictation.value.copy(profile = id))

    suspend fun setOnline(prefs: OnlinePrefs) {
        mutableOnline.value = prefs
    }

    suspend fun transcribeFile(uri: android.net.Uri, modelId: String?): String = error("File transcription is not available yet.")

    suspend fun storage(): StorageUsage = StorageUsage(0, 0, 0, 0, 0)

    suspend fun storageItems(): List<StorageItem> = emptyList()

    suspend fun deleteStorage(ids: List<String>) {}

    suspend fun speak(text: String): Unit = error("Read aloud is not available yet.")

    fun stopSpeaking() {}

    private fun readRule(): HostUnloadRule = when (preferences.getString("unloadRule", "keep")) {
        "idle" -> HostUnloadRule.AfterIdle(preferences.getInt("idleMinutes", 30).toUInt())
        "memory" -> HostUnloadRule.WhenMemoryLow
        "foreground" -> HostUnloadRule.WhileServerModeOpen
        else -> HostUnloadRule.KeepLoaded
    }
}
