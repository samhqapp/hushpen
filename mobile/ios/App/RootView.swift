import SwiftUI

struct RootView: View {
    enum Tab: Hashable { case home, history, stats, settings }

    let runtime: PhoneRuntime
    /// A link from the keyboard. It is taken out once it is used, so the same link works again.
    @Binding var incomingURL: URL?
    @Environment(\.scenePhase) private var phase
    @AppStorage("keepHistoryDays") private var keepDays = 0
    @State private var tab = Tab.home
    @State private var settingsPath: [Route] = []
    @State private var dictationOpen = false

    var body: some View {
        TabView(selection: $tab) {
            SwiftUI.Tab("Home", systemImage: "house", value: Tab.home) {
                NavigationStack {
                    HomeScreen(
                        onboarding: runtime.onboarding,
                        models: runtime.models,
                        history: runtime.history,
                        showStats: { tab = .stats },
                        showHistory: { tab = .history }
                    )
                    .routes(runtime)
                }
            }
            SwiftUI.Tab("History", systemImage: "clock", value: Tab.history) {
                NavigationStack {
                    HistoryScreen(history: runtime.history, models: runtime.models)
                }
            }
            SwiftUI.Tab("Stats", systemImage: "chart.bar", value: Tab.stats) {
                NavigationStack { StatsScreen(history: runtime.history) }
            }
            SwiftUI.Tab("Settings", systemImage: "gearshape", value: Tab.settings) {
                NavigationStack(path: $settingsPath) {
                    SettingsScreen(model: runtime.settings, onboarding: runtime.onboarding, models: runtime.models, history: runtime.history)
                        .routes(runtime)
                }
            }
        }
        .onAppear { updateScene() }
        .onChange(of: phase) { _, _ in updateScene() }
        .onChange(of: incomingURL, initial: true) { _, url in
            guard let url else { return }
            incomingURL = nil
            if url.host() == KeyboardSetting.page.host() {
                showSettings([])
            } else {
                dictationOpen = true
                Task { await runtime.dictation.open(url: url) }
            }
        }
        .fullScreenCover(isPresented: $dictationOpen, onDismiss: { runtime.dictation.abort() }) {
            DictationScreen(model: runtime.dictation, close: { dictationOpen = false }, showModels: { showSettings([.models]) })
        }
    }

    /// A dictation that still runs stays in front; the page waits under it.
    private func showSettings(_ path: [Route]) {
        if !runtime.dictation.busy { dictationOpen = false }
        settingsPath = path
        tab = .settings
    }

    private func updateScene() {
        runtime.repository.nativeSystem.foreground = phase == .active
        if phase == .active {
            runtime.onboarding.refresh()
            Task { await runtime.history.prune(keepingDays: keepDays) }
        }
        runtime.dictation.setActive(phase == .active)
        Task { await runtime.settings.refresh() }
    }
}

private extension View {
    /// The screens a stack can push: models, licenses, and a dictation's detail.
    func routes(_ runtime: PhoneRuntime) -> some View {
        navigationDestination(for: Route.self) { route in
            switch route {
            case .models: ModelsScreen(model: runtime.models, settings: runtime.settings)
            case .licenses: LicensesScreen()
            }
        }
        .navigationDestination(for: HistoryEntry.self) { HistoryDetail(entry: $0, history: runtime.history, models: runtime.models) }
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