import SwiftUI

extension SyncStatus {
    var actionTitle: String? {
        switch phase {
        case .off, .running: nil
        default: canRetry ? "Retry" : "Sync Now"
        }
    }
}

struct SyncSection: View {
    let repository: PhoneRepository
    let desktops: [RemoteDesktop]
    @AppStorage("lastSynced") private var lastSynced = 0.0
    @State private var status: SyncStatus?
    @State private var code = ""
    @State private var revealed: String?
    @State private var busy = false
    @State private var syncing = false
    @State private var stopping = false
    @State private var error: String?

    var body: some View {
        Section {
            if let status {
                if status.phase == .off {
                    SecureField("Sync code from another device", text: $code)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    Button(code.isEmpty ? "Start New Sync" : "Join Sync") {
                        perform("Could not start sync. Check the code and try again.") {
                            try await repository.startSync(code: code.isEmpty ? nil : code.trimmingCharacters(in: .whitespacesAndNewlines))
                            code = ""
                        }
                    }
                } else {
                    LabeledContent("Last synced", value: lastSynced == 0 ? "Never" :
                        Date(timeIntervalSince1970: lastSynced).formatted(date: .abbreviated, time: .shortened))
                    if desktops.isEmpty { Text("Pair a computer below") }
                    if let title = status.actionTitle {
                        ForEach(desktops, id: \.id) { desktop in
                            Button("\(title) · \(desktop.name)") {
                                perform("Could not sync. Try again.") {
                                    syncing = true
                                    self.status = try await repository.syncNow(id: desktop.id)
                                }
                            }
                        }
                    }
                    Button(revealed == nil ? "Show Sync Code" : "Hide Sync Code") {
                        if revealed != nil { revealed = nil }
                        else {
                            perform("Could not read the code. Try again.") {
                                revealed = try await repository.syncCode()
                            }
                        }
                    }
                    if let revealed { Text(verbatim: revealed).textSelection(.enabled) }
                    Button("Stop Sync", role: .destructive) { stopping = true }
                        .confirmationDialog("Stop syncing this device?", isPresented: $stopping, titleVisibility: .visible) {
                            Button("Stop", role: .destructive) {
                                perform("Could not stop sync. Try again.") {
                                    try await repository.stopSync()
                                    revealed = nil
                                }
                            }
                        } message: {
                            Text("Your notes and history stay here. Keep the code to join again.")
                        }
                }
            } else if busy { ProgressView() }
            else { Button("Retry") { load() } }
        } header: {
            Text("Encrypted Sync")
        } footer: {
            Text(syncing ? "Syncing…" : error ?? status?.text ?? "")
        }
        .disabled(busy)
        .task { load() }
    }

    private func load() {
        perform("Could not check sync. Try again.") {}
    }

    private func perform(_ message: String, action: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        error = nil
        Task {
            defer { busy = false; syncing = false }
            do {
                try await action()
                status = try await repository.syncStatus()
                while status?.phase == .running {
                    try await Task.sleep(for: .milliseconds(500))
                    status = try await repository.syncStatus()
                }
            } catch { self.error = message }
        }
    }
}
