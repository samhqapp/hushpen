import AVFoundation
import Observation
import UIKit

@Observable @MainActor
final class OnboardingModel {
    private(set) var microphone = "Not requested"
    private(set) var keyboardAdded = false
    private(set) var fullAccess = false

    var microphoneGranted: Bool { microphone == "Allowed" }
    var keyboardReady: Bool { keyboardAdded && fullAccess }
    var setupDone: Bool { microphoneGranted && keyboardReady }

    func refresh() {
        let interval = PhoneTrace.points.beginInterval("Onboarding status")
        defer { PhoneTrace.points.endInterval("Onboarding status", interval) }
        switch AVAudioApplication.shared.recordPermission {
        case .granted: microphone = "Allowed"
        case .denied: microphone = "Denied"
        case .undetermined: microphone = "Not requested"
        @unknown default: microphone = "Unavailable"
        }
        let status = KeyboardStatus(
            keyboards: UserDefaults.standard.stringArray(forKey: "AppleKeyboards"),
            access: UIInputViewController().hasFullAccess,
            heartbeat: KeyboardHeartbeat.read(root: KeyboardStatus.groupRoot)
        )
        keyboardAdded = status.added
        fullAccess = status.fullAccess
    }

    func requestMicrophone() async {
        _ = await AVAudioApplication.requestRecordPermission()
        refresh()
    }

    func openSettings() { openSystemSettings() }
}

@Observable @MainActor
final class ModelsModel {
    private let repository: PhoneRepository
    private(set) var models: [Model] = []
    private(set) var details: [String: ModelDetails] = [:]
    private(set) var languages: [String: [String]] = [:]
    private(set) var tooLarge: [LargeModel] = []
    private(set) var retired: [StoredModel] = []
    private(set) var selectedModel = ""
    private(set) var selectedCleanupModel = ""
    private(set) var downloads: [String: DownloadState] = [:]
    @ObservationIgnored private var transfers: [String: VoiceProgress] = [:]
    private(set) var failures: [String: String] = [:]
    private(set) var busy = false
    var notice = ""
    @ObservationIgnored var changed: () -> Void = {}

    init(repository: PhoneRepository) {
        self.repository = repository
        if repository.settingsDamaged {
            notice = "The settings file was damaged. Hushpen kept it under another name and started with the default settings. Choose your speech model again in Models."
        } else if repository.speechMoved {
            let name = repository.catalog.models().first { $0.id == repository.selectedModel }?.name
            notice = "Your speech model was too slow to load on phones and tablets, so Hushpen no longer offers it. "
                + (name.map { "Hushpen now uses \($0)." } ?? "Choose another one in Models.")
                + (repository.catalog.stored().contains(where: \.retired) ? " The old file is still in Storage, where you can delete it." : "")
        }
    }

    var speechReady: Bool { speechElsewhere || models.contains { $0.id == selectedModel && $0.status == .ready } }
    private var speechElsewhere = false

    func refresh() async {
        let snapshot = PhoneTrace.points.beginInterval("Model snapshot", id: PhoneTrace.points.makeSignpostID())
        defer { PhoneTrace.points.endInterval("Model snapshot", snapshot) }
        let value = await repository.snapshot()
        speechElsewhere = repository.speechElsewhere
        models = value.models
        details = value.details
        languages = value.languages
        tooLarge = value.tooLarge
        retired = value.retired
        selectedModel = value.selectedModel
        selectedCleanupModel = value.selectedCleanupModel
    }

    func download(_ id: String) async {
        guard downloads[id] == nil else { return }
        failures[id] = nil
        notice = ""
        var finished = false
        let background = BackgroundDownload(name: models.first { $0.id == id }?.name ?? "the model") { [weak self] in
            self?.cancelDownload(id)
            self?.notice = BackgroundDownload.stoppedNotice
        }
        downloads[id] = DownloadState(background: background.accepted)
        defer {
            transfers[id] = nil
            downloads[id] = nil
            background.end(finished)
        }
        do {
            let callback = VoiceProgress { [weak self] done, total, verifying in
                Task { @MainActor in
                    guard let self, self.downloads[id] != nil else { return }
                    self.downloads[id]?.verifying = verifying
                    self.downloads[id]?.queued = !verifying && total == 0
                    guard !verifying else { return }
                    self.downloads[id]?.done = done
                    self.downloads[id]?.total = total
                    if total > 0 { background.update(done, of: total) }
                }
            }
            transfers[id] = callback
            finished = try await repository.download(id: id, progress: callback)
        } catch {
            failures[id] = phoneError(error)
            notice = phoneError(error)
        }
        await refresh()
        changed()
    }

    func delete(_ id: String) async {
        guard !busy, downloads[id] == nil else { return }
        busy = true
        defer { busy = false }
        do { try await repository.delete(id: id) }
        catch { notice = phoneError(error) }
        await refresh()
        changed()
    }

    func cancelDownload(_ id: String) {
        transfers[id]?.stop()
        repository.catalog.stopDownload(id: id)
    }

    func select(_ id: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do { try await repository.selectModel(id: id) }
        catch { notice = phoneError(error) }
        await refresh()
        changed()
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
