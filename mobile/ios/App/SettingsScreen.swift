import SwiftUI
import WebKit

private extension ContainerValues {
    /// What the search finds a row by, or on a group, all of its rows.
    @Entry var words = ""
}

struct SettingsScreen: View {
    let runtime: PhoneRuntime
    @AppStorage(KeyboardSetting.suggestionsKey, store: KeyboardSetting.defaults) private var suggestions = true
    @AppStorage(KeyboardSetting.correctionKey, store: KeyboardSetting.defaults) private var correction = true
    @AppStorage(KeyboardSetting.gifsKey, store: KeyboardSetting.defaults) private var gifs = false
    @AppStorage(NotesModel.findNotesKey) private var findNotes = true
    @AppStorage(NotesModel.speakerLabelsKey) private var speakerLabels = true
    @AppStorage("typingSpeed") private var typingSpeed = 40
    @AppStorage("keepHistoryDays") private var keepDays = 0
    @AppStorage(KeyboardSetting.leftHandedKey, store: KeyboardSetting.defaults) private var leftHanded = false
    @AppStorage(KeyboardSetting.hapticsKey, store: KeyboardSetting.defaults) private var haptics = true
    @State private var clearing = false
    @State private var query = ""

    private var model: SettingsModel { runtime.settings }
    private var onboarding: OnboardingModel { runtime.onboarding }
    private var models: ModelsModel { runtime.models }
    private var history: HistoryModel { runtime.history }

    /// Only the keyboard holds the key of the GIF service. A build without one has no GIF search.
    private static let hasGifs: Bool = {
        guard let keyboard = Bundle.main.builtInPlugInsURL?.appendingPathComponent("HushpenKeyboard.appex") else { return false }
        return (Bundle(url: keyboard)?.object(forInfoDictionaryKey: "HushpenKlipyKey") as? String)?.isEmpty == false
    }()

    private var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    }

    /// The model a dictation would use now. Empty until the list is read.
    private var speechName: String {
        guard !models.models.isEmpty else { return "" }
        return models.models.first { $0.id == models.selectedModel && $0.status == .ready }?.name ?? "None"
    }

    var body: some View {
        List {
            if !model.notice.isEmpty {
                Section { NoticeRow(text: model.notice) }
            }
            Group(sections: groups) { groups in
                ForEach(groups) { group in
                    let rows = found(in: group)
                    if !rows.isEmpty {
                        Section { ForEach(rows) { $0 } } header: { group.header } footer: { group.footer }
                    }
                }
                if groups.allSatisfy({ found(in: $0).isEmpty }) {
                    ContentUnavailableView.search(text: query).listRowBackground(Color.clear)
                }
            }
        }
        .scrollEdgeFade()
        .background(Color(.systemGroupedBackground))
        .background { LargeTitleFirst() }
        .navigationTitle("Settings")
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search")
        .task { onboarding.refresh(); await model.refresh(); await models.refresh() }
        .onChange(of: keepDays) { _, days in Task { await history.prune(keepingDays: days) } }
    }

    /// The rows of a group that hold every word of the search, in their own words or in those of the group.
    private func found(in group: SectionConfiguration) -> [Subview] {
        let wanted = query.split(separator: " ")
        return group.content.filter { row in
            let words = "\(group.containerValues.words) \(row.containerValues.words)"
            return wanted.allSatisfy { words.localizedStandardContains($0) }
        }
    }

    @ViewBuilder private var groups: some View {
        Section {
            permission("Microphone", "mic", onboarding.microphone, granted: onboarding.microphoneGranted, id: "onboarding.microphone") {
                if onboarding.microphone == "Not requested" { Task { await onboarding.requestMicrophone() } } else { onboarding.openSettings() }
            }
            .containerValue(\.words, "Microphone permission")
            permission("Keyboard", "keyboard", onboarding.keyboardAdded ? "On" : "Off", granted: onboarding.keyboardAdded, id: "onboarding.keyboard", onboarding.openSettings)
            permission("Full Access", "lock.open", onboarding.fullAccess ? "Allowed" : "Off", granted: onboarding.fullAccess, id: "onboarding.fullAccess", onboarding.openSettings)
                .containerValue(\.words, "Full Access permission")
            Button { onboarding.openSettings() } label: {
                Label("Open Settings", systemImage: "gearshape")
            }
            .containerValue(\.words, "Open Settings")
            Toggle(isOn: $suggestions) { RowTitle(title: "Suggestions", symbol: "text.bubble") }
                .accessibilityIdentifier("settings.suggestions")
                .containerValue(\.words, "Suggestions predictive words")
            Toggle(isOn: $correction) { RowTitle(title: "Auto-Correction", symbol: "textformat.abc.dottedunderline") }
                .accessibilityIdentifier("settings.correction")
                .containerValue(\.words, "Auto-Correction autocorrect spelling")
            if Self.hasGifs {
                Toggle(isOn: $gifs) { RowTitle(title: "GIF search", symbol: "photo.on.rectangle", detail: KeyboardSetting.gifsNotice) }
                    .accessibilityIdentifier("settings.gifs")
                    .containerValue(\.words, "GIF search KLIPY")
            }
            // An iPad has no motor.
            if UIDevice.current.userInterfaceIdiom == .phone {
                Toggle(isOn: $haptics) {
                    RowTitle(title: "Vibration", symbol: "iphone.radiowaves.left.and.right", detail: onboarding.fullAccess ? nil : "Needs Full Access")
                }
                .accessibilityIdentifier("settings.haptics")
                .containerValue(\.words, "Vibration haptics")
            }
            Toggle(isOn: $leftHanded) { RowTitle(title: "Left-handed keyboard", symbol: "hand.point.left") }
                .accessibilityIdentifier("settings.leftHanded")
                .containerValue(\.words, "Left-handed")
        } header: {
            Text("Keyboard")
        } footer: {
            Text("Allow Full Access to share dictation text with the app. The left-handed keyboard puts dictation on the left and Undo and Redo on the right.")
        }
        .containerValue(\.words, "Keyboard")
        Section {
            ReadyPicker()
                .padding(.vertical, 4)
                .containerValue(\.words, "Keep microphone ready background session")
        }
        Section {
            NavigationLink(value: Route.models) {
                Reading(title: "Models", symbol: "shippingbox", value: speechName)
            }
            .accessibilityIdentifier("settings.models")
            .containerValue(\.words, "Models speech recognition download")
            NavigationLink(value: Route.storage) { RowTitle(title: "Storage", symbol: "internaldrive") }
                .accessibilityIdentifier("settings.storage")
                .containerValue(\.words, "Storage delete models recordings space")
        }
        Section {
            Toggle(isOn: $findNotes) { RowTitle(title: "Find notes in dictations", symbol: "note.text") }
                .accessibilityIdentifier("settings.findNotes")
                .containerValue(\.words, "Find notes in dictations automatic")
            if runtime.notes.speakersReady {
                Toggle(isOn: $speakerLabels) { RowTitle(title: "Speaker labels", symbol: "person.2") }
                    .accessibilityIdentifier("settings.speakers")
                    .containerValue(\.words, "Speaker labels meeting")
            } else {
                NavigationLink(value: Route.models) { Reading(title: "Speaker labels", symbol: "person.2", value: "Get") }
                    .accessibilityIdentifier("settings.speakers")
                    .containerValue(\.words, "Speaker labels meeting")
            }
        } header: {
            Text("Notes")
        } footer: {
            Text("A dictation that starts with words like \u{201C}note to self\u{201D} or \u{201C}remind me to\u{201D} is also kept in Notes. Speaker labels tell apart who speaks in a meeting.")
        }
        .containerValue(\.words, "Notes")
        Section {
            Toggle(isOn: Binding(get: { model.cleanupEnabled }, set: { enabled in Task { await model.setCleanup(enabled) } })) {
                RowTitle(title: "Use Text Cleanup", symbol: "sparkles", detail: model.systemAvailable ? nil : "Uses your downloaded cleanup model when the system model is unavailable.")
            }
            .disabled(model.busy)
            .accessibilityIdentifier("settings.cleanup")
            .containerValue(\.words, "Use Text Cleanup AI")
            Reading(title: "System Model", symbol: "cpu", value: model.systemAvailable ? "Available" : "Unavailable")
                .accessibilityIdentifier("settings.systemModel")
                .containerValue(\.words, "System Model AI")
        } header: {
            Text("Cleanup")
        } footer: {
            Text("The system model is first when available. Otherwise, Hushpen uses the selected downloaded model. If neither is ready, rules clean the text. Cleanup is off until you turn it on.")
        }
        .containerValue(\.words, "Cleanup")
        Section {
            NavigationLink { ReadAloudScreen() } label: { RowTitle(title: "Read Aloud", symbol: "speaker.wave.2") }
                .accessibilityIdentifier("settings.readAloud")
                .containerValue(\.words, "Read Aloud voice text")
        }
        Section {
            Picker(selection: $keepDays) {
                Text("Forever").tag(0)
                Text("1 Year").tag(365)
                Text("3 Months").tag(90)
                Text("1 Month").tag(30)
            } label: { RowTitle(title: "Keep History", symbol: "clock") }
            .accessibilityIdentifier("settings.keepHistory")
            .containerValue(\.words, "Keep")
            // iOS draws the question as a bubble from the view it belongs to.
            Button("Clear History\u{2026}", role: .destructive) { clearing = true }
                .confirmationDialog("Clear all history?", isPresented: $clearing, titleVisibility: .visible) {
                    Button("Clear History", role: .destructive) { Task { await history.clear() } }
                } message: { Text("Every dictation is removed from this \(deviceKind). This cannot be undone.") }
                .accessibilityIdentifier("settings.clearHistory")
                .containerValue(\.words, "Clear delete")
        } header: {
            Text("History")
        } footer: {
            Text("History stays on this \(deviceKind) and is never sent anywhere.")
        }
        .containerValue(\.words, "History")
        Section {
            // The stepper stays outside the label: inside one, a stepper takes the icon for the title and the title for small print.
            LabeledContent {
                HStack(spacing: 12) {
                    Text("\(typingSpeed)").monospacedDigit()
                    Stepper("Typing speed", value: $typingSpeed, in: 10...200, step: 5).labelsHidden()
                }
            } label: { RowTitle(title: "Typing speed", symbol: "timer") }
            .accessibilityIdentifier("settings.typingSpeed")
            .containerValue(\.words, "Typing speed words a minute time saved")
        } header: {
            Text("Stats")
        } footer: {
            Text("The words you type in a minute. Stats compares your dictations with it for the time saved.")
        }
        .containerValue(\.words, "Statistics")
        Section {
            NavigationLink(value: Route.licenses) {
                RowTitle(title: "Open-source licenses", symbol: "doc.text")
            }
            .containerValue(\.words, "Open-source licenses")
            if !version.isEmpty {
                Reading(title: "Version", symbol: "info.circle", value: version).containerValue(\.words, "Version")
            }
        } header: {
            Text("About")
        } footer: {
            Text("Hushpen is licensed under AGPL-3.0-or-later.")
        }
        .containerValue(\.words, "About")
    }

    /// A permission as a row: the state at the end, and a tap that asks or opens Settings while it is not granted.
    @ViewBuilder private func permission(_ title: String, _ symbol: String, _ value: String, granted: Bool, id: String, _ action: @escaping () -> Void) -> some View {
        if granted {
            LabeledContent {
                HStack { Text(value).foregroundStyle(.secondary); ReadyMark(label: "\(title) \(value)") }
            } label: { RowTitle(title: title, symbol: symbol) }
                .accessibilityIdentifier(id)
        } else {
            Button(action: action) {
                LabeledContent {
                    Text(value == "Not requested" ? "Allow" : value).foregroundStyle(.tint)
                } label: { RowTitle(title: title, symbol: symbol) }
            }
            .foregroundStyle(.primary)
            .accessibilityIdentifier(id)
        }
    }
}

/// iOS 27 opens a page whose search field always shows with its large title folded away. This unfolds it before the first frame.
private struct LargeTitleFirst: UIViewControllerRepresentable {
    final class Controller: UIViewController {
        private var opened = false

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            if !opened { navigationController?.navigationBar.sizeToFit() }
            opened = true
        }
    }

    func makeUIViewController(context: Context) -> Controller { Controller() }
    func updateUIViewController(_ controller: Controller, context: Context) {}
}

struct LicensesScreen: View {
    var body: some View {
        Group {
            if let url = Bundle.main.url(forResource: "THIRD-PARTY-NOTICES", withExtension: "html") {
                LicenseNotice(url: url).ignoresSafeArea(edges: .bottom)
            } else {
                ContentUnavailableView("The license notice could not open.", systemImage: "doc.questionmark")
            }
        }
        .navigationTitle("Open-source licenses")
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct LicenseNotice: UIViewRepresentable {
    let url: URL

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        let web = WKWebView(frame: .zero, configuration: configuration)
        web.navigationDelegate = context.coordinator
        // The notice declares light and dark colors; the page behind it follows the system.
        web.isOpaque = false
        web.backgroundColor = .systemBackground
        web.scrollView.backgroundColor = .systemBackground
        let rules = "[{\"trigger\":{\"url-filter\":\"^https?://\"},\"action\":{\"type\":\"block\"}}]"
        WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "HushpenOfflineNotices", encodedContentRuleList: rules) { list, error in
            guard let list, error == nil, let page = Self.fitted(url) else {
                web.loadHTMLString("<p>The license notice could not open.</p>", baseURL: nil)
                return
            }
            configuration.userContentController.add(list)
            web.loadHTMLString(page, baseURL: url.deletingLastPathComponent())
        }
        return web
    }

    /// The notice has no viewport, so a phone would draw it at desktop width and shrink it.
    private static func fitted(_ url: URL) -> String? {
        guard let html = try? String(contentsOf: url, encoding: .utf8), let head = html.range(of: "<head>") else { return nil }
        let fit = """
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <style>
        body { font: 15px/1.45 -apple-system, system-ui; margin: 0; padding: 4px 20px 40px; overflow-wrap: anywhere; -webkit-text-size-adjust: 100%; }
        h1 { font-size: 24px; line-height: 1.2; } h2 { font-size: 19px; } h3 { font-size: 16px; }
        pre { font: 11px/1.4 ui-monospace, monospace; white-space: pre-wrap; }
        </style>
        """
        return html.replacingCharacters(in: head.upperBound..<head.upperBound, with: fit)
    }

    func updateUIView(_ uiView: WKWebView, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator() }

    final class Coordinator: NSObject, WKNavigationDelegate {
        func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction) async -> WKNavigationActionPolicy {
            navigationAction.request.url?.isFileURL == true ? .allow : .cancel
        }
    }
}
