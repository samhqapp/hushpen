import AVFoundation
import Observation
import OSLog
import SwiftUI

private let logger = Logger(subsystem: "com.mandalsuraj.hushpen", category: "ReadAloud")

/// One for the app, so a download goes on while the page is closed.
@Observable @MainActor
final class ReadAloudModel {
    static let shared = ReadAloudModel()
    /// The model that can speak in a cloned voice.
    nonisolated static let cloningModel = "neutts-mini-1-q8_0"
    static let voiceKey = "readAloud.voice"
    static let speedKey = "readAloud.speed"
    private static let modelKey = "readAloud.model"
    static let dictatingNotice = "A dictation is recording. Finish it first."
    /// The core refuses a longer text.
    private static let textBytes = 20_000

    private(set) var models: [VoiceModel] = []
    private(set) var voices: [VoiceChoice] = []
    /// The optional parts of the model that speaks in cloned voices.
    private(set) var extras: [VoiceModel] = []
    /// What a voice cannot be cloned without yet.
    private(set) var missing: [VoiceModel] = []
    private(set) var cloned: [ClonedVoice] = []
    /// The languages of a cloned voice.
    private(set) var languages: [VoiceChoice] = []
    private(set) var hasToken = false
    /// The downloads that need a Hugging Face token now.
    var asking: TokenRequest?
    private(set) var downloading: String?
    @ObservationIgnored private var batch: UUID?
    private(set) var progress: UInt64 = 0
    private(set) var total: UInt64 = 0
    private(set) var verifying = false
    private(set) var speaking = false
    /// The voice that speaks, or spoke last.
    private(set) var speakingVoice = ""
    /// False while the voice still loads.
    private(set) var heard = false
    private(set) var notice = ""
    /// About the cloned voices. It shows beside them.
    private(set) var voiceNotice = ""
    private var chosen: String
    private var speaker: Speaker?
    private var output: SpeechOutput?
    private var reading: Task<Void, Never>?
    private var onPage = false
    /// Starts once the sheet that asked for the token is gone.
    private var waiting: [VoiceModel] = []
    private let data: URL?
    private let tokens: TokenStore
    private let settings: UserDefaults

    /// Tests bring their own places. The app keeps its data in the folder of PhoneRepository.
    init(data: URL? = nil, tokens: TokenStore = TokenStore(), settings: UserDefaults = .standard) {
        self.data = data
        self.tokens = tokens
        self.settings = settings
        chosen = settings.string(forKey: Self.modelKey) ?? ""
    }

    var current: VoiceModel? { Self.current(of: models, chosen: chosen) }
    var ready: Bool { current?.ready == true }
    var dictating: Bool { (try? FlowSessionStore().current())?.state == .recording }
    /// The dictionary that a Japanese voice needs, while it is not there.
    var missingJapanese: VoiceModel? { extras.first { $0.id == "neutts-japanese" && !$0.ready } }

    /// The one the person chose, else the first downloaded one.
    nonisolated static func current(of models: [VoiceModel], chosen: String) -> VoiceModel? {
        models.first { $0.id == chosen } ?? models.first { $0.ready } ?? models.first
    }

    func open() async {
        onPage = true
        await start()
    }

    private func start() async {
        hasToken = tokens.read() != nil
        do {
            if speaker == nil {
                let folder = try folder()
                speaker = try await Task.detached {
                    try Speaker.withMemory(dataDir: folder.path, physicalMemoryBytes: ProcessInfo.processInfo.physicalMemory)
                }.value
            }
            await refresh()
        } catch { fail("The voice models could not be read. Close this page and open it again.", error) }
    }

    /// Stops the voice and frees its memory.
    func close() {
        onPage = false
        stop()
        guard !speaking else { return }
        let before = reading
        reading = Task {
            await before?.value
            await unload()
        }
    }

    func choose(_ id: String) async {
        keep(chosen: id)
        await refresh()
    }

    /// Downloads one after the other, and stops at the first one that fails or is canceled.
    func download(_ entries: [VoiceModel]) async {
        guard let speaker, downloading == nil else { return }
        let generation = speaker.downloadGeneration()
        await download(entries, transfer: { id, token, callback in
            try await Task.detached {
                try speaker.downloadInBatch(generation: generation, id: id, accessToken: token, progress: callback)
            }.value
        }, refresh: { await self.refresh() })
    }

    func download(_ entries: [VoiceModel], transfer: @MainActor (String, String?, VoiceProgress) async throws -> Bool,
                  refresh: @MainActor () async -> Void) async {
        let request = UUID()
        batch = request
        defer { batch = nil; downloading = nil; verifying = false }
        notice = ""
        // Read once: a phone that locks during the first download gives no token to the next.
        let saved = tokens.read()
        for (index, entry) in entries.enumerated() {
            guard batch == request, !Task.isCancelled else { return }
            let id = entry.id, rest = Array(entries[index...])
            let token = entry.gated ? saved : nil
            if entry.gated && token == nil {
                hasToken = false
                asking = TokenRequest(entries: rest, reason: "")
                return
            }
            downloading = id
            progress = 0
            total = 0
            verifying = false
            let callback = VoiceProgress { [weak self] done, total, verifying in
                Task { @MainActor in
                    guard let self, self.batch == request, self.downloading == id else { return }
                    self.verifying = verifying
                    guard !verifying else { return }
                    self.progress = done
                    self.total = total
                }
            }
            var done = false
            do {
                done = try await transfer(id, token, callback)
                // Who downloads a model wants to hear it.
                if batch == request, done, models.contains(where: { $0.id == id }) { keep(chosen: id) }
            } catch {
                guard batch == request else { await refresh(); return }
                let problem = "\(error)"
                if problem.contains("MODEL_ACCESS_NEEDED") {
                    asking = TokenRequest(entries: rest, reason: phoneError(error))
                } else {
                    fail(problem.contains("MODEL_NO_SPACE") ? "There is not enough free space for the voice model." : "The voice model could not be downloaded. Check the internet connection and try again.", error)
                }
            }
            await refresh()
            guard batch == request, done else { return }
        }
    }

    func cancelDownload() {
        guard batch != nil else { return }
        batch = nil
        speaker?.cancelDownload()
    }

    /// Keeps a new token, or goes on with the saved one when `token` is empty.
    func answer(_ request: TokenRequest, token: String) throws {
        if !token.isEmpty { try tokens.save(token) }
        hasToken = tokens.read() != nil
        waiting = request.entries
        asking = nil
    }

    func resume() async {
        let next = waiting
        waiting = []
        if !next.isEmpty { await download(next) }
    }

    func removeToken() {
        tokens.delete()
        hasToken = tokens.read() != nil
        notice = hasToken ? "The token could not be removed. Try again." : ""
    }

    func delete(_ id: String) async {
        guard let speaker else { return }
        await silence()
        notice = ""
        do {
            try await Task.detached { try speaker.delete(id: id) }.value
            if chosen == id { keep(chosen: "") }
        } catch { fail("The voice model could not be deleted. Try again.", error) }
        await refresh()
    }

    private func keep(chosen id: String) {
        chosen = id
        settings.set(id, forKey: Self.modelKey)
    }

    // MARK: Cloned voices

    /// Reads a take or an audio file into a clip that a voice can be made from.
    func makeClip(from source: URL, to clip: URL) async throws -> VoiceClip {
        let speaker = try core()
        return try await Task.detached { try speaker.makeClip(sourcePath: source.path, clipPath: clip.path) }.value
    }

    /// Makes a voice and chooses it.
    func makeVoice(name: String, words: String, language: String, clip: URL) async throws -> NewVoice {
        let speaker = try core()
        await silence()
        let made = try await Task.detached { try speaker.makeVoice(name: name, transcript: words, language: language, clipPath: clip.path) }.value
        settings.set(made.voice.id, forKey: Self.voiceKey)
        await refresh()
        return made
    }

    /// False when the voice kept its old name. `voiceNotice` says why.
    func rename(_ id: String, _ name: String) async -> Bool {
        await changeVoices { _ = try $0.renameVoice(id: id, name: name) }
    }

    func deleteVoice(_ id: String) async {
        await silence()
        _ = await changeVoices { try $0.deleteVoice(id: id) }
    }

    private func changeVoices(_ change: @escaping @Sendable (Speaker) throws -> Void) async -> Bool {
        guard let speaker else { return false }
        voiceNotice = ""
        do { try await Task.detached { try change(speaker) }.value }
        catch { voiceNotice = phoneError(error) }
        await refresh()
        return voiceNotice.isEmpty
    }

    private func core() throws -> Speaker {
        guard let speaker else { throw MobileError.Failed(detail: "The voice models could not be read. Close this page and open it again.") }
        return speaker
    }

    /// Says a sentence in the language of the voice.
    func preview(_ voice: ClonedVoice, speed: Double) async {
        await silence()
        let code = languages.first { $0.name == voice.language }?.id ?? ""
        speak(Self.samples[code] ?? Self.samples["en"]!, voice: voice.id, speed: speed)
    }

    /// "Hello. This is how I sound when I read to you."
    static let samples = [
        "en": "Hello. This is how I sound when I read to you.",
        "fr": "Bonjour. Voici ma voix quand je vous lis un texte.",
        "de": "Hallo. So klinge ich, wenn ich dir etwas vorlese.",
        "es": "Hola. As\u{ED} sueno cuando te leo un texto.",
        "pt": "Ol\u{E1}. \u{C9} assim que soa a minha voz quando leio para voc\u{EA}.",
        "it": "Ciao. Ecco come suona la mia voce quando ti leggo un testo.",
        "ko": "안녕하세요. 글을 읽어 드릴 때 제 목소리는 이렇습니다.",
        "zh": "你好。我为你朗读时，声音就是这样的。",
        "ja": "こんにちは。文章を読むときの声はこんな感じです。",
    ]

    // MARK: Speech

    func speak(_ text: String, voice: String, speed: Double) {
        guard let speaker, let id = current?.id, ready, !speaking else { return }
        guard !dictating else {
            notice = Self.dictatingNotice
            return
        }
        if let missingJapanese, let japanese = languages.first(where: { $0.id == "ja" })?.name, cloned.contains(where: { $0.id == voice && $0.language == japanese }) {
            notice = "This voice needs \(missingJapanese.name). Download it under Optional Parts."
            return
        }
        guard text.utf8.count <= Self.textBytes else {
            notice = "This text is too long. Read Aloud takes up to \(Self.textBytes.formatted()) characters at a time."
            return
        }
        notice = ""
        heard = false
        speaking = true
        speakingVoice = voice
        let output = SpeechOutput { [weak self] in Task { @MainActor in self?.heard = true } }
        self.output = output
        let before = reading
        reading = Task {
            await before?.value
            do {
                try await Task.detached {
                    defer { output.close() }
                    try output.open()
                    try speaker.speak(modelId: id, text: text, voice: voice.isEmpty ? nil : voice, speed: Float(speed), sink: output)
                    try output.finish()
                }.value
            } catch { fail("The text could not be read aloud. Try again.", error) }
            self.output = nil
            speaking = false
            if !onPage { await unload() }
        }
    }

    func stop() {
        output?.stop()
        speaker?.stop()
    }

    /// Stops, and waits until the voice and the sound are free.
    func silence() async {
        stop()
        await reading?.value
    }

    private func unload() async {
        guard let speaker else { return }
        await Task.detached { speaker.unload() }.value
    }

    private func refresh() async {
        guard let speaker else { return }
        let chosen = self.chosen
        let found = await Task.detached {
            let models = speaker.models()
            return (
                models: models, voices: ReadAloudModel.current(of: models, chosen: chosen).map { speaker.voices(modelId: $0.id) } ?? [],
                extras: speaker.extras(modelId: ReadAloudModel.cloningModel), missing: speaker.missingForCloning(),
                cloned: speaker.clonedVoices(), languages: speaker.voiceLanguages()
            )
        }.value
        // Another model was chosen meanwhile, and its own refresh follows.
        guard chosen == self.chosen else { return }
        models = found.models
        voices = found.voices
        extras = found.extras
        missing = found.missing
        cloned = found.cloned
        languages = found.languages
        await shareVoices()
    }

    // MARK: Voices for other apps

    /// The model whose voices iOS can use. NeuTTS needs too much memory for the extension that speaks.
    nonisolated static let systemModel = "phonon-31m-en-q8"
    /// The voices that iOS has from Hushpen.
    private(set) var systemVoices = 0

    /// Someone who downloaded the voices before iOS could use them does not have to open Read Aloud first.
    func shareVoicesOnce() async {
        guard SystemVoices.read(SystemVoices.root) == nil,
              let stored = try? folder().appendingPathComponent("models/tts/\(Self.systemModel)"), FileManager.default.fileExists(atPath: stored.path) else { return }
        await start()
    }

    /// Keeps what iOS can use the same as what is downloaded and chosen here.
    func shareVoices() async {
        // A test with its own folder must not take away the voices of the app on this phone.
        guard data == nil, let speaker, let root = SystemVoices.root, let data = try? folder() else { return }
        let chosen = settings.string(forKey: Self.voiceKey) ?? "", speed = settings.object(forKey: Self.speedKey) as? Double ?? 1
        let entry = models.first { $0.id == Self.systemModel && $0.ready }
        do {
            systemVoices = try await Task.detached {
                let value = entry.map { SystemVoices(model: $0.id, bytes: Int64($0.bytes), voices: speaker.voices(modelId: $0.id).map(SystemVoice.init), chosen: chosen, speed: speed) }
                let source = value.map { data.appendingPathComponent("models/tts/\($0.model)", isDirectory: true) }
                if try SystemVoices.update(value, source: source, root: root) { AVSpeechSynthesisProviderVoice.updateSpeechVoices() }
                return value?.voices.count ?? 0
            }.value
        } catch {
            systemVoices = 0
            logger.error("The voices could not be shared with iOS: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func folder() throws -> URL {
        try data ?? FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            .appendingPathComponent("hushpen", isDirectory: true)
    }

    private func fail(_ message: String, _ error: Error) {
        notice = message
        logger.error("\(message, privacy: .public) \(phoneError(error), privacy: .public)")
    }
}

extension SystemVoice {
    /// The core names a voice `Alba (British, female)`. iOS shows the language itself.
    init(_ voice: VoiceChoice) {
        let parts = voice.name.split(separator: " (", maxSplits: 1)
        self.init(id: voice.id, name: parts.first.map(String.init) ?? voice.name, language: voice.language, female: parts.last?.contains("female") == true)
    }
}

final class VoiceProgress: DownloadProgress, Sendable {
    private let changed: @Sendable (UInt64, UInt64, Bool) -> Void
    init(changed: @escaping @Sendable (UInt64, UInt64, Bool) -> Void) { self.changed = changed }
    func bytes(done: UInt64, total: UInt64) { changed(done, total, false) }
    func verifying() { changed(0, 0, true) }
}

/// The core's sound, 16-bit little-endian samples of one channel, as a buffer the player takes. Nil when there is none.
func speechBuffer(pcm: Data, format: AVAudioFormat) -> AVAudioPCMBuffer? {
    let frames = pcm.count / 2
    guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)),
          let samples = buffer.floatChannelData?[0] else { return nil }
    pcm.withUnsafeBytes { bytes in
        for frame in 0..<frames {
            samples[frame] = Float(Int16(littleEndian: bytes.loadUnaligned(fromByteOffset: frame * 2, as: Int16.self))) / 32_768
        }
    }
    buffer.frameLength = AVAudioFrameCount(frames)
    return buffer
}

/// Plays the voice while it is made. The core calls `audio` on its own thread and waits there while enough sound is queued.
final class SpeechOutput: SpeechSink, @unchecked Sendable {
    private static let secondsAhead = 5.0
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private let started: @Sendable () -> Void
    private var observers: [NSObjectProtocol] = []
    /// Guards the values below. Never held during a call to the player, which may call back at once.
    private let state = NSCondition()
    private var format: AVAudioFormat?
    private var queued = 0
    private var stopped = false
    private var lost = false

    init(started: @escaping @Sendable () -> Void) { self.started = started }

    func open() throws {
        let session = AVAudioSession.sharedInstance()
        let center = NotificationCenter.default
        try session.setCategory(.playback, mode: .spokenAudio)
        try session.setActive(true)
        observers = [
            center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: nil) { [weak self] note in
                if note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt == AVAudioSession.InterruptionType.began.rawValue { self?.stop() }
            },
            center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: nil) { [weak self] note in
                let unplugged = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue
                // Another category means that a dictation took the sound over.
                if unplugged || AVAudioSession.sharedInstance().category != .playback { self?.stop() }
            },
            // The engine stops by itself when the output changes, such as when headphones connect. It must not be started inside this call.
            center.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil) { [weak self] _ in
                guard let self else { return }
                DispatchQueue.global(qos: .userInitiated).async { self.restart() }
            },
        ]
    }

    func audio(sampleRate: UInt32, pcm: Data) -> Bool {
        guard !state.withLock({ stopped }) else { return false }
        let format: AVAudioFormat
        do { format = try state.withLock { self.format } ?? start(sampleRate) }
        catch {
            logger.error("The sound did not start: \(error.localizedDescription, privacy: .public)")
            lose()
            return false
        }
        guard let buffer = speechBuffer(pcm: pcm, format: format) else { return true }
        let frames = Int(buffer.frameLength)
        state.lock()
        while !stopped && queued > Int(format.sampleRate * Self.secondsAhead) { state.wait() }
        let goesOn = !stopped
        if goesOn { queued += frames }
        state.unlock()
        guard goesOn else { return false }
        player.scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { [weak self] _ in self?.played(frames) }
        return true
    }

    /// Waits for the last word.
    func finish() throws {
        state.lock()
        while !stopped && queued > 0 { state.wait() }
        let failed = lost
        state.unlock()
        if failed { throw MobileError.Failed(detail: "The sound stopped.") }
    }

    func stop() {
        state.lock()
        stopped = true
        let playing = format != nil
        state.broadcast()
        state.unlock()
        if playing { player.stop() }
    }

    func close() {
        stop()
        observers.forEach { NotificationCenter.default.removeObserver($0) }
        observers = []
        engine.stop()
        let session = AVAudioSession.sharedInstance()
        // A dictation that took the sound over keeps it.
        guard session.category == .playback else { return }
        do { try session.setActive(false, options: .notifyOthersOnDeactivation) }
        catch { logger.error("Audio session did not stop: \(error.localizedDescription, privacy: .public)") }
    }

    private func start(_ sampleRate: UInt32) throws -> AVAudioFormat {
        guard let next = AVAudioFormat(standardFormatWithSampleRate: Double(sampleRate), channels: 1) else {
            throw MobileError.Failed(detail: "The sound format is not supported.")
        }
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: next)
        try engine.start()
        player.play()
        state.withLock { format = next }
        started()
        return next
    }

    private func restart() {
        guard state.withLock({ !stopped && format != nil }), !engine.isRunning else { return }
        // Hands back the buffers that will not play anymore, so nothing waits for them.
        player.stop()
        do {
            try engine.start()
            player.play()
        } catch { lose() }
    }

    private func lose() {
        state.withLock { lost = true }
        stop()
    }

    private func played(_ frames: Int) {
        state.lock()
        queued -= frames
        state.broadcast()
        state.unlock()
    }
}

struct ReadAloudScreen: View {
    /// Closes the microphone that waits for the keyboard. It would take the sound back, and the voice would stop.
    let closeMicrophone: () -> Void
    let repository: PhoneRepository
    private static let speeds = [0.75, 1, 1.25, 1.5]
    private let model = ReadAloudModel.shared
    @AppStorage(ReadAloudModel.voiceKey) private var voice = ""
    @AppStorage(ReadAloudModel.speedKey) private var speed = 1.0
    @State private var text = ""
    @State private var deleting: String?
    @State private var removingToken = false
    @State private var renaming: ClonedVoice?
    @State private var newName = ""
    /// The voice whose new name was not taken, so the field opens with that name again.
    @State private var notRenamed: String?
    /// False while the page to clone a voice lies over this one.
    @State private var shown = false

    private var cloning: Bool { model.current?.id == ReadAloudModel.cloningModel }
    private var hasText: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    /// A voice that the model does not have is the default one, as in the core.
    private var chosenVoice: Binding<String> {
        Binding(get: { model.voices.contains { $0.id == voice } ? voice : "" }, set: { voice = $0 })
    }

    var body: some View {
        List {
            if !model.notice.isEmpty {
                Section { NoticeRow(text: model.notice).accessibilityIdentifier("readAloud.notice") }
            }
            if model.models.isEmpty {
                if model.notice.isEmpty { ProgressView().frame(maxWidth: .infinity).listRowBackground(Color.clear) }
            } else {
                page
            }
        }
        .scrollDismissesKeyboard(.interactively)
        .scrollEdgeFade()
        .background(Color(.systemGroupedBackground))
        .navigationTitle("Read Aloud")
        .navigationBarTitleDisplayMode(.large)
        .toolbarVisibility(.hidden, for: .tabBar)
        .asksForToken(model, active: shown)
        .alert("Rename this voice", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } }), presenting: renaming) { voice in
            TextField("Name", text: $newName)
            Button("Cancel", role: .cancel) { notRenamed = nil }
            Button("Save") { Task { notRenamed = await model.rename(voice.id, newName) ? nil : voice.id } }
        }
        .task { await model.open() }
        .onChange(of: voice) { Task { await model.shareVoices() } }
        .onChange(of: speed) { Task { await model.shareVoices() } }
        .onAppear { shown = true }
        .onDisappear {
            shown = false
            model.close()
        }
    }

    @ViewBuilder private var page: some View {
        Section {
            TextField("Type or paste text", text: $text, axis: .vertical)
                .lineLimit(4...10)
                .accessibilityIdentifier("readAloud.text")
            // The system's own button, so iOS does not ask for permission at each paste.
            PasteButton(payloadType: String.self) { pasted in
                Task { @MainActor in text = pasted.joined(separator: "\n") }
            }
            .buttonBorderShape(.capsule)
        }
        Section {
            mainButton
        } footer: {
            if !model.ready { Text("Read Aloud needs a voice model on this \(deviceKind).") }
        }
        Section {
            if model.models.count > 1 {
                Picker("Model", selection: Binding(get: { model.current?.id ?? "" }, set: { id in Task { await model.choose(id) } })) {
                    ForEach(model.models, id: \.id) { Text($0.name).tag($0.id) }
                }
                .accessibilityIdentifier("readAloud.model")
            }
            Group {
                Picker("Voice", selection: chosenVoice) {
                    Text("Default").tag("")
                    ForEach(model.voices, id: \.id) { Text($0.name).tag($0.id) }
                }
                .accessibilityIdentifier("readAloud.voice")
                Picker("Speed", selection: $speed) {
                    ForEach(Self.speeds, id: \.self) { Text("\($0.formatted())\u{D7}").tag($0) }
                }
                .accessibilityIdentifier("readAloud.speed")
            }
            .disabled(!model.ready)
        }
        if model.systemVoices > 0 { otherApps }
        if cloning { clonedVoices }
        Section {
            ForEach(model.models, id: \.id) { entry in
                VoiceModelRow(entry: entry, model: model)
                if entry.ready { deleteButton(entry) }
            }
        } header: {
            Text("Voice Model")
        } footer: {
            if model.models.contains(where: { $0.id == ReadAloudModel.cloningModel }) {
                Text("Phonon has English voices. NeuTTS has voices in 9 languages and can speak in a voice you clone. Both run on this \(deviceKind).")
            } else {
                Text("English voices. They run on this \(deviceKind).")
            }
        }
        if cloning && model.ready {
            Section("Optional Parts") {
                ForEach(model.extras, id: \.id) { entry in
                    VoiceModelRow(entry: entry, model: model, purpose: entry.description)
                    if entry.ready { deleteButton(entry) }
                }
            }
        }
        if model.hasToken {
            Section {
                Button("Remove Hugging Face Token\u{2026}", role: .destructive) { removingToken = true }
                    .confirmationDialog("Remove the Hugging Face token?", isPresented: $removingToken, titleVisibility: .visible) {
                        Button("Remove", role: .destructive) { model.removeToken() }
                    } message: { Text("What you downloaded stays. NeuTTS asks for a token again at the next download.") }
                    .accessibilityIdentifier("readAloud.removeToken")
            } footer: {
                Text("The token stays on this \(deviceKind) and is sent only to Hugging Face.")
            }
        }
    }

    /// iOS lets no app open these pages or add its own button to the menu of selected text, so the page says where to go.
    private var otherApps: some View {
        Section {
            VStack(alignment: .leading, spacing: 4) {
                Text("Selected text")
                Text("Open the Settings app, then Accessibility > Read & Speak. Turn on Speak Selection, and choose a Hushpen voice under Voices > English. After that, select text in any app and tap Speak.")
                    .font(.subheadline).foregroundStyle(.secondary)
            }
            VStack(alignment: .leading, spacing: 4) {
                Text("Share sheet")
                Text("Select text in any app, tap Share, then Speak with Hushpen. It uses the voice and speed chosen here.")
                    .font(.subheadline).foregroundStyle(.secondary)
            }
        } header: {
            Text("In Other Apps")
        } footer: {
            Text("The \(model.systemVoices) Phonon voices work in every app and stay on this \(deviceKind).")
        }
        .accessibilityIdentifier("readAloud.otherApps")
    }

    private var clonedVoices: some View {
        Section("Your Voices") {
            if !model.voiceNotice.isEmpty { NoticeRow(text: model.voiceNotice).accessibilityIdentifier("readAloud.voiceNotice") }
            ForEach(model.cloned, id: \.id) { clonedVoice($0) }
            NavigationLink { CloneVoiceScreen(closeMicrophone: closeMicrophone, repository: repository) } label: {
                RowTitle(title: "Clone a Voice", symbol: "person.wave.2", detail: "Make a voice from a short recording")
            }
            .accessibilityIdentifier("readAloud.clone")
        }
    }

    private func clonedVoice(_ voice: ClonedVoice) -> some View {
        let speaks = model.speaking && model.speakingVoice == voice.id
        return HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 2) {
                Text(voice.name)
                Text(voice.language).font(.subheadline).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            if speaks && !model.heard { ProgressView() }
            GlyphButton(symbol: speaks ? "stop.fill" : "play.fill", label: speaks ? "Stop" : "Preview \(voice.name)", size: 17) {
                if speaks { model.stop() } else {
                    closeMicrophone()
                    Task { await model.preview(voice, speed: speed) }
                }
            }
            .disabled(!model.ready)
            GlyphButton(symbol: "pencil", label: "Rename \(voice.name)", size: 17) {
                if notRenamed != voice.id { newName = voice.name }
                renaming = voice
            }
            GlyphButton(symbol: "trash", label: "Delete \(voice.name)", size: 17, color: .red) { deleting = voice.id }
                .padding(.trailing, -12)
                .confirmationDialog("Delete \(voice.name)?", isPresented: Binding(get: { deleting == voice.id }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
                    Button("Delete", role: .destructive) { Task { await model.deleteVoice(voice.id) } }
                } message: { Text("The voice and its recording are deleted from this \(deviceKind). This cannot be undone.") }
        }
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder private var mainButton: some View {
        if model.speaking {
            Button { model.stop() } label: {
                HStack {
                    Label("Stop", systemImage: "stop.fill")
                    Spacer(minLength: 8)
                    if !model.heard { ProgressView() }
                }
            }
            .accessibilityIdentifier("readAloud.stop")
        } else if model.ready {
            Button {
                closeMicrophone()
                model.speak(text, voice: chosenVoice.wrappedValue, speed: speed)
            } label: { Label("Play", systemImage: "play.fill") }
                .disabled(!hasText)
                .accessibilityIdentifier("readAloud.play")
        } else if model.downloading != nil {
            Button("Cancel Download") { model.cancelDownload() }
        } else if let entry = model.current {
            Button { Task { await model.download([entry]) } } label: {
                Label("Download \(entry.name) (\(sizeLabel(entry.bytes)))", systemImage: "arrow.down.circle")
            }
            .accessibilityIdentifier("readAloud.download")
        }
    }

    private func deleteButton(_ entry: VoiceModel) -> some View {
        Button("Delete \(entry.name)\u{2026}", role: .destructive) { deleting = entry.id }
            .confirmationDialog("Delete \(entry.name)?", isPresented: Binding(get: { deleting == entry.id }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
                Button("Delete", role: .destructive) { Task { await model.delete(entry.id) } }
            } message: { Text(deleteMessage(entry)) }
            .accessibilityIdentifier("readAloud.delete")
    }

    private func deleteMessage(_ entry: VoiceModel) -> String {
        guard entry.id == ReadAloudModel.cloningModel else { return "This frees \(sizeLabel(entry.bytes)). You can download it again." }
        // The core deletes the parts with their model.
        let bytes = model.extras.filter(\.ready).reduce(entry.bytes) { $0 + $1.bytes }
        return "This frees \(sizeLabel(bytes)), with the optional parts. You can download it again. The voices you cloned stay."
    }
}

/// A voice model or a part of one: its size or how far its download is, and the button for it.
struct VoiceModelRow: View {
    let entry: VoiceModel
    let model: ReadAloudModel
    /// What a part is good for.
    var purpose: String?
    /// False where one button downloads everything.
    var hasButton = true

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.name)
                if let purpose { Text(purpose).font(.subheadline).foregroundStyle(.secondary) }
                Text(detail).font(.subheadline).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            if !hasButton {
                EmptyView()
            } else if model.downloading == entry.id {
                GlyphButton(symbol: "stop.circle", label: "Cancel download") { model.cancelDownload() }
            } else if entry.ready {
                ReadyMark(label: "Downloaded")
            } else {
                GlyphButton(symbol: "arrow.down.circle", label: "Download \(entry.name)") { Task { await model.download([entry]) } }
                    .disabled(model.downloading != nil)
            }
        }
    }

    private var detail: String {
        guard model.downloading == entry.id else { return sizeLabel(entry.bytes) }
        if model.verifying { return "Verifying the file" }
        return model.total > 0 ? "Downloading \(sizeLabel(model.progress)) of \(sizeLabel(model.total))" : "Downloading"
    }
}
