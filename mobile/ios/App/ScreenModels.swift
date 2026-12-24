import AVFoundation
import Observation
import UIKit

@Observable @MainActor
final class OnboardingModel {
    private(set) var microphone = "Not requested"
    private(set) var keyboardUsed = false
    private(set) var keyboardAdded = false
    /// `nil` until the keyboard has run lately and could say.
    private(set) var fullAccess: Bool?
    private(set) var keyboardStatus = "Open keyboard to check"

    var microphoneGranted: Bool { microphone == "Allowed" }
    var setupDone: Bool { microphoneGranted && keyboardUsed }

    func refresh() {
        switch AVAudioApplication.shared.recordPermission {
        case .granted: microphone = "Allowed"
        case .denied: microphone = "Denied"
        case .undetermined: microphone = "Not requested"
        @unknown default: microphone = "Unavailable"
        }
        let status = KeyboardStatus(
            modes: UITextInputMode.activeInputModes.map(\.description),
            heartbeat: KeyboardHeartbeat.read(root: KeyboardStatus.groupRoot),
            legacySeenAt: UserDefaults(suiteName: FlowSessionStore.groupIdentifier)?.object(forKey: "keyboardLastSeen") as? Date
        )
        keyboardUsed = status.added && status.fullAccess != false
        keyboardAdded = status.added
        fullAccess = status.fullAccess
        keyboardStatus = status.text
    }

    func requestMicrophone() async {
        _ = await AVAudioApplication.requestRecordPermission()
        refresh()
    }

    func openSettings() {
        guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
        UIApplication.shared.open(url)
    }
}

@Observable @MainActor
final class ModelsModel {
    private let repository: PhoneRepository
    private(set) var models: [Model] = []
    private(set) var details: [String: ModelDetails] = [:]
    private(set) var selectedModel = ""
    private(set) var selectedCleanupModel = ""
    private(set) var downloading: String?
    private(set) var progress: UInt64 = 0
    private(set) var total: UInt64 = 0
    private(set) var verifying = false
    private(set) var busy = false
    var notice = ""

    init(repository: PhoneRepository) { self.repository = repository }

    var speechReady: Bool { models.contains { $0.id == selectedModel && $0.status == .ready } }

    func refresh() async {
        let value = await repository.snapshot()
        models = value.models
        details = value.details
        selectedModel = value.selectedModel
        selectedCleanupModel = value.selectedCleanupModel
    }

    func download(_ id: String) async {
        guard downloading == nil else { return }
        downloading = id
        notice = ""
        progress = 0
        total = 0
        verifying = false
        defer { downloading = nil; verifying = false }
        do {
            let callback = ModelProgress { [weak self] done, total, verifying in
                Task { @MainActor in
                    guard let self, self.downloading == id else { return }
                    self.progress = done
                    self.total = total
                    self.verifying = verifying
                }
            }
            try await repository.download(id: id, progress: callback)
        } catch { notice = phoneError(error) }
        await refresh()
    }

    func cancelDownload() { repository.catalog.cancelDownload() }

    func select(_ id: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do { try await repository.selectModel(id: id) }
        catch { notice = phoneError(error) }
        await refresh()
    }

    func verify(_ id: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            if try await repository.verify(id: id) == false { notice = "Model verification failed. Download it again." }
        } catch { notice = phoneError(error) }
        await refresh()
    }
}

private final class ModelProgress: DownloadProgress, Sendable {
    private let changed: @Sendable (UInt64, UInt64, Bool) -> Void
    init(changed: @escaping @Sendable (UInt64, UInt64, Bool) -> Void) { self.changed = changed }
    func bytes(done: UInt64, total: UInt64) { changed(done, total, false) }
    func verifying() { changed(0, 0, true) }
}

@Observable @MainActor
final class SettingsModel {
    private let repository: PhoneRepository
    private let shared: UserDefaults?
    private(set) var cleanupEnabled = false
    private(set) var systemAvailable = false
    private(set) var busy = false
    var notice = ""

    init(repository: PhoneRepository, shared: UserDefaults? = KeyboardSetting.defaults) {
        self.repository = repository
        self.shared = shared
    }

    /// Reads the settings and takes over what was chosen in the keyboard since.
    func refresh() async {
        await read()
        guard let chosen = shared?.object(forKey: KeyboardSetting.cleanupKey) as? Bool else {
            shared?.set(cleanupEnabled, forKey: KeyboardSetting.cleanupKey)
            return
        }
        if chosen != cleanupEnabled { await setCleanup(chosen) }
    }

    private func read() async {
        let value = await repository.snapshot()
        cleanupEnabled = value.cleanupEnabled
        systemAvailable = value.systemAvailable
    }

    func setCleanup(_ enabled: Bool) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            try await Task.detached { [repository] in try repository.setCleanup(enabled) }.value
            notice = ""
        }
        catch { notice = phoneError(error) }
        await read()
        // The keyboard shows what the app really does, also after a save that failed.
        shared?.set(cleanupEnabled, forKey: KeyboardSetting.cleanupKey)
    }
}
