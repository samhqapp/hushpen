import SwiftUI
import UIKit

enum Route: Hashable {
    case models, storage, licenses
}

/// The opening page: the week's numbers fixed at the top, and under them the latest dictations. The newest one is at the
/// bottom, near the thumb, as in Messages. What is still missing before dictation works comes last, where the page opens.
struct HomeScreen: View {
    let runtime: PhoneRuntime
    let showStats: () -> Void
    let showHistory: () -> Void
    let showModels: () -> Void
    let practice: (() -> Void)?
    @State private var quickSettings = false
    /// Counts the taps on Stop, for the tap under the finger: the button is gone by then.
    @State private var stopped = 0
    @State private var position = ScrollPosition(edge: .bottom)
    /// The dictation that shows its buttons. Only one at a time.
    @State private var opened: String?
    /// The page is higher than it is wide.
    @State private var upright = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ScaledMetric private var iconWidth = 24.0

    private var onboarding: OnboardingModel { runtime.onboarding }
    private var models: ModelsModel { runtime.models }
    private var history: HistoryModel { runtime.history }

    private var speech: [Model] { models.models.filter { $0.kind == .speech } }
    private var current: Model? { speech.first { $0.id == models.selectedModel } ?? speech.first { $0.recommended } }
    private var motion: Animation? { reduceMotion ? nil : .snappy(duration: 0.2) }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                if !history.recent.isEmpty { thread }
                // Without a speech model, a message about models says why. With one, it belongs to the Models page.
                // That the settings were reset or the speech model changed has to show in any case.
                if !models.speechReady || runtime.repository.settingsDamaged || runtime.repository.speechMoved { notice(models.notice) { models.notice = "" } }
                notice(history.notice) { history.notice = "" }
                notice(runtime.notes.notice) { runtime.notes.notice = "" }
                ForEach(runtime.notes.rescued) { SavedRecordingCard(recording: $0, notes: runtime.notes, speechReady: models.speechReady) }
                if !onboarding.setupDone || !models.speechReady { setup }
                if history.loaded && history.recent.isEmpty { FirstDictation(practice: practice) }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .animation(motion, value: onboarding.setupDone)
        }
        .defaultScrollAnchor(.bottom)
        // A list shorter than the page starts under the numbers.
        .defaultScrollAnchor(.top, for: .alignment)
        .scrollPosition($position)
        .scrollEdgeFade(over: Color(.systemGroupedBackground))
        .safeAreaInset(edge: .top, spacing: 0) { WeekNumbers(history: history, upright: upright, showStats: showStats).padding(.horizontal, 16).padding(.top, 4) }
        .background(Color(.systemGroupedBackground))
        // Outside the numbers, so their own height does not count.
        .onGeometryChange(for: Bool.self) { $0.size.height > $0.size.width } action: { upright = $0 }
        .navigationTitle("Home")
        .toolbarTitleDisplayMode(.inlineLarge)
        .toolbar {
            // The orange dot of iOS leads here, so the way to turn the microphone off is the first thing in sight.
            if runtime.dictation.microphoneOn {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Stop Microphone", systemImage: "stop.fill") {
                        runtime.dictation.stopMicrophone()
                        stopped += 1
                    }
                    .buttonStyle(.glassProminent)
                    .tint(.coral)
                    .accessibilityIdentifier("home.stopMicrophone")
                }
                ToolbarSpacer(.fixed, placement: .topBarTrailing)
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button("Quick Settings", systemImage: "slider.horizontal.3") { quickSettings = true }
                    .accessibilityIdentifier("home.quickSettings")
            }
        }
        .sensoryFeedback(.impact(weight: .light), trigger: stopped)
        .sheet(isPresented: $quickSettings) {
            QuickSettingsScreen(settings: runtime.settings, onboarding: onboarding, speechName: models.speechReady ? current?.name : nil) {
                quickSettings = false
                showModels()
            }
        }
        // The history comes after the page, and a new dictation is what the person came to see.
        .onChange(of: history.recent.first?.id) { position.scrollTo(edge: .bottom) }
        .task {
            onboarding.refresh()
            await models.refresh()
            await history.refresh()
        }
    }

    @ViewBuilder private func notice(_ text: String, close: @escaping () -> Void) -> some View {
        if !text.isEmpty { NoticeRow(text: text, close: close).card() }
    }

    /// The last two days with a dictation, the oldest first. History has all of them.
    @ViewBuilder private var thread: some View {
        Button(action: showHistory) { MoreRow(title: "All dictations in History") }
            .buttonStyle(RowPress())
            .card(padding: RowPress.inset)
            .accessibilityIdentifier("home.history")
        ForEach(historyDays(history.recent).prefix(2).reversed(), id: \.day) { group in
            DayHeader(day: group.day)
            VStack(spacing: 0) {
                ForEach(group.entries.reversed()) { entry in
                    if entry.id != group.entries.last?.id { FadedDivider() }
                    TranscriptRow(entry: entry, latest: entry.id == history.recent.first?.id, open: opened == entry.id, history: history) {
                        withAnimation(motion) { opened = opened == entry.id ? nil : entry.id }
                    }
                }
            }
            .card(padding: RowPress.inset)
        }
    }

    /// What is still missing before dictation works: the keyboard, the microphone, a speech model.
    private var setup: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Finish setup").font(.headline).padding(.bottom, 8)
            if !onboarding.keyboardReady { setupRow("Keyboard", "keyboard", onboarding.keyboardAdded ? "Allow Full Access" : "Add", id: "onboarding.keyboard", onboarding.openSettings) }
            if !onboarding.microphoneGranted {
                setupRow("Microphone", "mic", onboarding.microphone == "Not requested" ? "Allow" : "Open Settings", id: "onboarding.microphone") {
                    if onboarding.microphone == "Not requested" { Task { await onboarding.requestMicrophone() } } else { onboarding.openSettings() }
                }
            }
            if !models.speechReady { setupRow("Speech model", "waveform", speechLine, id: "home.speech", showModels) }
        }
        .labelReservedIconWidth(iconWidth)
        .card()
    }

    private func setupRow(_ title: String, _ symbol: String, _ action: String, id: String, _ perform: @escaping () -> Void) -> some View {
        Button(action: perform) {
            HStack {
                RowTitle(title: title, symbol: symbol)
                Spacer(minLength: 8)
                Text(action).foregroundStyle(.tint)
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id)
    }

    private var speechLine: String {
        guard let current else { return "Loading" }
        if let state = models.downloads[current.id] { return state.queued ? "Queued" : state.verifying ? "Checking" : "Downloading \(Int((state.fraction ?? 0) * 100))%" }
        switch current.status {
        // Downloaded, but no model is chosen.
        case .ready: return "Choose"
        case .needsVerification: return "Not verified"
        case .damaged: return "Damaged"
        default: return "Download"
        }
    }
}

/// This week in one row that opens in place to the rings. An upright iPad has room for them, so there they are always open. A view of its own, so the numbers are counted again only when the history changes.
private struct WeekNumbers: View {
    let history: HistoryModel
    let upright: Bool
    let showStats: () -> Void
    @AppStorage("typingSpeed") private var typingSpeed = 40
    @State private var numbersOpen = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var type
    @Environment(\.verticalSizeClass) private var height
    @Environment(\.horizontalSizeClass) private var width

    /// The open numbers stay above the list, so they need room for both. Without it, a tap opens Stats.
    private var numbersFit: Bool { height != .compact && !type.isAccessibilitySize }
    private var alwaysOpen: Bool { upright && width == .regular && numbersFit }
    private var motion: Animation? { reduceMotion ? nil : .snappy(duration: 0.2) }

    var body: some View {
        let summary = StatsSummary(activity: history.activity, range: .week, typingSpeed: typingSpeed)
        let open = numbersOpen && numbersFit
        return VStack(spacing: 0) {
            if alwaysOpen {
                words(summary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12).padding(.top, 10)
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("home.words")
                rings(summary, size: 144, across: true)
            } else {
                folded(summary, open: open)
                if open { rings(summary, size: 128).transition(.opacity) }
            }
        }
        .card(padding: RowPress.inset)
        .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
    }

    private func words(_ summary: StatsSummary) -> some View {
        let saved = durationParts(summary.savedSeconds)
        return VStack(alignment: .leading, spacing: 0) {
            Text(wordCount(UInt32(summary.words))).font(.headline)
            Text("this week \u{B7} \(saved.value) \(saved.unit) saved").font(.subheadline).foregroundStyle(.secondary)
        }
    }

    private func folded(_ summary: StatsSummary, open: Bool) -> some View {
        Button {
            if numbersFit { withAnimation(motion) { numbersOpen.toggle() } } else { showStats() }
        } label: {
            HStack(spacing: 12) {
                SmallRings(summary: summary)
                words(summary)
                Spacer(minLength: 8)
                Image(systemName: numbersFit ? "chevron.down" : "chevron.right")
                    .font(.footnote.weight(.semibold)).foregroundStyle(Color(.tertiaryLabel))
                    .rotationEffect(.degrees(open ? 180 : 0))
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 12).padding(.vertical, 6)
            .frame(minHeight: 52)
        }
        .buttonStyle(RowPress())
        .accessibilityElement(children: .combine)
        .accessibilityValue(numbersFit ? open ? "Expanded" : "Collapsed" : "")
        .accessibilityHint(numbersFit ? "" : "Opens Stats")
        .accessibilityIdentifier("home.words")
    }

    private func rings(_ summary: StatsSummary, size: CGFloat, across: Bool = false) -> some View {
        VStack(spacing: 6) {
            // The card's spacers center it beside the calendar of Stats. Here they would take the whole page.
            RingsCard(summary: summary, size: size, across: across).fixedSize(horizontal: false, vertical: true).padding(.horizontal, 12).padding(.top, 8)
            Button(action: showStats) { MoreRow(title: "Open Stats") }
                .buttonStyle(RowPress())
                .accessibilityIdentifier("home.stats")
        }
    }
}

/// One dictation in the list on Home. A tap opens it in place, and Copy is always there. The newest one shows all of its
/// text and a larger Copy button.
private struct TranscriptRow: View {
    let entry: HistoryEntry
    let latest: Bool
    let open: Bool
    let history: HistoryModel
    let toggle: () -> Void
    @State private var original = false
    @State private var deleting = false
    @State private var copied = false

    private var shown: String { original && !entry.rawText.isEmpty ? entry.rawText : entry.text }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(action: toggle) {
                VStack(alignment: .leading, spacing: latest ? 4 : 3) {
                    Text(shown)
                        .font(latest ? .title3 : .body)
                        .lineLimit(latest || open ? nil : 2)
                        .multilineTextAlignment(.leading)
                        .padding(.trailing, latest ? 0 : 36)
                    HStack(spacing: 6) {
                        Text(entry.date.formatted(date: .omitted, time: .shortened)).fontWeight(.semibold).fixedSize()
                        Text("Spoke \(spokenLabel(entry.spokenMs)) \u{B7} \(wordCount(entry.words))").foregroundStyle(.secondary).lineLimit(1)
                        Spacer(minLength: 0)
                        // Keeps the room of the button that lies over it.
                        if latest { CopyPill(copied: copied) {}.hidden() } else { Color.clear.frame(width: 32, height: 1) }
                    }
                    .font(.footnote)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.leading, 12).padding(.trailing, latest ? 6 : 12)
                .padding(.top, 12).padding(.bottom, latest ? 6 : 12)
            }
            .buttonStyle(RowPress())
            .accessibilityElement(children: .combine)
            .accessibilityValue(open ? "Expanded" : "Collapsed")
            .accessibilityIdentifier(latest ? "home.latest" : "home.dictation")
            .overlay(alignment: .bottomTrailing) {
                if latest {
                    CopyPill(copied: copied, action: copy).padding(6)
                } else {
                    GlyphButton(symbol: copied ? "checkmark" : "doc.on.doc", label: "Copy", size: 16, action: copy)
                }
            }
            if open { more.transition(.opacity) }
        }
        .clipped()
        .contextMenu {
            Button("Copy", systemImage: "doc.on.doc", action: copy)
            ShareLink(item: shown)
            Button("Delete", systemImage: "trash", role: .destructive) { deleting = true }
        }
        .sensoryFeedback(.success, trigger: copied) { _, now in now }
        .confirmationDialog("Delete this dictation?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { Task { await history.delete(entry.id) } }
        } message: { Text("It is removed from this \(deviceKind).") }
        .onChange(of: open) { if !open { original = false } }
    }

    private var more: some View {
        VStack(spacing: 4) {
            if !entry.rawText.isEmpty {
                Picker("Version", selection: $original) {
                    Text("Cleaned up").tag(false)
                    Text("Original").tag(true)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 12).padding(.top, 4)
            }
            HStack(spacing: 0) {
                ShareLink(item: shown) { glyph("square.and.arrow.up") }.accessibilityLabel("Share")
                NavigationLink(value: entry) { glyph("info.circle") }.accessibilityLabel("Details").accessibilityIdentifier("home.details")
                Button { deleting = true } label: { glyph("trash") }.accessibilityLabel("Delete")
            }
            .buttonStyle(RowPress())
        }
    }

    private func glyph(_ symbol: String) -> some View {
        Image(systemName: symbol).font(.system(size: 17)).foregroundStyle(.secondary).frame(maxWidth: .infinity, minHeight: 44)
    }

    private func copy() {
        UIPasteboard.general.string = shown
        copied = true
        Task { try? await Task.sleep(for: .seconds(1.5)); copied = false }
    }
}

/// Copy with its name, for the newest dictation. "Copied" takes the same room, so nothing beside it moves.
private struct CopyPill: View {
    let copied: Bool
    let action: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Button(action: action) {
            // "Copied" is the wider one. It holds the room, and what shows sits in the middle of it.
            ZStack {
                face(copied: true).hidden()
                face(copied: copied)
            }
            .font(.callout.weight(.medium))
            .foregroundStyle(.tint)
            .padding(.leading, 13).padding(.trailing, 16)
            .frame(minHeight: 44)
            .background(.tint.opacity(0.12), in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(CardPress())
        .fixedSize()
        .animation(.easeOut(duration: 0.15), value: copied)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(copied ? "Copied" : "Copy")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { action() }
        .accessibilityIdentifier("home.copy")
    }

    private func face(copied: Bool) -> some View {
        HStack(spacing: 7) {
            Image(systemName: copied ? "checkmark" : "doc.on.doc").contentTransition(.symbolEffect(.replace)).frame(width: 20)
            ZStack(alignment: .leading) {
                word("Copy", shows: !copied)
                word("Copied", shows: copied)
            }
        }
    }

    /// The word that does not show takes no width, so it does not push the other one off center.
    private func word(_ text: String, shows: Bool) -> some View {
        Text(text).fixedSize().opacity(shows ? 1 : 0).blur(radius: shows || reduceMotion ? 0 : 4)
            .frame(width: shows ? nil : 0, alignment: .leading)
    }
}

/// The recording of a dictation that ended without text. It goes to History once the text is there.
private struct SavedRecordingCard: View {
    let recording: Note
    let notes: NotesModel
    let speechReady: Bool
    @State private var deleting = false

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                RowTitle(title: "Saved recording, \(spokenLabel(UInt64(recording.seconds * 1000)))", symbol: "waveform", detail: detail)
                Spacer(minLength: 0)
                if recording.state == .waiting && speechReady { ProgressView() }
            }
            if recording.state == .failed {
                HStack(spacing: 20) {
                    Button("Try Again") { notes.retry(recording.id) }.accessibilityIdentifier("home.retryRecording")
                    Button("Delete", role: .destructive) { deleting = true }.foregroundStyle(.red)
                }
                .buttonStyle(.borderless)
                .frame(minHeight: 44)
            }
        }
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("home.savedRecording")
        .confirmationDialog("Delete this recording?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { notes.delete(recording.id) }
        } message: { Text("It has no text yet. It is removed from this \(deviceKind).") }
    }

    private var detail: String {
        if recording.state == .failed { return "Hushpen could not turn it into text." }
        return speechReady ? "Turning it into text" : "Download a speech model to get its text."
    }
}

/// A row inside a card. The fill under the finger follows the card's corners: 24 pt less the 4 pt around it.
struct RowPress: ButtonStyle {
    static let inset: CGFloat = 4

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: 24 - Self.inset, style: .continuous)
        configuration.label
            .contentShape(shape)
            .background(Color(.tertiarySystemFill).opacity(configuration.isPressed ? 1 : 0), in: shape)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

/// The label of a row that leads to another page.
private struct MoreRow: View {
    let title: String

    var body: some View {
        HStack {
            Text(title).foregroundStyle(.tint)
            Spacer(minLength: 8)
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Color(.tertiaryLabel)).accessibilityHidden(true)
        }
        .padding(.horizontal, 12)
        .frame(minHeight: 48)
    }
}

/// A card that gives way under the finger.
struct CardPress: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && !reduceMotion ? 0.98 : 1)
            .brightness(configuration.isPressed ? -0.04 : 0)
            .animation(.snappy(duration: 0.18), value: configuration.isPressed)
    }
}
