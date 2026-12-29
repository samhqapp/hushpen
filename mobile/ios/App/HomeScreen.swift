import SwiftUI

enum Route: Hashable {
    case models, storage, licenses
}

/// The opening page: what is still missing, the two recordings one can start, the latest dictations, and the rings of
/// this week.
struct HomeScreen: View {
    let runtime: PhoneRuntime
    let showStats: () -> Void
    let showHistory: () -> Void
    let showModels: () -> Void
    let practice: (() -> Void)?
    let record: (Note.Kind) -> Void
    @AppStorage("typingSpeed") private var typingSpeed = 40
    @State private var quickSettings = false
    /// Counts the taps on Stop, for the tap under the finger: the button is gone by then.
    @State private var stopped = 0
    @Environment(\.horizontalSizeClass) private var width
    @ScaledMetric private var iconWidth = 24.0

    private var onboarding: OnboardingModel { runtime.onboarding }
    private var models: ModelsModel { runtime.models }
    private var history: HistoryModel { runtime.history }

    private var speech: [Model] { models.models.filter { $0.kind == .speech } }
    private var current: Model? { speech.first { $0.id == models.selectedModel } ?? speech.first { $0.recommended } }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                // Without a speech model, a message about models says why. With one, it belongs to the Models page.
                // That the settings were reset or the speech model changed has to show in any case.
                if !models.speechReady || runtime.repository.settingsDamaged || runtime.repository.speechMoved { notice(models.notice) { models.notice = "" } }
                notice(history.notice) { history.notice = "" }
                notice(runtime.notes.notice) { runtime.notes.notice = "" }
                if !onboarding.setupDone || !models.speechReady { setup }
                HStack(spacing: 12) { actions }
                // All of it at once, so nothing moves when the history is read.
                if history.loaded || !history.notice.isEmpty {
                    recent
                    rings
                    if !history.activity.isEmpty, let practice {
                        Button(action: practice) { CardRow(title: "Try Dictation", symbol: "character.cursor.ibeam", detail: "Opens a text field in Hushpen") }
                            .buttonStyle(CardPress())
                            .accessibilityIdentifier("home.practice")
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 16)
            .animation(.snappy(duration: 0.25), value: onboarding.setupDone)
        }
        .scrollEdgeFade()
        .background(Color(.systemGroupedBackground))
        .navigationTitle("Home")
        .toolbarTitleDisplayMode(.large)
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
        .task {
            onboarding.refresh()
            await models.refresh()
            await history.refresh()
        }
    }

    @ViewBuilder private func notice(_ text: String, close: @escaping () -> Void) -> some View {
        if !text.isEmpty { NoticeRow(text: text, close: close).card() }
    }

    @ViewBuilder private var recent: some View {
        HStack {
            Text("Recent").font(.title3.bold()).accessibilityAddTraits(.isHeader)
            Spacer()
            if !history.entries.isEmpty { Button("See All", action: showHistory).font(.body) }
        }
        .padding(.horizontal, 4).padding(.top, 12)
        // The entries follow the search on History. The activity is all there is.
        if history.activity.isEmpty { FirstDictation(practice: practice) }
        ForEach(history.entries.prefix(3)) { HistoryCard(entry: $0) }
    }

    private var rings: some View {
        Button(action: showStats) {
            VStack(alignment: .leading, spacing: 14) {
                CardHeader(symbol: "chart.bar.fill", title: "This week", trailing: "Stats")
                RingsCard(summary: StatsSummary(activity: history.activity, range: .week, typingSpeed: typingSpeed), size: width == .regular ? 184 : 148)
            }
            .card()
            .contentShape(Rectangle())
        }
        .buttonStyle(CardPress())
        .accessibilityElement(children: .combine)
        .accessibilityHint("Opens Stats")
        .accessibilityIdentifier("home.words")
    }

    @ViewBuilder private var actions: some View {
        RecordCard(title: "Voice Note", detail: "Record yourself and get the text", symbol: "mic.fill", id: "home.note") { record(.note) }
        RecordCard(title: "Meeting", detail: "Record a meeting and get the text", symbol: "person.2.fill", id: "home.meeting") { record(.meeting) }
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
        if models.downloading == current.id { return models.verifying ? "Verifying" : "Downloading \(models.total > 0 ? Int(Double(models.progress) / Double(models.total) * 100) : 0)%" }
        switch current.status {
        // Downloaded, but no model is chosen.
        case .ready: return "Choose"
        case .needsVerification: return "Not verified"
        case .damaged: return "Damaged"
        default: return "Download"
        }
    }
}

/// Starts a recording: a round symbol over its name.
struct RecordCard: View {
    let title: String
    let detail: String
    let symbol: String
    let id: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 12) {
                Image(systemName: symbol)
                    .font(.headline)
                    .foregroundStyle(.white)
                    .frame(width: 40, height: 40)
                    .background(.tint, in: Circle())
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.headline)
                    Text(detail).font(.subheadline).foregroundStyle(.secondary)
                }
            }
            .card(fill: true)
            .contentShape(Rectangle())
        }
        .buttonStyle(CardPress())
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(id)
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
