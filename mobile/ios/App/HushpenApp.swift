import Observation
import SwiftUI
import UIKit

@Observable @MainActor
final class PhoneAppModel {
    private(set) var runtime: PhoneRuntime?
    private(set) var loading = false
    var notice = ""
    var incomingURL: URL?

    func load() async {
        #if DEBUG
        guard NSClassFromString("XCTestCase") == nil else { return }
        #endif
        guard runtime == nil, !loading else { return }
        loading = true
        notice = ""
        defer { loading = false }
        do { runtime = try PhoneRuntime(repository: await PhoneRepository.open()) }
        catch { notice = phoneError(error) }
        // Not awaited: the app does not wait for it to show its first page.
        Task { await ReadAloudModel.shared.shareVoicesOnce() }
    }
}

@MainActor
final class PhoneRuntime {
    let repository: PhoneRepository
    let onboarding = OnboardingModel()
    let models: ModelsModel
    let settings: SettingsModel
    let history: HistoryModel
    let dictation: DictationModel
    let notes: NotesModel

    init(repository: PhoneRepository) throws {
        self.repository = repository
        PhoneActivity.endAbandoned()
        models = ModelsModel(repository: repository)
        settings = SettingsModel(repository: repository)
        history = HistoryModel(repository: repository)
        dictation = try DictationModel(repository: repository, store: FlowSessionStore())
        notes = try NotesModel(repository: repository)
        notes.keepLeft(in: DictationModel.recordings)
        notes.dictating = { [dictation] in dictation.busy }
        dictation.rescue = { [notes] in notes.keep(recording: $0) }
        dictation.kept = { [history, notes] text in
            notes.keep(dictation: text)
            Task { await history.refresh() }
        }
        // A model that came, went or was chosen changes what the keyboard's pill says, and lets waiting notes go on.
        models.changed = { [dictation, notes] in
            dictation.report()
            notes.process()
        }
    }
}

@main
struct HushpenApp: App {
    @State private var app = PhoneAppModel()

    var body: some Scene {
        WindowGroup {
            Group {
                if let runtime = app.runtime {
                    RootView(runtime: runtime, incomingURL: $app.incomingURL)
                } else {
                    LaunchView(loading: app.loading, notice: app.notice) { Task { await app.load() } }
                        .task { await app.load() }
                }
            }
            .onOpenURL { app.incomingURL = $0 }
        }
    }
}
