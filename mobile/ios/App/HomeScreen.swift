import SwiftUI

enum Route: Hashable {
    case models, storage, licenses
}

/// The opening page: what is still missing, the rings of this week, the two recordings one can start, and the latest
/// dictations.
struct HomeScreen: View {
    let runtime: PhoneRuntime
    let showStats: () -> Void
    let showHistory: () -> Void
    let showModels: () -> Void
    let record: (Note.Kind) -> Void
    @AppStorage("typingSpeed") private var typingSpeed = 40
    @State private var quickSettings = false
    @Environment(\.horizontalSizeClass) private var width
    @ScaledMetric private var iconWidth = 24.0

    private var onboarding: OnboardingModel { runtime.onboarding }
    private var models: ModelsModel { runtime.models }
    private var history: HistoryModel { runtime.history }

    private var speech: [Model] { models.models.filter { $0.kind == .speech } }
    private var current: Model? { speech.first { $0.id == models.selectedModel } ?? speech.first { $0.recommended } }

    var body: some View {
        let wide = width == .regular
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                let notices = [models.notice, history.notice, runtime.notes.notice].filter { !$0.isEmpty }
                ForEach(notices, id: \.self) { NoticeRow(text: $0).card() }
                if !onboarding.setupDone || !(current?.status == .ready) { setup }
                if wide {
                    HStack(spacing: 12) {
                        rings(184).frame(maxWidth: .infinity, maxHeight: .infinity)
                        VStack(spacing: 12) { actions }.frame(maxWidth: 320)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                } else {
                    rings(148)
                    HStack(spacing: 12) { actions }
                }
                HStack {
                    Text("Recent").font(.title3.bold()).accessibilityAddTraits(.isHeader)
                    Spacer()
                    if !history.entries.isEmpty { Button("See All", action: showHistory).font(.body) }
                }
                .padding(.horizontal, 4).padding(.top, 12)
                if history.entries.isEmpty {
                    Text("Dictations you make with the Hushpen keyboard appear here. They stay on this \(deviceKind).")
                        .font(.subheadline).foregroundStyle(.secondary).card()
                } else {
                    ForEach(history.entries.prefix(3)) { HistoryCard(entry: $0, style: .home) }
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
            ToolbarItem(placement: .topBarTrailing) {
                Button("Quick Settings", systemImage: "slider.horizontal.3") { quickSettings = true }
                    .accessibilityIdentifier("home.quickSettings")
            }
        }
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

    private func rings(_ size: CGFloat) -> some View {
        Button(action: showStats) {
            VStack(alignment: .leading, spacing: 14) {
                CardHeader(symbol: "chart.bar.fill", title: "This week", trailing: "Stats")
                RingsCard(summary: StatsSummary(activity: history.activity, range: .week, typingSpeed: typingSpeed), size: size)
            }
            .card(fill: width == .regular)
            .contentShape(Rectangle())
        }
        .buttonStyle(CardPress())
        .accessibilityElement(children: .combine)
        .accessibilityHint("Opens Stats")
        .accessibilityIdentifier("home.words")
    }

    @ViewBuilder private var actions: some View {
        RecordCard(title: "Voice Note", detail: "Say it, keep it", symbol: "mic.fill", id: "home.note") { record(.note) }
        RecordCard(title: "Meeting", detail: "Who said what", symbol: "person.2.fill", id: "home.meeting") { record(.meeting) }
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
            if current?.status != .ready { setupRow("Speech model", "waveform", speechLine, id: "home.speech", showModels) }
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
        if models.downloading == current.id { return models.verifying ? "Checking" : "Downloading \(models.total > 0 ? Int(Double(models.progress) / Double(models.total) * 100) : 0)%" }
        switch current.status {
        case .needsVerification: return "Not checked"
        case .damaged: return "Damaged"
        default: return "Get"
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
