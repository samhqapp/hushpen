import Speakers
import SwiftUI

struct ModelsScreen: View {
    let model: ModelsModel
    let settings: SettingsModel
    let notes: NotesModel
    /// The models in use when the page opened. A choice moves no card under the finger.
    @State private var first: Set<String> = []

    /// The TinyASR packs that were not downloaded when the page opened. There is one for each group of languages, so
    /// they wait behind a row of their own.
    @State private var folded: Set<String> = []
    @State private var showsPacks = false

    private var speech: [Model] { ordered { $0.kind == .speech && !folded.contains($0.id) } }
    private var packs: [Model] { model.models.filter { folded.contains($0.id) } }
    private var cleanup: [Model] { ordered { $0.kind == .systemCleanup } + ordered { $0.kind == .cleanup } }

    /// The one in use, the recommended one, then the others.
    private func ordered(_ include: (Model) -> Bool) -> [Model] {
        let all = model.models.filter(include), used = all.filter { first.contains($0.id) }, rest = all.filter { !first.contains($0.id) }
        return used + rest.filter(\.recommended) + rest.filter { !$0.recommended }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                if !model.notice.isEmpty { NoticeRow(text: model.notice) { model.notice = "" }.card().accessibilityIdentifier("models.notice") }
                header("Speech to text")
                if speech.isEmpty { Text("No models are available.").foregroundStyle(.secondary).card() }
                ForEach(speech, id: \.id) { ModelCard(entry: $0, model: model, settings: settings) }
                if !packs.isEmpty {
                    Button { withAnimation(.easeOut(duration: 0.18)) { showsPacks.toggle() } } label: {
                        CardRow(title: "TinyASR for Other Languages", symbol: "globe", open: showsPacks)
                    }
                    .buttonStyle(CardPress())
                    .accessibilityValue(showsPacks ? "Expanded" : "Collapsed")
                    .accessibilityIdentifier("models.packs")
                    if showsPacks { ForEach(packs, id: \.id) { ModelCard(entry: $0, model: model, settings: settings) } }
                }
                Text("Tap a downloaded model to use it for the keyboard.")
                    .font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 4)
                if !cleanup.isEmpty {
                    header("Text cleanup").padding(.top, 14)
                    if !settings.notice.isEmpty { NoticeRow(text: settings.notice) { settings.notice = "" }.card() }
                    Toggle(isOn: Binding(get: { settings.cleanupEnabled }, set: { on in Task { await settings.setCleanup(on) } })) { RowTitle(title: "Use Text Cleanup", symbol: "sparkles") }
                        .disabled(settings.busy)
                        .card()
                        .accessibilityIdentifier("models.useCleanup")
                    ForEach(cleanup, id: \.id) { ModelCard(entry: $0, model: model, settings: settings) }
                    Text("Cleanup uses \(systemModelName) when this \(deviceKind) has one. If not, it uses the cleanup model you chose here.")
                        .font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 4)
                }
                header("Meetings").padding(.top, 14)
                SpeakerCard(notes: notes)
                NavigationLink(value: Route.storage) { CardRow(title: "Storage", symbol: "internaldrive", detail: "Delete downloaded models and recordings") }
                    .buttonStyle(CardPress())
                    .accessibilityIdentifier("models.storage")
                    .padding(.top, 14)
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 16)
        }
        .scrollEdgeFade()
        .background(Color(.systemGroupedBackground))
        .navigationTitle("Models")
        .navigationBarTitleDisplayMode(.large)
        .toolbarVisibility(.hidden, for: .tabBar)
        .onAppear {
            first = [model.selectedModel, model.selectedCleanupModel]
            fold()
        }
        .refreshable { await model.refresh() }
        .task {
            await model.refresh()
            // The list was still empty when the page opened.
            if folded.isEmpty { fold() }
        }
    }

    private func fold() { folded = Set(foldedPacks(model.models, selected: model.selectedModel).map(\.id)) }

    private func header(_ title: String) -> some View {
        Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
            .padding(.horizontal, 4).accessibilityAddTraits(.isHeader)
    }
}

/// The TinyASR packs for languages the person has not asked for: not downloaded, not in use, and not recommended.
func foldedPacks(_ models: [Model], selected: String) -> [Model] {
    models.filter { $0.id.hasPrefix("tinyasr-") && $0.status == .missing && !$0.recommended && $0.id != selected }
}

/// The model that tells apart who speaks.
private struct SpeakerCard: View {
    let notes: NotesModel

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Text("Speaker labels").font(.headline)
                Spacer(minLength: 8)
                Group {
                    if notes.speakersReady {
                        Image(systemName: "checkmark.circle.fill").font(.system(size: 28)).foregroundStyle(.tint).frame(width: 44, height: 44).accessibilityLabel("Downloaded")
                    } else if notes.speakerDownload != nil {
                        ProgressView().frame(width: 44, height: 44)
                    } else {
                        GlyphButton(symbol: "arrow.down.circle", label: "Download speaker labels") { Task { await notes.downloadSpeakers() } }
                            .accessibilityIdentifier("models.download.speakers")
                    }
                }
                .padding(.vertical, -11).padding(.trailing, -8)
            }
            Text("Shows who said what in a meeting. You can give each voice a name.").font(.subheadline).foregroundStyle(.secondary)
            if let done = notes.speakerDownload {
                ProgressView(value: done).padding(.top, 8)
            } else {
                Text(sizeLabel(SpeakerModel.bytes)).font(.footnote).foregroundStyle(.secondary).padding(.top, 8)
            }
            if !notes.speakerNotice.isEmpty { NoticeRow(text: notes.speakerNotice) { notes.speakerNotice = "" }.padding(.top, 8) }
        }
        .card()
    }
}

/// One model. The trailing button is 28 pt with a 44 pt touch area, centered on the name line.
private struct ModelCard: View {
    let entry: Model
    let model: ModelsModel
    let settings: SettingsModel
    @State private var deleting = false

    private var info: ModelDetails? { model.details[entry.id] }
    private var system: Bool { entry.kind == .systemCleanup }
    private var active: Bool { model.downloading == entry.id }
    private var ready: Bool { entry.status == .ready }
    private var inUse: Bool { ready && entry.id == (entry.kind == .cleanup ? model.selectedCleanupModel : model.selectedModel) }
    private var idle: Bool { !model.busy && model.downloading == nil }
    private var systemReady: Bool { settings.cleanupEnabled && settings.systemAvailable }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .center, spacing: 8) {
                Text(system ? systemModelName : entry.name).font(.headline)
                    .accessibilityIdentifier("\(entry.kind == .cleanup ? "models.cleanup" : "models").\(inUse ? "selected" : "row")")
                Spacer(minLength: 8)
                trailing.padding(.vertical, -11).padding(.trailing, -8)
            }
            Text(blurb).font(.subheadline).foregroundStyle(.secondary)
            footer.padding(.top, 8)
        }
        .card()
        .contentShape(Rectangle())
        .onTapGesture { if ready && !inUse && idle && !system { Task { await model.select(entry.id) } } }
        .contextMenu {
            if !system && entry.status != .missing && idle {
                Button("Delete", systemImage: "trash", role: .destructive) { deleting = true }
            }
        }
        .confirmationDialog("Delete \(entry.name)?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { Task { await model.delete(entry.id) } }
        } message: { Text("You can download it again.") }
        .accessibilityElement(children: .contain)
    }

    private var blurb: String {
        if system { return "Built into this \(deviceKind)" }
        // The descriptions are shared with the desktop app, which speaks of computers.
        let about = (info?.description ?? (entry.kind == .cleanup ? "Text cleanup" : speechPurpose(entry))).replacing("computer", with: deviceKind)
        return entry.recommended ? "Recommended. \(about)" : about
    }

    @ViewBuilder private var footer: some View {
        if active {
            DownloadLines(download: model.download)
        } else if system {
            // Always there, so the switch above moves nothing.
            Text(systemModelProblem() ?? (settings.cleanupEnabled ? "On" : "Off. Turn on Use Text Cleanup above."))
                .font(.footnote).foregroundStyle(.secondary)
        } else if entry.status == .damaged {
            Text("\(sizeLabel(entry.bytes)) \u{B7} Damaged. Download it again.").font(.footnote).foregroundStyle(.red)
        } else if entry.status == .needsVerification {
            Text("\(sizeLabel(entry.bytes)) \u{B7} Not verified. Tap the shield to verify.").font(.footnote).foregroundStyle(.secondary)
        } else {
            // Large text takes a second line, and then a third.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 14) { meters; Spacer(minLength: 4); size }
                VStack(alignment: .trailing, spacing: 4) { HStack(spacing: 14) { meters; Spacer(minLength: 0) }; size }
                VStack(alignment: .leading, spacing: 4) { meters; size }
            }
        }
    }

    @ViewBuilder private var meters: some View {
        if let info {
            Meter(title: "Accuracy", level: Int(info.accuracy))
            Meter(title: "Speed", level: Int(info.speed))
        }
    }

    private var size: some View { Text(sizeLabel(entry.bytes)).font(.footnote).foregroundStyle(.secondary).fixedSize() }

    @ViewBuilder private var trailing: some View {
        if system {
            if systemReady { Image(systemName: "checkmark.circle.fill").font(.system(size: 28)).foregroundStyle(.tint).frame(width: 44, height: 44).accessibilityLabel("On") }
        } else if active {
            CancelDownloadButton(download: model.download) { model.cancelDownload() }
        } else if ready {
            GlyphButton(symbol: "checkmark.circle.fill", label: inUse ? "In use" : "Use \(entry.name)", color: inUse ? .accentColor : Color(.tertiaryLabel)) {
                if !inUse { Task { await model.select(entry.id) } }
            }
            .disabled(!idle)
            .accessibilityIdentifier(inUse ? "models.inuse.\(entry.id)" : "models.select.\(entry.id)")
        } else if entry.status == .needsVerification {
            GlyphButton(symbol: "checkmark.shield", label: "Verify \(entry.name)") { Task { await model.verify(entry.id) } }
                .disabled(!idle)
                .accessibilityIdentifier("models.verify.\(entry.id)")
        } else {
            GlyphButton(symbol: "arrow.down.circle", label: "Download \(entry.name)", color: entry.status == .damaged ? .red : .accentColor) { Task { await model.download(entry.id) } }
                .disabled(model.downloading != nil)
                .accessibilityIdentifier("models.download.\(entry.id)")
        }
    }
}

/// Five dots after a word: how many are filled is the model's rating from 1 to 5.
private struct Meter: View {
    let title: String
    let level: Int

    var body: some View {
        HStack(spacing: 6) {
            // A row shares its width out evenly at first, and would break the word though it has room.
            Text(title).font(.footnote).foregroundStyle(.secondary).fixedSize()
            HStack(spacing: 3) {
                ForEach(1...5, id: \.self) { Circle().fill($0 <= level ? Color.secondary : Color(.quaternaryLabel)).frame(width: 5, height: 5) }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(title) \(level) of 5")
    }
}

/// A 28 pt ring that fills as the file arrives, with a stop square for "cancel". No fraction spins.
struct ProgressRing: View {
    let fraction: Double?

    var body: some View {
        ZStack {
            Circle().stroke(Color.accentColor.opacity(0.25), lineWidth: 3)
            // Two views, so the turning ends when there is something to measure.
            if let fraction { RingArc(length: fraction) } else { RingArc(length: 0.28, turns: true) }
            RoundedRectangle(cornerRadius: 2).fill(Color.accentColor).frame(width: 9, height: 9)
        }
        .frame(width: 28, height: 28)
    }
}

private struct RingArc: View {
    let length: Double
    var turns = false
    @State private var turned = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Circle().trim(from: 0, to: length).stroke(Color.accentColor, style: StrokeStyle(lineWidth: 3, lineCap: .round))
            .rotationEffect(.degrees(turned ? 270 : -90))
            .onAppear { if turns && !reduceMotion { withAnimation(.linear(duration: 1).repeatForever(autoreverses: false)) { turned = true } } }
    }
}
