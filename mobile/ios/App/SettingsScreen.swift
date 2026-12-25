import SwiftUI
import WebKit

private extension ContainerValues {
    /// What the search finds a row by, or on a group, all of its rows.
    @Entry var words = ""
    /// On a group: its rows stay closed under Advanced until someone opens it or searches.
    @Entry var advanced = false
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
    /// A shorter time for the history that waits for a yes.
    @State private var shorter: Int?
    @State private var advanced = false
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

    /// The model that cleanup uses while it is on. Empty until the list is read.
    private var cleanupName: String {
        guard !models.models.isEmpty else { return "" }
        if systemModelProblem() == nil { return systemModelName }
        return models.models.first { $0.id == models.selectedCleanupModel && $0.status == .ready }?.name ?? "None"
    }

    var body: some View {
        List {
            if !model.notice.isEmpty {
                Section { NoticeRow(text: model.notice) { model.notice = "" } }
            }
            // Clear History can fail, and its message is about this page then.
            if !history.notice.isEmpty {
                Section { NoticeRow(text: history.notice) { history.notice = "" } }
            }
            Group(sections: groups) { groups in
                ForEach(groups) { group in
                    let rows = found(in: group)
                    if rows.isEmpty {
                        EmptyView()
                    } else if group.containerValues.advanced && query.isEmpty {
                        Section {
                            DisclosureGroup(isExpanded: $advanced.animation(.easeOut(duration: 0.18))) {
                                ForEach(rows) { $0 }
                            } label: {
                                RowTitle(title: "Advanced", symbol: "slider.horizontal.3").accessibilityIdentifier("settings.advanced")
                            }
                        }
                    } else {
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

    /// What a dictation needs from iOS.
    @ViewBuilder private var setup: some View {
        permission("Microphone", "mic", onboarding.microphone, granted: onboarding.microphoneGranted, id: "onboarding.microphone") {
            if onboarding.microphone == "Not requested" { Task { await onboarding.requestMicrophone() } } else { onboarding.openSettings() }
        }
        .containerValue(\.words, "Microphone permission")
        permission("Keyboard", "keyboard", onboarding.keyboardAdded ? "On" : "Off", granted: onboarding.keyboardAdded, id: "onboarding.keyboard", onboarding.openSettings)
            .containerValue(\.words, "Keyboard permission")
        permission("Full Access", "lock.open", onboarding.fullAccess ? "Allowed" : "Off", granted: onboarding.fullAccess, id: "onboarding.fullAccess", onboarding.openSettings)
            .containerValue(\.words, "Keyboard Full Access permission")
    }

    /// Most used first. The setup comes first only while a part of it is missing.
    @ViewBuilder private var groups: some View {
        if !onboarding.setupDone {
            Section { setup } header: { Text("Finish setup") } footer: { Text("The keyboard needs Full Access to get the text from the Hushpen app.") }
                .containerValue(\.words, "Finish setup")
        }
        Section {
            NavigationLink(value: Route.models) {
                Reading(title: "Models", symbol: "shippingbox", value: speechName)
            }
            .accessibilityIdentifier("settings.models")
            .containerValue(\.words, "Models speech recognition download")
        }
        Section {
            Toggle(isOn: Binding(get: { model.cleanupEnabled }, set: { enabled in Task { await model.setCleanup(enabled) } })) {
                RowTitle(title: "Use Text Cleanup", symbol: "sparkles")
            }
            .disabled(model.busy)
            .accessibilityIdentifier("settings.cleanup")
            .containerValue(\.words, "Use Text Cleanup AI")
            NavigationLink(value: Route.models) { Reading(title: "Cleanup model", symbol: "cpu", value: cleanupName) }
                .accessibilityIdentifier("settings.cleanupModel")
                .containerValue(\.words, "Cleanup model AI download")
            NavigationLink { PresetsScreen(repository: runtime.repository) } label: { RowTitle(title: "Cleanup Preset", symbol: "text.quote") }
                .accessibilityIdentifier("settings.preset")
                .containerValue(\.words, "Cleanup Preset profile style prompt")
            NavigationLink { DictionaryScreen(repository: runtime.repository) } label: { RowTitle(title: "Dictionary", symbol: "character.book.closed") }
                .accessibilityIdentifier("settings.dictionary")
                .containerValue(\.words, "Dictionary words names spelling")
        } header: {
            Text("Cleanup")
        } footer: {
            Text("Cleanup uses \(systemModelName) when this \(deviceKind) has one. If not, it uses the cleanup model you downloaded in Models. With neither, or with the switch off, Hushpen only removes filler words and fixes capitals and punctuation.")
        }
        .containerValue(\.words, "Cleanup")
        Section {
            ReadyPicker()
                .padding(.vertical, 4)
                .containerValue(\.words, "Keep microphone ready background session")
        }
        Section {
            Toggle(isOn: $suggestions) { RowTitle(title: "Suggestions", symbol: "text.bubble") }
                .accessibilityIdentifier("settings.suggestions")
                .containerValue(\.words, "Suggestions predictive words")
            Toggle(isOn: $correction) { RowTitle(title: "Auto-Correction", symbol: "textformat.abc.dottedunderline") }
                .accessibilityIdentifier("settings.correction")
                .containerValue(\.words, "Auto-Correction autocorrect spelling")
            // An iPad has no motor.
            if UIDevice.current.userInterfaceIdiom == .phone {
                Toggle(isOn: $haptics) { RowTitle(title: "Vibration", symbol: "iphone.radiowaves.left.and.right") }
                    .accessibilityIdentifier("settings.haptics")
                    .containerValue(\.words, "Vibration haptics")
            }
            Toggle(isOn: $leftHanded) { RowTitle(title: "Left-handed keyboard", symbol: "hand.point.left") }
                .accessibilityIdentifier("settings.leftHanded")
                .containerValue(\.words, "Left-handed")
        } header: {
            Text("Keyboard")
        } footer: {
            Text("\(onboarding.fullAccess ? "" : "These switches work after you allow Full Access for the Hushpen keyboard. ")The left-handed keyboard puts the microphone button on the left and Undo and Redo on the right.")
        }
        .containerValue(\.words, "Keyboard")
        Section {
            NavigationLink { ReadAloudScreen(closeMicrophone: runtime.dictation.endReady) } label: { RowTitle(title: "Read Aloud", symbol: "speaker.wave.2") }
                .accessibilityIdentifier("settings.readAloud")
                .containerValue(\.words, "Read Aloud voice text")
        }
        Section {
            Toggle(isOn: $findNotes) { RowTitle(title: "Save Spoken Notes", symbol: "note.text") }
                .accessibilityIdentifier("settings.findNotes")
                .containerValue(\.words, "Save Spoken Notes find dictations automatic")
            if runtime.notes.speakersReady {
                Toggle(isOn: $speakerLabels) { RowTitle(title: "Speaker labels", symbol: "person.2") }
                    .accessibilityIdentifier("settings.speakers")
                    .containerValue(\.words, "Speaker labels meeting")
            } else {
                NavigationLink(value: Route.models) { Reading(title: "Speaker labels", symbol: "person.2", value: "Download") }
                    .accessibilityIdentifier("settings.speakers")
                    .containerValue(\.words, "Speaker labels meeting")
            }
        } header: {
            Text("Notes")
        } footer: {
            Text("Save Spoken Notes also saves a dictation in Notes when it starts with words like \u{201C}note to self\u{201D} or \u{201C}remind me to\u{201D}. Speaker labels show who said what in a meeting.")
        }
        .containerValue(\.words, "Notes")
        Section {
            Picker(selection: Binding(get: { keepDays }, set: { days in
                // A shorter time deletes at once, so it asks first.
                if HistoryModel.deletesMore(days, than: keepDays) { shorter = days } else { keepDays = days }
            })) {
                Text("Forever").tag(0)
                Text("1 Year").tag(365)
                Text("3 Months").tag(90)
                Text("1 Month").tag(30)
            } label: { RowTitle(title: "Keep History", symbol: "clock") }
            .confirmationDialog("Delete older dictations?", isPresented: Binding(get: { shorter != nil }, set: { if !$0 { shorter = nil } }), titleVisibility: .visible, presenting: shorter) { days in
                Button("Delete", role: .destructive) { keepDays = days }
            } message: { days in Text("Dictations older than \(days) days are removed from this \(deviceKind). This cannot be undone.") }
            .accessibilityIdentifier("settings.keepHistory")
            .containerValue(\.words, "Keep History")
            NavigationLink(value: Route.storage) { RowTitle(title: "Storage", symbol: "internaldrive") }
                .accessibilityIdentifier("settings.storage")
                .containerValue(\.words, "Storage delete models recordings space")
        } header: {
            Text("History and storage")
        } footer: {
            Text("History stays on this \(deviceKind) and is never sent anywhere. Storage shows the downloaded models and the recordings, and deletes them.")
        }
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
        // Its rows carry their own explanations: a closed group has no place for a footer.
        Section {
            if Self.hasGifs {
                Toggle(isOn: $gifs) { RowTitle(title: "GIF search", symbol: "photo.on.rectangle", detail: KeyboardSetting.gifsNotice) }
                    .accessibilityIdentifier("settings.gifs")
                    .containerValue(\.words, "Keyboard GIF search KLIPY")
            }
            NavigationLink { ComputerScreen(repository: runtime.repository) } label: { RowTitle(title: "Paired Computer", symbol: "desktopcomputer") }
                .accessibilityIdentifier("settings.computer")
                .containerValue(\.words, "Paired Computer pairing remote devices")
            NavigationLink { ServerScreen(repository: runtime.repository) } label: { RowTitle(title: "Your Server", symbol: "server.rack") }
                .accessibilityIdentifier("settings.server")
                .containerValue(\.words, "Your Server online models custom endpoint API key")
            let problem = systemModelProblem()
            LabeledContent {
                Text(problem == nil ? "Available" : "Unavailable").foregroundStyle(.secondary)
            } label: { RowTitle(title: systemModelName, symbol: "cpu", detail: problem) }
                .accessibilityIdentifier("settings.systemModel")
                .containerValue(\.words, "\(systemModelName) Cleanup system Intelligence")
            // iOS draws the question as a bubble from the view it belongs to.
            Button("Clear History\u{2026}", role: .destructive) { clearing = true }
                .confirmationDialog("Clear all history?", isPresented: $clearing, titleVisibility: .visible) {
                    Button("Clear History", role: .destructive) { Task { await history.clear() } }
                } message: { Text("Every dictation is removed from this \(deviceKind). This cannot be undone.") }
                .accessibilityIdentifier("settings.clearHistory")
                .containerValue(\.words, "Clear History delete")
            if onboarding.setupDone { setup }
            Button { onboarding.openSettings() } label: {
                RowTitle(title: "Open Settings", symbol: "gearshape", detail: "Opens the page of Hushpen in the Settings app")
            }
            .foregroundStyle(.primary)
            .containerValue(\.words, "Open Settings permission")
            NavigationLink(value: Route.licenses) {
                RowTitle(title: "Open-source licenses", symbol: "doc.text", detail: "Hushpen is licensed under AGPL-3.0-or-later.")
            }
            .containerValue(\.words, "Open-source licenses About")
            if !version.isEmpty {
                Reading(title: "Version", symbol: "info.circle", value: version).containerValue(\.words, "Version About")
            }
        } header: {
            Text("Advanced")
        }
        .containerValue(\.words, "Advanced")
        .containerValue(\.advanced, true)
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
