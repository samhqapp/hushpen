import AVFoundation
import Observation
import SwiftUI

/// One note: its title, the text with its speakers, and the recording. A tap on a time plays from there.
struct NoteDetail: View {
    let id: UUID
    let notes: NotesModel
    let query: String
    let speechReady: Bool
    let showModels: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var player = NotePlayer()
    @State private var title = ""
    @State private var editing = false
    @State private var deleting = false
    @State private var rereading = false
    @State private var copied = false
    @State private var naming: Int?
    @State private var name = ""

    var body: some View {
        // The note is gone for a moment while the page closes after a delete.
        if let note = notes.note(id) { page(note) } else { Color(.systemGroupedBackground).ignoresSafeArea() }
    }

    private func page(_ note: Note) -> some View {
        ScrollViewReader { scroll in
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    VStack(alignment: .leading, spacing: 4) {
                        TextField(note.title.isEmpty ? note.shownTitle : "Title", text: $title, axis: .vertical)
                            .font(.title2.bold())
                            .submitLabel(.done)
                            .onChange(of: title) { _, new in
                                // Return ends the title. An empty one shows the first line again.
                                if new.contains("\n") { title = new.replacing("\n", with: ""); UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
                                notes.rename(id, title)
                            }
                            .accessibilityLabel("Title")
                            .accessibilityIdentifier("note.title")
                        Text(facts(note)).font(.subheadline).foregroundStyle(.secondary)
                    }
                    state(note)
                    ForEach(Array(note.parts.enumerated()), id: \.offset) { index, part in
                        if let text = part.text, !text.isEmpty || editing { paragraph(note, index, part, text).id(index) }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 8)
                .padding(.bottom, 24)
                .frame(maxWidth: 720, alignment: .leading)
                .frame(maxWidth: .infinity)
            }
            .scrollEdgeFade()
            .scrollDismissesKeyboard(.interactively)
            .task {
                guard let word = query.split(separator: " ").first, let hit = note.parts.firstIndex(where: { $0.text?.localizedStandardContains(word) == true }) else { return }
                scroll.scrollTo(hit, anchor: .center)
            }
        }
        .background(Color(.systemBackground))
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if editing {
                    Button("Done", systemImage: "checkmark") { withAnimation(.snappy(duration: 0.2)) { editing = false } }.accessibilityIdentifier("note.done")
                } else {
                    Button("Edit", systemImage: "pencil") { withAnimation(.snappy(duration: 0.2)) { editing = true } }
                        .disabled(note.state != .done)
                        .accessibilityIdentifier("note.edit")
                    Button("Delete", systemImage: "trash") { deleting = true }
                        .accessibilityIdentifier("note.delete")
                        .confirmationDialog("Delete this note?", isPresented: $deleting, titleVisibility: .visible) {
                            Button("Delete", role: .destructive) {
                                player.stop()
                                notes.delete(id)
                                dismiss()
                            }
                        } message: { Text("The text and the recording are removed from this \(deviceKind).") }
                }
            }
        }
        .safeAreaInset(edge: .bottom) { bar(note) }
        .sensoryFeedback(.success, trigger: copied) { _, now in now }
        .alert("Name this speaker", isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Save") { if let naming { notes.name(id, speaker: naming, name) } }
        } message: { Text("The name goes on everything this voice said.") }
        .onAppear {
            title = note.title
            if note.hasAudio, let audio = notes.audio(id) { player.open(audio) }
        }
        .onChange(of: note.title) { old, new in
            if title == old { title = new }
        }
        .onChange(of: note.state) { _, state in
            // The long recording became a small one.
            if state == .done, !player.playing, let audio = notes.audio(id) { player.open(audio) }
        }
        .onDisappear { player.stop() }
    }

    private func facts(_ note: Note) -> String {
        var facts = [note.createdAt.formatted(date: .abbreviated, time: .shortened)]
        if note.seconds > 0 { facts.append(clock(note.seconds)) }
        return facts.joined(separator: " \u{B7} ")
    }

    // MARK: Text

    @ViewBuilder private func state(_ note: Note) -> some View {
        switch note.state {
        case .recording: EmptyView()
        case .waiting:
            if !speechReady {
                Button(action: showModels) { RowTitle(title: "Download a speech model", symbol: "arrow.down.circle", detail: "The recording is kept. It is transcribed after that.") }
                    .buttonStyle(.plain)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    ProgressView(value: notes.findingSpeakers && notes.working == id ? nil : note.progress)
                    Text(notes.findingSpeakers && notes.working == id ? "Detecting the speakers" : "Turning speech into text. Keep Hushpen open.")
                        .font(.subheadline).foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("note.progress")
            }
        case .failed:
            VStack(alignment: .leading, spacing: 12) {
                NoticeRow(text: "Transcription failed. The recording is kept.")
                Button("Try Again", systemImage: "arrow.clockwise") { notes.retry(id) }.buttonStyle(.glassProminent).accessibilityIdentifier("note.retry")
            }
        case .done:
            if note.parts.isEmpty { Text("No speech was heard in this recording.").foregroundStyle(.secondary) }
            else if note.kind == .meeting, note.speakers.isEmpty, note.hasAudio, !editing, NotesModel.labelsSpeakers { addSpeakers }
        }
    }

    /// A meeting that was read without the speaker model.
    @ViewBuilder private var addSpeakers: some View {
        if !notes.speakersReady {
            Button(action: showModels) { RowTitle(title: "Download the speaker model", symbol: "arrow.down.circle", detail: "This meeting has no speaker labels. Download the model, then open this meeting again to add them.") }
                .buttonStyle(.plain)
                .frame(maxWidth: .infinity, alignment: .leading)
        } else if speechReady {
            Button { rereading = true } label: { RowTitle(title: "Add speaker labels", symbol: "person.2", detail: "This meeting has no speaker labels.") }
                .buttonStyle(.plain)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityIdentifier("note.addSpeakers")
                .confirmationDialog("Transcribe this meeting again?", isPresented: $rereading, titleVisibility: .visible) {
                    Button("Transcribe Again", role: .destructive) { notes.transcribeAgain(id) }
                } message: { Text("Hushpen makes the text again from the recording, with speaker labels. Changes you made to the text are lost.") }
        }
    }

    private func paragraph(_ note: Note, _ index: Int, _ part: Note.Part, _ text: String) -> some View {
        let now = player.playing && player.time >= part.start && player.time < part.end
        return VStack(alignment: .leading, spacing: 6) {
            if part.speaker != nil || note.parts.count > 1 {
                HStack(spacing: 8) {
                    if let speaker = part.speaker { chip(note, index, speaker) }
                    if note.hasAudio {
                        Button(clock(part.start)) { player.play(from: part.start) }
                            .font(.footnote.monospacedDigit())
                            .foregroundStyle(now ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                            .buttonStyle(.plain)
                            .frame(minWidth: 44, minHeight: 32, alignment: .leading)
                            .contentShape(Rectangle())
                            .accessibilityLabel("Play from \(clock(part.start))")
                    }
                }
            }
            if editing {
                TextField("Text", text: Binding(get: { notes.note(id)?.parts[safe: index]?.text ?? "" }, set: { notes.edit(id, part: index, $0) }), axis: .vertical)
                    .padding(12)
                    .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .accessibilityIdentifier("note.field")
            } else {
                Text(marked(text)).lineSpacing(3).textSelection(.enabled).accessibilityIdentifier("note.text")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// The speaker of a paragraph. A tap names the voice, or gives the paragraph to someone else.
    private func chip(_ note: Note, _ index: Int, _ speaker: Int) -> some View {
        Menu {
            Button("Name \(note.name(of: speaker))", systemImage: "pencil") {
                name = note.names[speaker] ?? ""
                naming = speaker
            }
            Section("Said by someone else") {
                ForEach(note.speakers.filter { $0 != speaker }, id: \.self) { other in
                    Button(note.name(of: other)) { notes.assign(id, part: index, to: other) }
                }
                Button("New speaker", systemImage: "person.badge.plus") { notes.assign(id, part: index, to: (note.speakers.max() ?? 0) + 1) }
            }
        } label: {
            Text(note.name(of: speaker))
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Self.colors[speaker % Self.colors.count])
                .frame(minHeight: 32)
                .contentShape(Rectangle())
        }
        .accessibilityIdentifier("note.speaker")
    }

    private static let colors: [Color] = [.blue, .green, .orange, .purple, .pink, .teal, .indigo, .brown]

    /// The words of the search stand out.
    private func marked(_ text: String) -> AttributedString {
        var marked = AttributedString(text)
        for word in query.split(separator: " ") {
            var from = text.startIndex
            while let range = text.range(of: word, options: [.caseInsensitive, .diacriticInsensitive], range: from..<text.endIndex) {
                if let place = Range(range, in: marked) { marked[place].backgroundColor = .yellow.opacity(0.35) }
                from = range.upperBound
            }
        }
        return marked
    }

    // MARK: Bar

    private func bar(_ note: Note) -> some View {
        VStack(spacing: 10) {
            if player.ready {
                HStack(spacing: 12) {
                    Button(player.playing ? "Pause" : "Play", systemImage: player.playing ? "pause.fill" : "play.fill") { player.toggle() }
                        .labelStyle(.iconOnly)
                        .font(.title3)
                        .contentTransition(.symbolEffect(.replace))
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                        .buttonStyle(.plain)
                        .foregroundStyle(.tint)
                        .accessibilityIdentifier("note.play")
                    Slider(value: Binding(get: { player.time }, set: { player.seek($0) }), in: 0...max(player.length, 0.1))
                        .accessibilityLabel("Position")
                    Text(clock(player.time)).font(.footnote.monospacedDigit()).foregroundStyle(.secondary).frame(minWidth: 40, alignment: .trailing)
                    Button(player.rateLabel) { player.nextRate() }
                        .font(.footnote.weight(.semibold))
                        .buttonStyle(.plain)
                        .foregroundStyle(.tint)
                        .frame(width: 40, height: 44)
                        .contentShape(Rectangle())
                        .accessibilityLabel("Speed \(player.rateLabel)")
                }
                .padding(.leading, 6).padding(.trailing, 8)
                .glassEffect(.regular, in: Capsule())
            }
            if !note.text.isEmpty && !editing {
                HStack(spacing: 12) {
                    ShareLink(item: note.shared) { Image(systemName: "square.and.arrow.up").font(.title3).frame(width: 44, height: 44) }
                        .buttonStyle(.glass).buttonBorderShape(.circle)
                        .accessibilityLabel("Share")
                    Button {
                        UIPasteboard.general.string = note.shared
                        copied = true
                        Task { try? await Task.sleep(for: .seconds(1.5)); copied = false }
                    } label: {
                        Label(copied ? "Copied" : "Copy", systemImage: copied ? "checkmark" : "doc.on.doc").font(.headline).frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.glassProminent).buttonBorderShape(.capsule)
                    .accessibilityIdentifier("note.copy")
                }
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
        .frame(maxWidth: 560)
    }
}

private extension Array {
    subscript(safe index: Int) -> Element? { indices.contains(index) ? self[index] : nil }
}

/// Plays the recording of one note, or the clip that a voice is made from.
@Observable @MainActor
final class NotePlayer {
    private static let rates: [Float] = [1, 1.25, 1.5, 2]
    private(set) var ready = false
    private(set) var playing = false
    private(set) var time = 0.0
    private(set) var length = 0.0
    private(set) var rate: Float = 1
    @ObservationIgnored private var player: AVAudioPlayer?
    @ObservationIgnored private var timer: Timer?

    var rateLabel: String { rate == 1 ? "1\u{D7}" : "\(rate.formatted())\u{D7}" }

    func open(_ url: URL) {
        let next = try? AVAudioPlayer(contentsOf: url)
        next?.enableRate = true
        next?.rate = rate
        next?.currentTime = time
        player = next
        length = next?.duration ?? 0
        ready = next != nil
    }

    func toggle() { playing ? pause() : play(from: time >= length - 0.2 ? 0 : time) }

    func play(from start: Double) {
        guard let player else { return }
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio)
        try? AVAudioSession.sharedInstance().setActive(true)
        player.currentTime = start
        time = start
        playing = player.play()
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.tick() } }
    }

    func seek(_ to: Double) {
        time = to
        player?.currentTime = to
    }

    func nextRate() {
        let index = Self.rates.firstIndex(of: rate) ?? 0
        rate = Self.rates[(index + 1) % Self.rates.count]
        player?.rate = rate
    }

    func stop() {
        guard playing else { return }
        pause()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func pause() {
        player?.pause()
        playing = false
        timer?.invalidate()
        timer = nil
    }

    private func tick() {
        guard let player else { return }
        time = player.currentTime
        if !player.isPlaying {
            pause()
            time = 0
        }
    }
}
