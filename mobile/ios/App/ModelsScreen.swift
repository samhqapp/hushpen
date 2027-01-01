import SwiftUI

struct ModelsScreen: View {
    let model: ModelsModel
    let settings: SettingsModel
    /// The models in use when the page opened. A choice moves no card under the finger.
    @State private var first: Set<String> = []
    @State private var choosing = false

    /// There is a TinyASR pack for each group of languages. They share one card, and a sheet has them all.
    private var packs: [Model] { model.models.filter(\.isPack) }
    private var front: Model? { frontPack(packs, selected: model.selectedModel) }
    private var speech: [Model] { ordered { $0.kind == .speech && (!$0.isPack || $0.id == front?.id) } }
    private var cleanup: [Model] { ordered { $0.kind == .systemCleanup } + ordered { $0.kind == .cleanup } }

    /// The one in use, the recommended one, then the others.
    private func ordered(_ include: (Model) -> Bool) -> [Model] {
        // The card of the packs keeps its place when another pack comes into use.
        let packUsed = first.contains { $0.hasPrefix(Model.packPrefix) }
        func wasUsed(_ entry: Model) -> Bool { entry.isPack ? packUsed : first.contains(entry.id) }
        let packRecommended = packs.contains(where: \.recommended)
        func recommended(_ entry: Model) -> Bool { entry.isPack ? packRecommended : entry.recommended }
        let all = model.models.filter(include), used = all.filter(wasUsed), rest = all.filter { !wasUsed($0) }
        return used + rest.filter(recommended) + rest.filter { !recommended($0) }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                if !model.notice.isEmpty { NoticeRow(text: model.notice) { model.notice = "" }.card().accessibilityIdentifier("models.notice") }
                header("Speech to text")
                if speech.isEmpty { Text("No models are available.").foregroundStyle(.secondary).card() }
                let packs = packs
                // The packs have one place in the list, so the card stays when its pack changes.
                ForEach(speech, id: \.place) { entry in
                    if entry.isPack && packs.count > 1 {
                        PacksCard(front: entry, others: packs.filter { $0.id != entry.id }, model: model, settings: settings) { choosing = true }
                    } else {
                        ModelCard(entry: entry, model: model, settings: settings)
                    }
                }
                tooLarge(.speech)
                Text("Tap a downloaded model to use it for the keyboard.")
                    .font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 4)
                if !cleanup.isEmpty || model.tooLarge.contains(where: { $0.kind == .cleanup }) {
                    header("Text cleanup").padding(.top, 14)
                    if !settings.notice.isEmpty { NoticeRow(text: settings.notice) { settings.notice = "" }.card() }
                    Toggle(isOn: Binding(get: { settings.cleanupEnabled }, set: { on in Task { await settings.setCleanup(on) } })) { RowTitle(title: "Use Text Cleanup", symbol: "sparkles") }
                        .disabled(settings.busy)
                        .card()
                        .accessibilityIdentifier("models.useCleanup")
                    ForEach(cleanup, id: \.id) { ModelCard(entry: $0, model: model, settings: settings) }
                    tooLarge(.cleanup)
                    Text("Cleanup uses \(systemModelName) when this \(deviceKind) has one. If not, it uses the cleanup model you chose here. Kirinki Edit goes first for English.")
                        .font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 4)
                }
                NavigationLink(value: Route.storage) { CardRow(title: "Storage", symbol: "internaldrive", detail: "Delete downloaded models") }
                    .buttonStyle(CardPress())
                    .accessibilityIdentifier("models.storage")
                    .padding(.top, 14)
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 16)
        }
        .scrollEdgeFade(over: Color(.systemGroupedBackground))
        .background(Color(.systemGroupedBackground))
        .navigationTitle("Models")
        .navigationBarTitleDisplayMode(.large)
        .toolbarVisibility(.hidden, for: .tabBar)
        .onAppear { first = [model.selectedModel, model.selectedCleanupModel] }
        .refreshable { await model.refresh() }
        .task { await model.refresh() }
        .sheet(isPresented: $choosing) { PacksSheet(model: model) }
    }

    /// The models this phone is too small for: gray, last, and without a button.
    private func tooLarge(_ kind: ModelKind) -> some View {
        let all = model.tooLarge.filter { $0.kind == kind }
        // One card stands for all packs here too.
        let pack = all.first { $0.id.hasPrefix(Model.packPrefix) }?.id
        return ForEach(all.filter { !$0.id.hasPrefix(Model.packPrefix) || $0.id == pack }, id: \.id) { entry in
            VStack(alignment: .leading, spacing: 4) {
                Group {
                    Text(entry.id == pack ? "TinyASR" : entry.name).font(.headline)
                    if !entry.description.isEmpty { Text(entry.description.replacing("computer", with: deviceKind)).font(.subheadline).foregroundStyle(.secondary) }
                }
                .opacity(0.5)
                Text("Needs an \(deviceKind) with \(entry.memoryGb) GB of memory").font(.footnote).foregroundStyle(.secondary).padding(.top, 8)
            }
            .card()
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("models.large.\(entry.id)")
        }
    }

    private func header(_ title: String) -> some View {
        Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
            .padding(.horizontal, 4).accessibilityAddTraits(.isHeader)
    }
}

extension Model {
    static let packPrefix = "tinyasr-"
    /// One of the TinyASR packs, which have one place together on the page.
    var isPack: Bool { id.hasPrefix(Self.packPrefix) }
    fileprivate var place: String { isPack ? Self.packPrefix : id }
    /// "Spanish" for "TinyASR Spanish".
    fileprivate var packName: String { name.replacing("TinyASR ", with: "", maxReplacements: 1) }
}

/// The TinyASR pack that stands for all of them: the one in use, else the recommended one, else one that is here.
func frontPack(_ packs: [Model], selected: String) -> Model? {
    packs.first { $0.id == selected && $0.status == .ready } ?? packs.first(where: \.recommended) ?? packs.first { $0.status == .ready } ?? packs.first
}

/// The pack in use or the recommended one, and under a faint line the row that opens all packs.
private struct PacksCard: View {
    let front: Model
    let others: [Model]
    let model: ModelsModel
    let settings: SettingsModel
    let open: () -> Void

    /// One of the other packs, while it arrives.
    private var loading: Model? { others.first { model.downloads[$0.id] != nil } }

    var body: some View {
        VStack(spacing: 0) {
            ModelCard(entry: front, model: model, settings: settings, joined: true)
            FadedDivider().padding(.vertical, RowPress.inset)
            ZStack(alignment: .trailing) {
                Button(action: open) {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("More language packs")
                            Text(line).font(.footnote).monospacedDigit().foregroundStyle(.secondary).lineLimit(1)
                        }
                        Spacer(minLength: 8)
                        if loading != nil {
                            // Keeps the room of the button that lies over it.
                            Color.clear.frame(width: 28, height: 1)
                        } else {
                            Text(others.count.formatted()).foregroundStyle(.secondary)
                            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Color(.tertiaryLabel)).accessibilityHidden(true)
                        }
                    }
                    .padding(.horizontal, 12).padding(.vertical, 8)
                }
                .buttonStyle(RowPress())
                .accessibilityIdentifier("models.packs")
                if let loading, let state = model.downloads[loading.id] { CancelDownloadButton(download: state) { model.cancelDownload(loading.id) }.padding(.trailing, 4) }
            }
        }
        .card(padding: RowPress.inset)
    }

    private var line: String {
        if let loading, let state = model.downloads[loading.id] { return "\(loading.packName): \(state.text)" }
        return others.prefix(3).map(\.packName).joined(separator: ", ") + (others.count > 3 ? " and more" : "")
    }
}

/// Every TinyASR pack with its languages. The downloaded ones come first.
private struct PacksSheet: View {
    let model: ModelsModel
    /// Taken once, so no row moves under the finger.
    @State private var order: [String] = []
    @Environment(\.dismiss) private var dismiss

    private var packs: [Model] {
        // The core has a Dictionary too.
        let places = Swift.Dictionary(uniqueKeysWithValues: order.enumerated().map { ($1, $0) })
        return model.models.filter(\.isPack).sorted { places[$0.id, default: .max] < places[$1.id, default: .max] }
    }

    var body: some View {
        NavigationStack {
            List {
                if !model.notice.isEmpty { Section { NoticeRow(text: model.notice) { model.notice = "" } } }
                Section { ForEach(packs, id: \.id) { PackRow(entry: $0, model: model) } } footer: {
                    Text("Each pack is a TinyASR speech model for these languages.")
                }
            }
            .scrollEdgeFade(over: Color(.systemGroupedBackground))
            .background(Color(.systemGroupedBackground))
            .navigationTitle("Language packs")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() }.accessibilityIdentifier("packs.close") }
            }
        }
        .presentationDetents([.medium, .large])
        .onAppear {
            let selected = model.selectedModel
            func rank(_ entry: Model) -> Int { entry.status == .ready ? (entry.id == selected ? 0 : 1) : entry.recommended ? 2 : 3 }
            order = model.models.filter(\.isPack).sorted { (rank($0), $0.packName) < (rank($1), $1.packName) }.map(\.id)
        }
    }
}

/// One pack: its languages, its size or how far it is, and the button of a model card.
private struct PackRow: View {
    let entry: Model
    let model: ModelsModel
    @State private var deleting = false

    private var ready: Bool { entry.status == .ready }
    private var inUse: Bool { ready && entry.id == model.selectedModel }
    private var idle: Bool { !model.busy && model.downloads[entry.id] == nil }

    var body: some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.packName)
                // Many packs are named after their only language, which needs no second line.
                if let languages = model.languages[entry.id], !languages.isEmpty, languages != [entry.packName] { Text(languages.joined(separator: ", ")).font(.subheadline).foregroundStyle(.secondary) }
                Text(line).font(.footnote).monospacedDigit().foregroundStyle(entry.status == .damaged ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
            }
            Spacer(minLength: 8)
            if ready {
                GlyphButton(symbol: "trash", label: "Delete \(entry.name)", size: 17, color: .secondary) { deleting = true }
                    .disabled(!idle)
                    .accessibilityIdentifier("packs.delete.\(entry.id)")
                    .confirmationDialog("Delete \(entry.name)?", isPresented: $deleting, titleVisibility: .visible) {
                        Button("Delete", role: .destructive) { Task { await model.delete(entry.id) } }
                    } message: { Text("You can download it again.") }
            }
            ModelButton(entry: entry, inUse: inUse, model: model)
        }
        .padding(.trailing, -8)
        .contentShape(Rectangle())
        .onTapGesture { if ready && !inUse && idle { Task { await model.select(entry.id) } } }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("packs.\(entry.id)")
    }

    private var line: String {
        if let state = model.downloads[entry.id] { return state.text }
        if let failure = model.failures[entry.id] { return failure }
        let size = sizeLabel(entry.bytes)
        switch entry.status {
        case .damaged: return "\(size) \u{B7} Damaged. Download it again."
        case .needsVerification: return "\(size) \u{B7} Not verified. Tap the shield to verify."
        default: return entry.recommended ? "\(size) \u{B7} Recommended" : size
        }
    }
}

/// Downloads, cancels, verifies or uses a model: 28 pt with a 44 pt touch area.
private struct ModelButton: View {
    let entry: Model
    let inUse: Bool
    let model: ModelsModel

    private var idle: Bool { !model.busy && model.downloads[entry.id] == nil }

    var body: some View {
        if let state = model.downloads[entry.id] {
            CancelDownloadButton(download: state) { model.cancelDownload(entry.id) }
        } else if entry.status == .ready {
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
                .accessibilityIdentifier("models.download.\(entry.id)")
        }
    }
}

/// One model. The trailing button is centered on the name line.
private struct ModelCard: View {
    let entry: Model
    let model: ModelsModel
    let settings: SettingsModel
    /// It is a part of a larger card, which has the background.
    var joined = false
    @State private var deleting = false

    private var info: ModelDetails? { model.details[entry.id] }
    private var system: Bool { entry.kind == .systemCleanup }
    private var ready: Bool { entry.status == .ready }
    private var inUse: Bool { ready && entry.id == (entry.kind == .cleanup ? model.selectedCleanupModel : model.selectedModel) }
    private var idle: Bool { !model.busy && model.downloads[entry.id] == nil }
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
        .padding(joined ? 16 - RowPress.inset : 16)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .background(joined ? .clear : Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 24, style: .continuous))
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
        if let state = model.downloads[entry.id] {
            DownloadLines(download: state)
        } else if let failure = model.failures[entry.id] {
            Text(failure).font(.footnote).foregroundStyle(.red)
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
        } else {
            ModelButton(entry: entry, inUse: inUse, model: model)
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
