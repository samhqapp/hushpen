import Observation
import OSLog
import SwiftUI
import UniformTypeIdentifiers

/// A voice that is being made: the recording, the words in it, and the voice once it is there.
@Observable @MainActor
final class VoiceDraft {
    static let longest: TimeInterval = 10
    /// The recordings of all drafts. The app clears it when it starts, too.
    nonisolated static let root = FileManager.default.temporaryDirectory.appendingPathComponent("voice", isDirectory: true)

    var name = ""
    var words = ""
    var language = "en"
    private(set) var recorder: VoiceRecorder?
    private(set) var clip: VoiceClip?
    private(set) var file: URL?
    /// While the microphone starts and while a clip is made.
    private(set) var preparing = false
    /// While the speech engine writes the words down.
    private(set) var listening = false
    private(set) var creating = false
    private(set) var made: NewVoice?
    /// About the recording, and about the voice. Each shows beside its button.
    var clipNotice = ""
    private(set) var notice = ""
    /// The words come from the speech engine, so those of the next recording replace them.
    @ObservationIgnored private var filled = false
    @ObservationIgnored let player = NotePlayer()
    @ObservationIgnored private let model: ReadAloudModel
    @ObservationIgnored private let folder = VoiceDraft.root.appendingPathComponent(UUID().uuidString, isDirectory: true)

    init(model: ReadAloudModel = .shared) {
        self.model = model
        if let code = Locale.current.language.languageCode?.identifier, model.languages.contains(where: { $0.id == code }) { language = code }
    }

    isolated deinit {
        recorder?.stop()
        try? FileManager.default.removeItem(at: folder)
    }

    func record(_ repository: PhoneRepository) async {
        guard recorder == nil, !preparing else { return }
        guard !model.dictating else {
            clipNotice = ReadAloudModel.dictatingNotice
            return
        }
        clipNotice = ""
        preparing = true
        defer { preparing = false }
        player.stop()
        await model.silence()
        let next = VoiceRecorder(longest: Self.longest), take = folder.appendingPathComponent("take-\(UUID().uuidString).wav")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try await next.start(url: take)
        } catch {
            clipNotice = phoneError(error)
            return
        }
        next.ended = { [weak self] message in
            guard let self else { return }
            recorder = nil
            Task {
                await self.use(take, repository)
                // The clip can still be good, so this is only a hint.
                if let message, self.clipNotice.isEmpty { self.clipNotice = message }
            }
        }
        recorder = next
    }

    /// Ends the recording before its longest time.
    func finish() {
        guard let recorder else { return }
        recorder.stop()
        recorder.ended?(nil)
    }

    /// Makes the clip. A take or a file that gives none leaves the clip before it in place.
    func use(_ source: URL, _ repository: PhoneRepository) async {
        preparing = true
        clipNotice = ""
        player.stop()
        let scoped = source.startAccessingSecurityScopedResource()
        defer {
            if scoped { source.stopAccessingSecurityScopedResource() }
            // Only what was recorded here. A chosen file belongs to the person.
            if source.path.hasPrefix(folder.path) { try? FileManager.default.removeItem(at: source) }
        }
        let next = folder.appendingPathComponent("clip-\(UUID().uuidString).wav")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            clip = try await model.makeClip(from: source, to: next)
            if let file { try? FileManager.default.removeItem(at: file) }
            file = next
            // The listening to the clip before no longer counts, and it does not end this itself.
            listening = false
            player.open(next)
            preparing = false
        } catch {
            clipNotice = phoneError(error)
            preparing = false
            return
        }
        await listen(next, repository)
    }

    /// Fills in the words when a speech model is there. Words that the person typed before or meanwhile stay.
    private func listen(_ url: URL, _ repository: PhoneRepository) async {
        guard words.isEmpty || filled, repository.speechHere else { return }
        listening = true
        defer { if file == url || file == nil { listening = false } }
        let before = words
        let speech = folder.appendingPathComponent("speech-\(UUID().uuidString).wav")
        defer { try? FileManager.default.removeItem(at: speech) }
        do {
            try await Task.detached { try Recording.forSpeech(url, to: speech) }.value
            // A dictation may go to a computer or a server. The recording of a voice stays here.
            let heard = try await repository.transcribe(wav: speech, onlyHere: true)
            let text = heard.text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard file == url, words == before, !text.isEmpty else { return }
            words = text
            filled = true
            if model.languages.contains(where: { $0.id == heard.language }) { language = heard.language }
        } catch {
            Logger(subsystem: "com.mandalsuraj.hushpen", category: "ReadAloud").error("The clip has no words: \(phoneError(error), privacy: .public)")
        }
    }

    func create() async {
        guard let file, !creating else { return }
        creating = true
        defer { creating = false }
        notice = ""
        player.stop()
        do {
            made = try await model.makeVoice(name: name, words: words, language: language, clip: file)
            // The core keeps its own copy with the voice.
            try? FileManager.default.removeItem(at: folder)
            self.file = nil
        } catch { notice = phoneError(error) }
    }

    /// The page goes away. A take that still runs is thrown away.
    func leave() {
        player.stop()
        model.stop()
        recorder?.stop()
        recorder = nil
    }
}

/// Makes a voice from a recording of one sentence.
struct CloneVoiceScreen: View {
    let closeMicrophone: () -> Void
    let repository: PhoneRepository
    private let model = ReadAloudModel.shared
    @AppStorage(ReadAloudModel.speedKey) private var speed = 1.0
    @State private var draft = VoiceDraft()
    @State private var choosing = false
    @State private var speechReady = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        List {
            if !model.notice.isEmpty { Section { NoticeRow(text: model.notice).accessibilityIdentifier("clone.modelNotice") } }
            if let made = draft.made {
                finished(made)
            } else if !model.missing.isEmpty {
                downloads
            } else {
                form.disabled(draft.creating)
            }
        }
        .scrollDismissesKeyboard(.interactively)
        .scrollEdgeFade()
        .background(Color(.systemGroupedBackground))
        .navigationTitle("Clone a Voice")
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .asksForToken(model)
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.audio]) { result in
            switch result {
            case .success(let url): Task { await draft.use(url, repository) }
            case .failure(let error): draft.clipNotice = error.localizedDescription
            }
        }
        .onAppear { speechReady = repository.speechHere }
        .onDisappear { draft.leave() }
    }

    // MARK: Downloads

    private var downloads: some View {
        Section {
            ForEach(model.missing, id: \.id) { VoiceModelRow(entry: $0, model: model, hasButton: false) }
            if model.downloading != nil {
                Button("Cancel Download") { model.cancelDownload() }
            } else {
                Button { Task { await model.download(model.missing) } } label: {
                    Label("Download (\(sizeLabel(model.missing.reduce(0) { $0 + $1.bytes })))", systemImage: "arrow.down.circle")
                }
                .accessibilityIdentifier("clone.download")
            }
        } header: {
            Text("Download first")
        } footer: {
            Text("Voices are cloned on this \(deviceKind), and it needs these parts for that.")
        }
    }

    // MARK: Form

    @ViewBuilder private var form: some View {
        Section {
            if !draft.clipNotice.isEmpty { NoticeRow(text: draft.clipNotice).accessibilityIdentifier("clone.clipNotice") }
            if let recorder = draft.recorder {
                TakeRow(recorder: recorder)
                Button { draft.finish() } label: { Label("Stop Recording", systemImage: "stop.fill") }
                    .accessibilityIdentifier("clone.stop")
            } else {
                if let clip = draft.clip { ClipRow(player: draft.player, clip: clip) }
                Button {
                    closeMicrophone()
                    Task { await draft.record(repository) }
                } label: {
                    HStack {
                        Label(draft.clip == nil ? "Record" : "Record Again", systemImage: "mic.fill")
                        Spacer(minLength: 8)
                        if draft.preparing { ProgressView() }
                    }
                }
                .disabled(draft.preparing)
                .accessibilityIdentifier("clone.record")
                Button { choosing = true } label: { Label("Choose Audio File", systemImage: "folder") }
                    .disabled(draft.preparing)
                    .accessibilityIdentifier("clone.file")
            }
        } header: {
            Text("Recording")
        } footer: {
            Text("Say one full sentence of 5 to 8 seconds in a quiet room. The recording stops by itself after \(Int(VoiceDraft.longest)) seconds.\(draft.clip?.cut == true ? " This one was longer than a voice needs, so only its start is used." : "")")
        }
        Section {
            TextField("What is said in the recording", text: $draft.words, axis: .vertical)
                .lineLimit(2...6)
                .accessibilityIdentifier("clone.words")
        } header: {
            Text("Words in the recording")
        } footer: {
            if draft.listening { Text("Turning the recording into text.") }
            else if speechReady { Text("Hushpen fills this in after the recording. Check that every word is right.") }
            else { Text("Type every word of the recording.") }
        }
        Section {
            Picker("Language", selection: $draft.language) {
                ForEach(model.languages, id: \.id) { Text($0.name).tag($0.id) }
            }
            .accessibilityIdentifier("clone.language")
            if draft.language == "ja", let part = model.missingJapanese { VoiceModelRow(entry: part, model: model, purpose: part.description) }
            TextField("Name of the voice", text: $draft.name)
                .submitLabel(.done)
                .accessibilityIdentifier("clone.name")
        }
        Section {
            if !draft.notice.isEmpty { NoticeRow(text: draft.notice).accessibilityIdentifier("clone.notice") }
            Button { Task { await draft.create() } } label: {
                HStack {
                    Label(draft.creating ? "Creating the Voice" : "Create Voice", systemImage: "person.wave.2")
                    Spacer(minLength: 8)
                    if draft.creating { ProgressView() }
                }
            }
            .disabled(draft.clip == nil || draft.recorder != nil || draft.preparing || draft.listening || (draft.language == "ja" && model.missingJapanese != nil))
            .accessibilityIdentifier("clone.create")
        } footer: {
            Text("Only clone a voice that you have the right to use. The recording and the voice stay on this \(deviceKind).")
        }
    }

    // MARK: The new voice

    private func finished(_ made: NewVoice) -> some View {
        Section {
            RowTitle(title: "\(made.voice.name) is ready", symbol: "checkmark.circle", detail: "Read Aloud uses this voice now.")
                .accessibilityIdentifier("clone.ready")
            if let warning = made.warning { NoticeRow(text: warning).accessibilityIdentifier("clone.warning") }
            Button {
                if model.speaking { model.stop() } else {
                    closeMicrophone()
                    Task { await model.preview(made.voice, speed: speed) }
                }
            } label: {
                HStack {
                    Label(model.speaking ? "Stop" : "Preview", systemImage: model.speaking ? "stop.fill" : "play.fill")
                    Spacer(minLength: 8)
                    if model.speaking && !model.heard { ProgressView() }
                }
            }
            .accessibilityIdentifier("clone.preview")
            Button("Done") { dismiss() }.accessibilityIdentifier("clone.done")
        }
    }
}

/// The time of the running take. It reads the recorder by itself, so only this row is drawn again.
private struct TakeRow: View {
    let recorder: VoiceRecorder

    var body: some View {
        HStack {
            Label(recorder.paused ? "Paused" : "Recording", systemImage: "waveform").foregroundStyle(.red)
            Spacer(minLength: 8)
            Text("\(clock(recorder.seconds)) of \(clock(VoiceDraft.longest))").monospacedDigit().foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("clone.time")
    }
}

private struct ClipRow: View {
    let player: NotePlayer
    let clip: VoiceClip

    var body: some View {
        Button { player.playing ? player.stop() : player.play(from: 0) } label: {
            HStack {
                Label(player.playing ? "Stop" : "Play Recording", systemImage: player.playing ? "stop.fill" : "play.fill")
                Spacer(minLength: 8)
                Text(tookLabel(clip.durationMs)).monospacedDigit().foregroundStyle(.secondary)
            }
        }
        .accessibilityIdentifier("clone.play")
    }
}
