import Foundation
import OSLog
import UIKit

// A queued native transfer blocks its caller. Keep Swift's cooperative threads free for dictation.
func phoneTransfer(_ work: @escaping @Sendable () throws -> Bool) async throws -> Bool {
    try await withCheckedThrowingContinuation { continuation in
        DispatchQueue.global(qos: .utility).async {
            continuation.resume(with: Result { try work() })
        }
    }
}

struct PhoneSnapshot: Sendable {
    let models: [Model]
    let selectedModel: String
    let selectedCleanupModel: String
    let cleanupEnabled: Bool
    let systemAvailable: Bool
    let details: [String: ModelDetails]
    /// The names of the languages of each TinyASR pack.
    let languages: [String: [String]]
    /// The models this phone has too little memory for.
    let tooLarge: [LargeModel]
    /// Downloaded models that Hushpen no longer offers on a phone. They only take space.
    let retired: [StoredModel]
}

final class PhoneRepository: @unchecked Sendable {
    let catalog: ModelRepository
    let engine: Engine
    let system: SystemCleanup
    let localCleanup: LocalCleanup
    let nativeSystem: NativeSystemLlm
    let history: History
    /// The person's own words. The core has a `Dictionary` class, which hides Swift's here.
    let words: Dictionary
    let remote: RemoteClient
    /// The presets the core brings.
    let builtInPresets: [Preset]
    /// Edit by voice asks Apple's model also while Text Cleanup is off.
    let editNative = NativeSystemLlm(enabled: true)
    private let editSystem: SystemCleanup
    let data: URL
    /// The settings could not be read at this start. The file was kept under another name, and the defaults are in use.
    let settingsDamaged: Bool
    /// The chosen speech model is no longer offered. True at the start that moved the choice, and at each later one
    /// until a speech model is ready.
    let speechMoved: Bool
    private let settingsURL: URL
    private var settings: PhoneSettings
    private let lock = NSLock()
    private let speech = NSLock()
    private let selection = NSLock()
    // Read on the main actor without waiting for a potentially long engine operation.
    private var preparedModel: String?
    /// The recording that becomes text while the person still speaks, and the engine's job for it.
    private var live: (wav: URL, job: UInt64?)?
    var speechPrepared: Bool {
        lock.withLock { preparedModel == settings.speechModel && settings.computer?.speech == nil && settings.server?.speech == nil }
    }

    private func unloadSpeech() throws {
        lock.withLock { preparedModel = nil }
        try engine.unload()
    }

    /// `languages` are those of the phone, the preferred one first. The recommended TinyASR pack follows them.
    init(data: URL, physicalMemory: UInt64 = ProcessInfo.processInfo.physicalMemory, languages: [String] = Locale.preferredLanguages) throws {
        self.data = data
        settingsURL = data.appendingPathComponent("config/phone.json")
        var saved: PhoneSettings?
        var damaged = false
        if FileManager.default.fileExists(atPath: settingsURL.path) {
            // A locked phone does not let the app read the file. That is no damage, so the error goes on.
            let file = try Data(contentsOf: settingsURL)
            saved = try? JSONDecoder().decode(PhoneSettings.self, from: file)
            if saved == nil {
                try FileManager.default.moveItem(at: settingsURL, to: data.appendingPathComponent("config/phone-damaged-\(UUID().uuidString).json"))
                damaged = true
            }
        }
        settings = saved ?? PhoneSettings()
        settingsDamaged = damaged
        try FileManager.default.createDirectory(at: settingsURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        var privateData = data
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try privateData.setResourceValues(values)
        catalog = try ModelRepository.withMemory(data: data.path, physicalMemoryBytes: physicalMemory)
        catalog.setLanguages(languages: languages)
        let speechModel = catalog.usableSpeech(current: settings.speechModel)
        let speechReady = settings.computer?.speech != nil || settings.server?.speech != nil
            || catalog.models().contains { $0.id == speechModel && $0.status == .ready }
        let moved = speechModel != settings.speechModel
        speechMoved = moved || settings.speechRetired == true && !speechReady
        let retired: Bool? = speechMoved && !speechReady ? true : nil
        let changed = moved || settings.speechRetired != retired
        settings.speechModel = speechModel
        settings.speechRetired = retired
        let cleanupModels = catalog.models().filter { $0.kind == .cleanup }
        let savedCleanup = settings.cleanupModel
        let here = cleanupModels.filter { $0.status == .ready || $0.status == .needsVerification }
        // An older version saved its default model even when only S1-mini was downloaded.
        let kept = here.first { $0.id == savedCleanup } ?? here.first { $0.id == "s1-mini" }
        settings.cleanupModel = (kept ?? cleanupModels.first(where: \.recommended) ?? cleanupModels.first)?.id
        engine = try Engine(dataDir: data.path)
        localCleanup = try LocalCleanup(dataDir: data.path, physicalMemoryBytes: physicalMemory)
        localCleanup.setMemoryBudget(bytes: physicalMemory)
        localCleanup.setEnglish(english: Self.givesEnglish(settings.speechModel))
        if let id = settings.cleanupModel { try localCleanup.setModel(modelId: id) }
        nativeSystem = NativeSystemLlm(enabled: settings.cleanup)
        system = SystemCleanup(system: nativeSystem)
        system.setLocal(local: settings.cleanup ? localCleanup : nil)
        try Self.protectHistory(in: data)
        history = try History(dataDir: data.path)
        words = try Dictionary(dataDir: data.path)
        try Self.protectHistory(in: data)
        remote = try RemoteClient(dataDir: data.path)
        builtInPresets = cleanupProfiles().map { Preset(id: $0.key, name: $0.label, prompt: $0.prompt) }
        editSystem = SystemCleanup(system: editNative)
        // A choice that could not be saved moves again at the next start.
        if changed { try? save(settings) }
    }

    /// Dictation text is private. A dictation can finish while the phone is locked (the app keeps recording in the
    /// background), and SQLite reopens its files then, so the class is "until first unlock", not "when unlocked".
    /// New files in the folder take its class; the second call covers the database files made on first open.
    static let historyProtection = FileProtectionType.completeUntilFirstUserAuthentication

    static func protectHistory(in data: URL) throws {
        let folder = data.appendingPathComponent("history", isDirectory: true)
        let protection: [FileAttributeKey: Any] = [.protectionKey: historyProtection]
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: protection)
        try FileManager.default.setAttributes(protection, ofItemAtPath: folder.path)
        for name in ["history.db", "history.db-wal", "history.db-shm"] {
            let file = folder.appendingPathComponent(name).path
            if FileManager.default.fileExists(atPath: file) { try FileManager.default.setAttributes(protection, ofItemAtPath: file) }
        }
    }

    static func open() async throws -> PhoneRepository {
        try await Task.detached {
            let base = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            // Earlier versions made voices, and an ended app could leave the recording for one here.
            // PhoneRuntime recovers unfinished dictations once the notes store is open.
            try? FileManager.default.removeItem(at: FileManager.default.temporaryDirectory.appendingPathComponent("voice", isDirectory: true))
            let repository = try PhoneRepository(data: base.appendingPathComponent("hushpen", isDirectory: true))
            #if DEBUG
            if let source = ProcessInfo.processInfo.environment["HUSHPEN_TEST_MODEL"] {
                let target = repository.data.appendingPathComponent("models/whisper/ggml-base-q5_1.bin")
                if !FileManager.default.fileExists(atPath: target.path) {
                    let fixture = source.hasPrefix("/") ? URL(fileURLWithPath: source) : FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent(source)
                    try FileManager.default.copyItem(at: fixture, to: target)
                }
                guard try repository.catalog.verify(id: "base-q5_1") else {
                    throw MobileError.Failed(detail: "The test model failed verification.")
                }
                try repository.select(id: "base-q5_1")
            }
            if ProcessInfo.processInfo.environment["HUSHPEN_TEST_HISTORY"] == "demo" { try repository.seedDemoHistory() }
            #endif
            repository.sharePresets()
            do { try repository.shareSnippets() }
            catch { Logger(subsystem: "com.mandalsuraj.hushpen", category: "Keyboard").error("Could not refresh snippets.") }
            return repository
        }.value
    }

    /// A nil code creates a group. Pairing alone never starts sync.
    func startSync(code: String?) async throws {
        try await Task.detached { [remote] in try remote.startSync(code: code) }.value
    }

    func syncCode() async throws -> String? {
        try await Task.detached { [remote] in try remote.syncCode() }.value
    }

    func stopSync() async throws {
        try await Task.detached { [remote] in try remote.stopSync() }.value
        UserDefaults.standard.removeObject(forKey: "lastSynced")
    }

    /// Mirror only local edits to finished notes. Recordings stay in NoteStore.
    func saveNoteForSync(_ note: Note, updatedMs: Int64) async throws {
        guard note.state == .done else { return }
        let row = SyncNote(id: note.syncID, title: note.title, body: note.text,
                           createdMs: Int64(note.createdAt.timeIntervalSince1970 * 1000), updatedMs: updatedMs)
        try await Task.detached { [history] in try history.syncSaveNote(note: row) }.value
    }

    func deleteNoteForSync(id: String) async throws {
        try await Task.detached { [history] in try history.syncDeleteNote(id: id) }.value
    }

    func syncedNotes() async throws -> [SyncNote] {
        try await Task.detached { [history] in try history.syncNotes() }.value
    }

    func syncStatus() async throws -> SyncStatus {
        try await Task.detached { [remote] in try remote.syncStatus() }.value
    }

    @MainActor weak var notesModel: NotesModel?
    @MainActor weak var historyModel: HistoryModel?

    @MainActor func syncNow(id: String) async throws -> SyncStatus {
        try await notesModel?.prepareSync()
        let result = await Task.detached { [remote, history] in
            try remote.syncNow(history: history, computer: id)
        }.result
        // Earlier pages may have committed even if the last request failed.
        await historyModel?.refresh()
        try notesModel?.mergeSync()
        let status = try result.get()
        if status.phase == .synced {
            UserDefaults.standard.set(Date.now.timeIntervalSince1970, forKey: "lastSynced")
        }
        return status
    }

    /// The TinyASR packs of other languages write text that Kirinki must not touch.
    private static func givesEnglish(_ speech: String) -> Bool {
        !speech.hasPrefix("tinyasr-") || speech == "tinyasr-en"
    }

    var selectedModel: String {
        lock.withLock { settings.speechModel }
    }

    var selectedCleanupModel: String {
        lock.withLock { settings.cleanupModel ?? "" }
    }

    var choices: PhoneSettings { lock.withLock { settings } }

    func sharePresets() {
        let items = choices.presets(builtIns: builtInPresets)
        KeyboardSetting.defaults?.set(items.map { ["id": $0.id, "name": $0.name] }, forKey: KeyboardSetting.presetsKey)
    }

    func shareSnippets(root: URL? = KeyboardStatus.groupRoot) throws {
        let snippets = try words.list().compactMap { entry -> KeyboardSnippet? in
            guard let trigger = entry.heardAs else { return nil }
            let parts = trigger.split(maxSplits: 1, whereSeparator: \.isWhitespace)
            guard parts.count == 2, parts[0].lowercased() == "snippet" else { return nil }
            return KeyboardSnippet(id: entry.id, name: String(parts[1]), text: entry.phrase)
        }
        try KeyboardSnippet.save(snippets, root: root)
    }

    /// Changes the saved choices. Nothing changes when `body` or the save throws.
    func change(_ body: (inout PhoneSettings) throws -> Void) throws {
        try lock.withLock {
            var next = settings
            try body(&next)
            try save(next)
        }
    }

    /// A paired computer or a server turns speech into text, so the phone needs no speech model.
    var speechElsewhere: Bool {
        let chosen = choices
        return chosen.computer?.speech != nil || chosen.server?.speech != nil
    }

    /// Whether a dictation can become text. It looks at sizes and saved checks only, so it can run just before a recording.
    var speechReady: Bool { speechElsewhere || speechHere }

    /// Whether the phone itself has the speech model.
    private var speechHere: Bool { catalog.models().contains { $0.id == selectedModel && $0.status == .ready } }

    /// Turns a recording into text where the person chose: on a paired computer, on their server, or here.
    private func heard(_ wav: URL, keepLoaded: Bool) throws -> Transcript {
        let chosen = choices
        // A computer is asked for a model by name, also on a phone that has none itself.
        let model = !chosen.speechModel.isEmpty ? chosen.speechModel
            : catalog.models().first { $0.kind == .speech && $0.recommended }?.id ?? ""
        let prompt = words.prompt(modelId: model)
        if let computer = chosen.computer?.speech {
            return try remote.transcribe(id: computer, wavPath: wav.path, modelId: model, language: nil, prompt: prompt)
        }
        if let server = chosen.server, let name = server.speech {
            let endpoint = OnlineEndpoint(baseUrl: server.url, apiKey: server.key, model: name)
            return try onlineTranscribe(endpoint: endpoint, wavPath: wav.path, language: nil, prompt: prompt)
        }
        return try speech.withLock {
            defer {
                if !keepLoaded {
                    do { try unloadSpeech() }
                    catch { Logger(subsystem: "com.mandalsuraj.hushpen", category: "Dictation").error("Speech model could not unload: \(error.localizedDescription, privacy: .public)") }
                }
            }
            try Task.checkCancellation()
            if let text = try finishLive(wav) { return text }
            try engine.load(modelId: model)
            try Task.checkCancellation()
            return try engine.transcribeWith(wavPath: wav.path, language: nil, prompt: prompt)
        }
    }

    /// The text where the edit of `text` by the spoken `instruction` is. It asks the phone first, then the paired
    /// computer, then the person's own server, and only those that are turned on.
    func rewrite(_ text: String, instruction: String) async throws -> String {
        try await Task.detached { [self] in
            let chosen = choices
            let edits = !["s1-mini", "kirinki-edit-14m"].contains(selectedCleanupModel) && localCleanup.ready()
            editSystem.setLocal(local: edits ? localCleanup : nil)
            var done = try editSystem.rewrite(text: text, instruction: instruction)
            if done.outcome != "used", let computer = chosen.computer?.cleanup {
                done = (try? remote.rewrite(id: computer, text: text, instruction: instruction)) ?? done
            }
            if done.outcome != "used", let server = chosen.server, let name = server.cleanup {
                let endpoint = OnlineEndpoint(baseUrl: server.url, apiKey: server.key, model: name)
                done = try onlineRewrite(endpoint: endpoint, text: text, instruction: instruction)
            }
            switch done.outcome {
            case "used": return words.apply(text: done.text)
            case "guard_rejected": throw MobileError.Failed(detail: "The edit changed too much, so the text was kept.")
            case "timeout": throw MobileError.Failed(detail: "The edit took too long.")
            case "error": throw MobileError.Failed(detail: "The edit failed.")
            default: throw MobileError.Failed(detail: "No model here can edit text. Download one in Models, or pick a computer or a server.")
            }
        }.value
    }

    func snapshot() async -> PhoneSnapshot {
        await Task.detached { [self] in
            let models = catalog.models()
            return PhoneSnapshot(
                models: models, selectedModel: selectedModel,
                selectedCleanupModel: selectedCleanupModel,
                cleanupEnabled: nativeSystem.enabled, systemAvailable: system.available(),
                details: Swift.Dictionary(uniqueKeysWithValues: models.compactMap { model in // The core has a Dictionary too.
                    catalog.details(id: model.id).map { (model.id, $0) }
                }),
                languages: Swift.Dictionary(uniqueKeysWithValues: models.filter(\.isPack).compactMap { model in
                    catalog.facts(id: model.id).map { (model.id, $0.languages.map(\.name)) }
                }),
                tooLarge: catalog.tooLarge(),
                retired: catalog.stored().filter(\.retired)
            )
        }.value
    }

    /// False when the person stopped it.
    func download(id: String, progress: DownloadProgress?) async throws -> Bool {
        let before = choices
        return try await phoneTransfer { [self] in
            guard try catalog.download(id: id, progress: progress) else { return false }
            return try selection.withLock {
                let models = catalog.models()
                if before.speechModel == selectedModel, models.contains(where: { $0.id == id && $0.kind == .speech }) {
                    let next = try catalog.selectionAfterDownload(current: selectedModel, downloaded: id)
                    if next != selectedModel { try select(id: next) }
                } else if before.cleanupModel == choices.cleanupModel,
                          models.contains(where: { $0.id == id && $0.kind == .cleanup }),
                          !models.contains(where: { $0.id == selectedCleanupModel && $0.id != id && $0.status == .ready }) {
                    try select(id: id)
                }
                return true
            }
        }
    }

    /// Removes a downloaded model. One in use goes too: the page says so before.
    func delete(id: String) async throws {
        try await Task.detached { [self] in
            if id == selectedModel { try speech.withLock { try unloadSpeech() } }
            if id == selectedCleanupModel { localCleanup.unload() }
            try catalog.delete(id: id)
        }.value
    }

    func verify(id: String) async throws -> Bool {
        try await Task.detached { [self] in try catalog.verify(id: id) }.value
    }

    func selectModel(id: String) async throws {
        try await Task.detached { [self] in try selection.withLock { try select(id: id) } }.value
    }

    private func select(id: String) throws {
        guard let model = catalog.models().first(where: { $0.id == id }) else {
            throw MobileError.InvalidInput(detail: "This model is not available for this device.")
        }
        _ = try catalog.modelPath(id: id)
        if model.kind == .cleanup {
            try lock.withLock {
                let previous = settings.cleanupModel
                try localCleanup.setModel(modelId: id)
                do {
                    var next = settings
                    next.cleanupModel = id
                    try save(next)
                } catch {
                    if let previous { try localCleanup.setModel(modelId: previous) }
                    throw error
                }
            }
            return
        }
        guard model.kind == .speech else {
            throw MobileError.InvalidInput(detail: "Choose a downloaded speech or cleanup model.")
        }
        try speech.withLock {
            try unloadSpeech()
            try lock.withLock {
                var next = settings
                next.speechModel = id
                try save(next)
            }
            localCleanup.setEnglish(english: Self.givesEnglish(id))
        }
    }

    /// Loads the speech model while the person still speaks, so the text comes sooner. `transcribe` waits for this and
    /// then loads again: free when it worked, and the place that reports the error when it did not.
    /// It also starts on the text of `wav`, which is still being recorded, so little is left to do at the end.
    func prepareSpeech(for wav: URL?) async {
        guard !speechElsewhere else { return }
        // The app can go to the background more than once during a dictation.
        lock.withLock { if live?.wav != wav { live = wav.map { ($0, nil) } } }
        await Task.detached { [self] in
            speech.withLock {
                // The dictation ended before its turn came, or its text is on the way already.
                if let wav, lock.withLock({ live?.wav != wav || live?.job != nil }) { return }
                let id = selectedModel
                lock.withLock { preparedModel = nil }
                do {
                    try engine.load(modelId: id)
                    lock.withLock { preparedModel = id }
                    guard let wav else { return }
                    let prompt = words.prompt(modelId: id)
                    try lock.withLock {
                        guard live?.wav == wav else { return }
                        live?.job = try engine.startLive(wavPath: wav.path, language: nil, prompt: prompt, partial: Unshown())
                    }
                }
                catch { Logger(subsystem: "com.mandalsuraj.hushpen", category: "Dictation").error("Speech model did not load early: \(error.localizedDescription, privacy: .public)") }
            }
        }.value
    }

    /// The keyboard shows no text before the end.
    private final class Unshown: LivePartial { func text(text: String) {} }

    /// The rest of a text that was started while the person spoke. Nil when there is none, or when it failed early
    /// enough to read the whole recording again.
    private func finishLive(_ wav: URL) throws -> Transcript? {
        guard let job = lock.withLock({ live?.wav == wav ? live?.job : nil }) else { return nil }
        defer { lock.withLock { if live?.wav == wav { live = nil } } }
        let start = ContinuousClock.now
        do { return try engine.finishLive(job: job) } catch {
            try Task.checkCancellation()
            guard ContinuousClock.now - start < .seconds(20) else { throw error }
            Logger(subsystem: "com.mandalsuraj.hushpen", category: "Dictation").error("The text starts again: \(error.localizedDescription, privacy: .public)")
            return nil
        }
    }

    /// Stops the work on a dictation that ended.
    func cancelSpeech() {
        lock.withLock {
            live = nil
            engine.cancel()
        }
    }

    /// One part of a longer recording. The model stays loaded for the next one, until `releaseSpeech`.
    func text(of part: Note.Part, in recording: URL, clean: Bool) async throws -> String {
        let transcript = try await Task.detached { [self] () throws -> Transcript? in
            let wav = FileManager.default.temporaryDirectory.appendingPathComponent("part-\(UUID().uuidString).wav")
            defer { try? FileManager.default.removeItem(at: wav) }
            guard try Recording.cut(recording, part, to: wav) else { return nil }
            return try heard(wav, keepLoaded: true)
        }.value
        guard let transcript else { return "" }
        let raw = transcript.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return raw }
        guard clean else { return words.apply(text: raw) }
        return (try? await cleanup(text: raw, language: transcript.language).text) ?? raw
    }

    /// Frees a model that was loaded early for a dictation that ended without text.
    func releaseSpeech() {
        Task.detached { [self] in speech.withLock { try? unloadSpeech() } }
    }

    func transcribe(wav: URL) async throws -> Transcript {
        try Task.checkCancellation()
        let task = Task.detached { [self] in try heard(wav, keepLoaded: false) }
        return try await withTaskCancellationHandler {
            try await task.value
        } onCancel: { [engine, remote] in
            task.cancel()
            engine.cancel()
            remote.cancel()
        }
    }

    /// Rules, then the chosen preset on the paired computer, the person's server or the phone, then their words.
    /// A computer or server that fails leaves the text of the rules.
    func cleanup(text: String, keyboard: Bool = false, language: String = "") async throws -> CleanupResult {
        try await Task.detached { [self] in
            if let snippet = words.snippet(text: text) {
                return CleanupResult(text: snippet, outcome: "off")
            }
            var chosen = choices
            if keyboard, let id = KeyboardSetting.defaults?.string(forKey: KeyboardSetting.presetKey),
               chosen.presets(builtIns: builtInPresets).contains(where: { $0.id == id }) {
                chosen.preset = id
            }
            let plan = chosen.plan(builtIns: builtInPresets)
            let options = CleanupOptions(rules: true, spokenPunctuation: true, profile: plan.profile, language: language)
            func rules(_ outcome: String? = nil) throws -> CleanupResult {
                var result = try cleanTextPrompted(raw: text, system: nil, options: options, prompt: "")
                if let outcome { result.outcome = outcome }
                return result
            }
            var result: CleanupResult
            if !nativeSystem.enabled {
                result = try rules()
            } else if let computer = chosen.computer?.cleanup {
                result = try (try? remote.cleanup(id: computer, raw: text, options: options, prompt: plan.prompt)) ?? rules("error")
            } else if let server = chosen.server, let name = server.cleanup {
                let endpoint = OnlineEndpoint(baseUrl: server.url, apiKey: server.key, model: name)
                let keep = try words.cleanupWords()
                result = try (try? onlineCleanup(endpoint: endpoint, raw: text, options: options, prompt: plan.prompt, keep: keep)) ?? rules("error")
            } else {
                result = try cleanTextPrompted(raw: text, system: system, options: options, prompt: plan.prompt)
            }
            result.text = words.apply(text: result.text)
            return result
        }.value
    }

    /// The words of a dictation without a model.
    func ruleText(_ text: String) -> String {
        let options = CleanupOptions(rules: true, spokenPunctuation: true, profile: "general")
        return words.apply(text: (try? cleanTextWith(raw: text, system: nil, options: options).text) ?? text)
    }

    /// Whether something here can clean up selected text: a model on the phone, the paired computer or the server.
    var canClean: Bool {
        choices.computer?.cleanup != nil || choices.server?.cleanup != nil || localCleanup.ready() || editNative.available()
    }

    /// Cleans up text the person selected, also while Text Cleanup is off. Typed words like "period" stay words. Text
    /// that no model cleaned is an error, so the person never takes a small correction for the whole.
    func clean(selection: String) async throws -> String {
        try await withTaskCancellationHandler {
            try await Task.detached { [self] in
                var chosen = choices
                if let id = KeyboardSetting.defaults?.string(forKey: KeyboardSetting.presetKey),
                   chosen.presets(builtIns: builtInPresets).contains(where: { $0.id == id }) {
                    chosen.preset = id
                }
                let plan = chosen.plan(builtIns: builtInPresets)
                let options = CleanupOptions(rules: true, spokenPunctuation: false, profile: plan.profile, selectedText: true)
                let done: CleanupResult
                if let computer = chosen.computer?.cleanup {
                    done = try remote.cleanup(id: computer, raw: selection, options: options, prompt: plan.prompt)
                } else if let server = chosen.server, let name = server.cleanup {
                    let endpoint = OnlineEndpoint(baseUrl: server.url, apiKey: server.key, model: name)
                    done = try onlineCleanup(endpoint: endpoint, raw: selection, options: options, prompt: plan.prompt, keep: words.cleanupWords())
                } else {
                    editSystem.setLocal(local: localCleanup)
                    done = try cleanTextPrompted(raw: selection, system: editSystem, options: options, prompt: plan.prompt)
                }
                switch done.outcome {
                case "used": return words.apply(text: done.text)
                // The same text back means that there was nothing to clean up.
                case "off": return selection
                case "guard_rejected": throw MobileError.Failed(detail: "The cleanup changed too much, so your text was kept.")
                case "timeout": throw MobileError.Failed(detail: "The cleanup took too long, so your text was kept.")
                case "unavailable" where chosen.computer?.cleanup != nil: throw MobileError.Failed(detail: "Your computer did not answer, so your text was kept.")
                case "unavailable" where chosen.server?.cleanup != nil: throw MobileError.Failed(detail: "Your server did not answer, so your text was kept.")
                case "unavailable" where !editNative.available() && localCleanup.otherLanguage(text: selection): throw MobileError.Failed(detail: "This cleanup model reads English only, so your text was kept.")
                case "unavailable": throw MobileError.Failed(detail: "The cleanup model had too little memory. Close other apps and try again.")
                default: throw MobileError.Failed(detail: "The cleanup failed, so your text was kept.")
                }
            }.value
        } onCancel: { [localCleanup, remote] in
            localCleanup.cancel()
            remote.cancelCleanup()
            cancelOnlineCleanup()
        }
    }

    func setCleanup(_ enabled: Bool) throws {
        try lock.withLock {
            var next = settings
            next.cleanup = enabled
            try save(next)
            nativeSystem.enabled = enabled
            system.setLocal(local: enabled ? localCleanup : nil)
            if !enabled { localCleanup.unload() }
        }
    }

    private func save(_ next: PhoneSettings) throws {
        try JSONEncoder().encode(next).write(to: settingsURL, options: [.atomic, .completeFileProtection])
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: settingsURL.path)
        settings = next
    }
}

/// The core's words as a plain sentence, without the code that some of them start with.
func phoneError(_ error: Error) -> String {
    switch error {
    case let MobileError.InvalidInput(detail), let MobileError.Failed(detail):
        let words = detail.replacing(#/^[A-Z_]+: /#, with: "")
        return words.prefix(1).uppercased() + words.dropFirst() + (words.last.map(".!?".contains) == true ? "" : ".")
    default: return error.localizedDescription
    }
}

#if DEBUG
extension PhoneRepository {
    /// Screenshot and test data: a streak of days with a few dictations each. Runs once on an empty history.
    func seedDemoHistory(now: Date = Date()) throws {
        guard try history.page(query: "", after: nil, limit: 1).entries.isEmpty else { return }
        let texts = [
            "Running about ten minutes late. Start without me and keep me a seat by the window.",
            "Remind me to call the dentist on Monday morning and ask about the invoice.",
            "Hi Priya, thanks for the notes. I read them on the train and the second section needs a clearer example before we send it to the team. Can you add the numbers from last week and a short line on what changed? I would also move the risks to the top, because that is what Ravi will read first. Let me know when it is ready and I will look tonight.",
            "Pick up oat milk, lemons and the parcel from the locker.",
            "Meeting notes. We agreed to ship the beta on the third of June. Ravi owns the release checklist.",
        ]
        let calendar = Calendar.current
        for day in 0..<11 {
            for slot in 0..<(day == 0 ? 3 : 2) {
                let text = texts[(day + slot * 2) % texts.count]
                let at = (calendar.date(byAdding: .day, value: -day, to: now) ?? now).addingTimeInterval(-Double(slot) * 5_400 - 600)
                let words = text.split(separator: " ").count
                _ = try history.save(entry: NewHistoryEntry(
                    createdMs: Int64(at.timeIntervalSince1970 * 1000), spokenMs: UInt64(words) * 400 + 1_000,
                    tookMs: UInt64(900 + words * 40), rawText: text.lowercased(), text: text,
                    modelId: "parakeet-v3-q4_k", language: "en", cleanup: "used"
                ))
            }
        }
    }
}
#endif
