import BackgroundTasks
import OSLog
import SwiftUI

/// Keeps a download going while another app is in front. iOS shows how far it is and a button to stop it.
/// Without this, iOS suspends the app soon after the person leaves it, and the download stands still.
@MainActor
final class BackgroundDownload {
    /// `project.yml` permits this prefix. Each download needs its own name: iOS ends an app that registers one twice.
    private static let prefix = "com.mandalsuraj.hushpen.download."
    static let stoppedNotice = "The download was stopped. Start it again when you are ready."
    /// False when iOS did not take the task, so the person has to keep the app open.
    private(set) var accepted = false
    private let id = prefix + UUID().uuidString
    private let name: String
    private let stopped: @MainActor () -> Void
    private var task: BGContinuedProcessingTask?
    private var shown = -1
    private var ended = false

    /// `stopped` runs when the person stops the download outside the app, or iOS does.
    init(name: String, stopped: @escaping @MainActor () -> Void) {
        self.name = name
        self.stopped = stopped
        let scheduler = BGTaskScheduler.shared
        let registered = scheduler.register(forTaskWithIdentifier: id, using: .main) { [weak self] task in
            nonisolated(unsafe) let task = task
            MainActor.assumeIsolated {
                guard let self, !self.ended, let task = task as? BGContinuedProcessingTask else { return task.setTaskCompleted(success: true) }
                self.begin(task)
            }
        }
        let request = BGContinuedProcessingTaskRequest(identifier: id, title: "Downloading \(name)", subtitle: "Starting")
        request.strategy = .fail
        do {
            guard registered else { throw CocoaError(.featureUnsupported) }
            try scheduler.submit(request)
            accepted = true
        } catch {
            Logger(subsystem: "com.mandalsuraj.hushpen", category: "Download").error("The download runs only while the app is open: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func begin(_ task: BGContinuedProcessingTask) {
        self.task = task
        task.progress.totalUnitCount = 100
        task.expirationHandler = { [weak self] in
            Task { @MainActor in
                guard let self, !self.ended else { return }
                self.end(false)
                self.stopped()
            }
        }
    }

    func update(_ done: UInt64, of total: UInt64) {
        guard let task, total > 0 else { return }
        let percent = Int(Double(done) / Double(total) * 100)
        guard percent != shown else { return }
        shown = percent
        task.progress.completedUnitCount = Int64(percent)
        task.updateTitle("Downloading \(name)", subtitle: "\(sizeLabel(done)) of \(sizeLabel(total))")
    }

    func end(_ success: Bool) {
        guard !ended else { return }
        ended = true
        Logger(subsystem: "com.mandalsuraj.hushpen", category: "Download").notice("The download ended: \(success ? "done" : "not done", privacy: .public)")
        if let task { task.setTaskCompleted(success: success) }
        else if accepted { BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: id) }
        task = nil
    }
}

/// What a running download says about itself, the same wherever one shows.
struct DownloadState: Equatable {
    var done: UInt64 = 0
    var total: UInt64 = 0
    var verifying = false
    var queued = false
    /// Whether it goes on while another app is in front.
    var background = false

    /// Nil while there is nothing to measure.
    var fraction: Double? { verifying || total == 0 ? nil : Double(done) / Double(total) }

    var text: String {
        if queued { return "Queued" }
        if verifying { return "Checking the file" }
        return total == 0 ? "Connecting" : "Downloading \(sizeLabel(done)) of \(sizeLabel(total))"
    }

    var hint: String {
        background ? "This can take a few minutes. It goes on while you use other apps." : "This can take a few minutes. Keep Hushpen open until it is done."
    }
}

/// How far a download is, and that waiting is normal.
struct DownloadLines: View {
    let download: DownloadState

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(download.text).monospacedDigit()
            Text(download.hint)
        }
        .font(.footnote).foregroundStyle(.secondary)
    }
}

/// The ring fills with the download, and a tap stops it.
struct CancelDownloadButton: View {
    let download: DownloadState
    let cancel: () -> Void

    var body: some View {
        Button(action: cancel) {
            ProgressRing(fraction: download.fraction).frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Cancel download")
    }
}
