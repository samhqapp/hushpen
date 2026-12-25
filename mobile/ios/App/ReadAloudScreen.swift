import AVFoundation
import Observation
import OSLog
import SwiftUI

private let logger = Logger(subsystem: "com.mandalsuraj.hushpen", category: "ReadAloud")

/// One for the app, so a download goes on while the page is closed.
@Observable @MainActor
final class ReadAloudModel {
    static let shared = ReadAloudModel()
    /// The core refuses a longer text.
    private static let textBytes = 20_000

    private(set) var models: [VoiceModel] = []
    private(set) var voices: [VoiceChoice] = []
    private(set) var downloading: String?
    private(set) var progress: UInt64 = 0
    private(set) var total: UInt64 = 0
    private(set) var verifying = false
    private(set) var speaking = false
    /// False while the voice still loads.
    private(set) var heard = false
    private(set) var notice = ""
    private var speaker: Speaker?
    private var output: SpeechOutput?
    private var reading: Task<Void, Never>?
    private var onPage = false

    /// shortcut: always the first downloaded model, let the person choose once an iPhone gets more than one voice model
    var current: VoiceModel? { models.first { $0.ready } ?? models.first }
    var ready: Bool { current?.ready == true }

    func open() async {
        onPage = true
        do {
            if speaker == nil {
                speaker = try await Task.detached {
                    // The folder of PhoneRepository.
                    let base = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
                    return try Speaker.withMemory(
                        dataDir: base.appendingPathComponent("hushpen", isDirectory: true).path,
                        physicalMemoryBytes: ProcessInfo.processInfo.physicalMemory
                    )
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

    func download(_ id: String) async {
        guard let speaker, downloading == nil else { return }
        downloading = id
        notice = ""
        progress = 0
        total = 0
        verifying = false
        let callback = VoiceProgress { [weak self] done, total, verifying in
            Task { @MainActor in
                guard let self, self.downloading == id else { return }
                self.verifying = verifying
                guard !verifying else { return }
                self.progress = done
                self.total = total
            }
        }
        do { _ = try await Task.detached { try speaker.download(id: id, progress: callback) }.value }
        catch {
            let full = "\(error)".contains("MODEL_NO_SPACE")
            fail(full ? "There is not enough free space for the voice model." : "The voice model could not be downloaded. Check the internet connection and try again.", error)
        }
        await refresh()
        downloading = nil
        verifying = false
    }

    func cancelDownload() { speaker?.cancelDownload() }

    func delete(_ id: String) async {
        guard let speaker else { return }
        stop()
        await reading?.value
        notice = ""
        do { try await Task.detached { try speaker.delete(id: id) }.value }
        catch { fail("The voice model could not be deleted. Try again.", error) }
        await refresh()
    }

    func speak(_ text: String, voice: String, speed: Double) {
        guard let speaker, let id = current?.id, ready, !speaking else { return }
        guard (try? FlowSessionStore().current())?.state != .recording else {
            notice = "A dictation is recording. Finish it first."
            return
        }
        guard text.utf8.count <= Self.textBytes else {
            notice = "This text is too long. Read Aloud takes up to \(Self.textBytes.formatted()) characters at a time."
            return
        }
        notice = ""
        heard = false
        speaking = true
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

    private func unload() async {
        guard let speaker else { return }
        await Task.detached { speaker.unload() }.value
    }

    private func refresh() async {
        guard let speaker else { return }
        models = await Task.detached { speaker.models() }.value
        guard let id = current?.id else { return }
        voices = await Task.detached { speaker.voices(modelId: id) }.value
    }

    private func fail(_ message: String, _ error: Error) {
        notice = message
        logger.error("\(message, privacy: .public) \(phoneError(error), privacy: .public)")
    }
}

private final class VoiceProgress: DownloadProgress, Sendable {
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
    private static let speeds = [0.75, 1, 1.25, 1.5]
    private let model = ReadAloudModel.shared
    @AppStorage("readAloud.voice") private var voice = ""
    @AppStorage("readAloud.speed") private var speed = 1.0
    @State private var text = ""
    @State private var deleting: String?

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
        .task { await model.open() }
        .onDisappear { model.close() }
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
        Section {
            ForEach(model.models, id: \.id) { entry in
                row(entry)
                if entry.ready { deleteButton(entry) }
            }
        } header: {
            Text("Voice Model")
        } footer: {
            Text("English voices. They run on this \(deviceKind).")
        }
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
            Button { Task { await model.download(entry.id) } } label: {
                Label("Download \(entry.name) (\(sizeLabel(entry.bytes)))", systemImage: "arrow.down.circle")
            }
            .accessibilityIdentifier("readAloud.download")
        }
    }

    private func row(_ entry: VoiceModel) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.name)
                Text(detail(entry)).font(.subheadline).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            if model.downloading == entry.id {
                GlyphButton(symbol: "stop.circle", label: "Cancel download") { model.cancelDownload() }
            } else if entry.ready {
                ReadyMark(label: "Downloaded")
            } else {
                GlyphButton(symbol: "arrow.down.circle", label: "Download \(entry.name)") { Task { await model.download(entry.id) } }
                    .disabled(model.downloading != nil)
            }
        }
    }

    private func detail(_ entry: VoiceModel) -> String {
        guard model.downloading == entry.id else { return sizeLabel(entry.bytes) }
        if model.verifying { return "Verifying the file" }
        return model.total > 0 ? "Downloading \(sizeLabel(model.progress)) of \(sizeLabel(model.total))" : "Downloading"
    }

    private func deleteButton(_ entry: VoiceModel) -> some View {
        Button("Delete \(entry.name)\u{2026}", role: .destructive) { deleting = entry.id }
            .confirmationDialog("Delete \(entry.name)?", isPresented: Binding(get: { deleting == entry.id }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
                Button("Delete", role: .destructive) { Task { await model.delete(entry.id) } }
            } message: { Text("This frees \(sizeLabel(entry.bytes)). You can download it again.") }
            .accessibilityIdentifier("readAloud.delete")
    }
}
