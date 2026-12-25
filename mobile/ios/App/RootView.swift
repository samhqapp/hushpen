import SwiftUI

struct RootView: View {
    enum Tab: Hashable { case home, notes, history, stats, settings }
    /// What lies over the tabs. Only one at a time, so a link can never open under another page.
    enum Cover: String, Identifiable {
        case onboarding, dictation, recorder
        var id: String { rawValue }
    }

    static let onboardedKey = "onboarded"

    let runtime: PhoneRuntime
    /// A link from the keyboard. It is taken out once it is used, so the same link works again.
    @Binding var incomingURL: URL?
    @Environment(\.scenePhase) private var phase
    @AppStorage("keepHistoryDays") private var keepDays = 0
    @State private var tab = Tab.home
    @State private var settingsPath: [Route] = []
    @State private var notesPath: [UUID] = []
    @State private var cover: Cover?
    @State private var closing: Cover?

    var body: some View {
        TabView(selection: $tab) {
            SwiftUI.Tab("Home", systemImage: "house", value: Tab.home) {
                NavigationStack {
                    HomeScreen(
                        runtime: runtime,
                        showStats: { tab = .stats },
                        showHistory: { tab = .history },
                        showModels: { showSettings([.models]) },
                        record: record
                    )
                    .routes(runtime)
                }
            }
            SwiftUI.Tab("Notes", systemImage: "note.text", value: Tab.notes) {
                NavigationStack(path: $notesPath) {
                    NotesScreen(notes: runtime.notes, speechReady: runtime.models.speechReady, record: record, showModels: { showSettings([.models]) })
                }
            }
            SwiftUI.Tab("History", systemImage: "clock", value: Tab.history) {
                NavigationStack {
                    HistoryScreen(history: runtime.history, models: runtime.models, notes: runtime.notes)
                }
            }
            SwiftUI.Tab("Stats", systemImage: "chart.bar", value: Tab.stats) {
                NavigationStack { StatsScreen(history: runtime.history) }
            }
            SwiftUI.Tab("Settings", systemImage: "gearshape", value: Tab.settings) {
                NavigationStack(path: $settingsPath) {
                    SettingsScreen(runtime: runtime)
                        .routes(runtime)
                }
            }
        }
        .onAppear { updateScene() }
        .onChange(of: phase) { _, _ in updateScene() }
        .onChange(of: incomingURL, initial: true) { _, url in
            guard let url else { return }
            incomingURL = nil
            open(url)
        }
        .task {
            await runtime.models.refresh()
            runtime.onboarding.refresh()
            // Someone who set everything up before this page existed never sees it.
            if runtime.onboarding.setupDone && runtime.models.speechReady { UserDefaults.standard.set(true, forKey: Self.onboardedKey) }
            // Read as `bool`, so the UI tests can pass `-onboarded YES`.
            if !UserDefaults.standard.bool(forKey: Self.onboardedKey) && cover == nil { cover = .onboarding }
        }
        .fullScreenCover(item: $cover, onDismiss: closed) { cover in
            switch cover {
            case .onboarding:
                OnboardingScreen(onboarding: runtime.onboarding, models: runtime.models) {
                    UserDefaults.standard.set(true, forKey: Self.onboardedKey)
                    self.cover = nil
                }
            case .dictation:
                DictationScreen(model: runtime.dictation, close: { self.cover = nil }, showModels: { showSettings([.models]) })
            case .recorder:
                RecorderScreen(notes: runtime.notes) { finished in
                    self.cover = nil
                    if let finished {
                        tab = .notes
                        notesPath = [finished]
                    }
                }
            }
        }
        .onChange(of: cover) { old, new in if new == nil { closing = old } }
        // The button on the Lock Screen can end a recording, too.
        .onChange(of: runtime.notes.current == nil) { _, none in if none, cover == .recorder { cover = nil } }
    }

    private func open(_ url: URL) {
        if url.host() == KeyboardSetting.page.host() { return showSettings([]) }
        if runtime.notes.current != nil {
            runtime.dictation.refuse(url: url, "Hushpen is recording. Stop that first.")
            return
        }
        // The first steps end with a dictation into their own field, so they stay in front.
        if cover != .onboarding { cover = .dictation }
        Task { await runtime.dictation.open(url: url) }
    }

    private func closed() {
        // Only once the page is gone: it would show the end of the dictation while it slides away.
        if closing != .recorder && cover != .dictation { runtime.dictation.abort() }
        closing = nil
    }

    private func record(_ kind: Note.Kind) {
        guard cover == nil, runtime.notes.current == nil else { return }
        // Both would use the microphone, so the one that waits for the keyboard closes.
        runtime.dictation.abort()
        runtime.dictation.endReady()
        Task {
            await runtime.notes.record(kind)
            if runtime.notes.recorder != nil { cover = .recorder }
        }
    }

    /// A dictation that still runs stays in front; the page waits under it.
    private func showSettings(_ path: [Route]) {
        if !runtime.dictation.busy && cover == .dictation { cover = nil }
        settingsPath = path
        tab = .settings
    }

    private func updateScene() {
        runtime.repository.nativeSystem.foreground = phase == .active
        if phase == .active {
            runtime.onboarding.refresh()
            runtime.notes.process()
            Task { await runtime.history.prune(keepingDays: keepDays) }
            // The keyboard started this one while the app was in the background.
            if runtime.dictation.busy && cover == nil { cover = .dictation }
        }
        runtime.dictation.setActive(phase == .active)
        Task { await runtime.settings.refresh() }
    }
}

private extension View {
    /// The screens a stack can push: models, storage, licenses, and a dictation's detail.
    func routes(_ runtime: PhoneRuntime) -> some View {
        navigationDestination(for: Route.self) { route in
            switch route {
            case .models: ModelsScreen(model: runtime.models, settings: runtime.settings, notes: runtime.notes)
            case .storage: StorageScreen(models: runtime.models, notes: runtime.notes)
            case .licenses: LicensesScreen()
            }
        }
        .navigationDestination(for: HistoryEntry.self) { HistoryDetail(entry: $0, history: runtime.history, models: runtime.models, notes: runtime.notes) }
    }
}

/// The opening page, shown while the phone core loads or when it could not open.
struct LaunchView: View {
    let loading: Bool
    let notice: String
    let retry: () -> Void

    var body: some View {
        VStack(spacing: 20) {
            Image(systemName: "waveform").font(.system(size: 56, weight: .medium)).foregroundStyle(.tint).accessibilityHidden(true)
            Text("Hushpen").font(.largeTitle.bold())
            if loading {
                ProgressView()
                    .accessibilityLabel("Opening Hushpen")
            } else {
                if !notice.isEmpty {
                    Text(notice)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                        .accessibilityIdentifier("app.notice")
                }
                Button("Try Again", action: retry)
                    .buttonStyle(.glassProminent)
                    .controlSize(.large)
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
