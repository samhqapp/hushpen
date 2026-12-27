import AVFoundation
import SwiftUI
import Vision
import VisionKit

/// Settings pages for how the text is written: the person's words, the cleanup presets, and where else the work can
/// run. Each page reads the repository when it opens and after every change.

struct DictionaryScreen: View {
    let repository: PhoneRepository
    @State private var entries: [DictionaryEntry] = []
    @State private var editing: WordDraft?
    @State private var notice = ""

    var body: some View {
        List {
            if !notice.isEmpty { Section { NoticeRow(text: notice) { notice = "" } } }
            Section {
                ForEach(entries, id: \.id) { entry in
                    Button { editing = WordDraft(id: entry.id, phrase: entry.phrase, heardAs: entry.heardAs ?? "") } label: {
                        VStack(alignment: .leading) {
                            Text(entry.phrase)
                            if let heard = entry.heardAs { Text("Heard as \(heard)").font(.footnote).foregroundStyle(.secondary) }
                        }
                    }
                    .foregroundStyle(.primary)
                }
                .onDelete { offsets in
                    let ids = offsets.map { entries[$0].id }
                    change { words in for id in ids { try words.delete(id: id) } }
                }
                Button("Add a Word", systemImage: "plus") { editing = WordDraft() }
                    .accessibilityIdentifier("dictionary.add")
            } footer: {
                Text("Use Heard as to replace a spoken phrase. For a snippet, enter the saved text in Write as and a name like “snippet signature” in Heard as. Say that name on its own.")
            }
        }
        .navigationTitle("Dictionary")
        .task { read() }
        .sheet(item: $editing) { draft in
            WordForm(draft: draft) { saved in
                change { words in
                    let heard = saved.heardAs.isEmpty ? nil : saved.heardAs
                    if let id = saved.id { _ = try words.update(id: id, phrase: saved.phrase, heardAs: heard) }
                    else { _ = try words.add(phrase: saved.phrase, heardAs: heard) }
                }
            }
        }
    }

    private func read() {
        do { entries = try repository.words.list() } catch { notice = phoneError(error) }
    }

    private func change(_ body: (Dictionary) throws -> Void) {
        do {
            try body(repository.words)
            try repository.shareSnippets()
            notice = ""
        } catch { notice = phoneError(error) }
        read()
    }
}

struct WordDraft: Identifiable {
    var id: Int64?
    var phrase = ""
    var heardAs = ""
}

private struct WordForm: View {
    @State var draft: WordDraft
    let save: (WordDraft) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                TextField("Write as", text: $draft.phrase).accessibilityIdentifier("dictionary.phrase")
                TextField("Heard as (optional)", text: $draft.heardAs).accessibilityIdentifier("dictionary.heardAs")
            }
            .autocorrectionDisabled()
            .navigationTitle(draft.id == nil ? "New Word" : "Edit Word")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { save(draft); dismiss() }.disabled(draft.phrase.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
        .presentationDetents([.medium])
    }
}

struct PresetsScreen: View {
    let repository: PhoneRepository
    @State private var presets: [Preset] = []
    @State private var chosen = Preset.general
    @State private var editing: Preset?
    @State private var notice = ""

    var body: some View {
        List {
            if !notice.isEmpty { Section { NoticeRow(text: notice) { notice = "" } } }
            Section {
                ForEach(presets) { preset in
                    HStack {
                        Button { change { $0.preset = preset.id } } label: {
                            HStack {
                                Image(systemName: "checkmark").opacity(preset.id == chosen ? 1 : 0).accessibilityHidden(true)
                                Text(preset.name)
                                Spacer(minLength: 0)
                            }
                            .contentShape(Rectangle())
                        }
                        .foregroundStyle(.primary)
                        .accessibilityAddTraits(preset.id == chosen ? .isSelected : [])
                        Button("Edit \(preset.name)", systemImage: "info.circle") { editing = preset }.labelStyle(.iconOnly)
                    }
                    .buttonStyle(.borderless)
                }
                Button("New Preset", systemImage: "plus") { editing = Preset(id: "", name: "", prompt: "") }
            } footer: {
                Text("Text Cleanup follows the chosen preset. A preset of your own needs a cleanup model that takes instructions.")
            }
        }
        .navigationTitle("Cleanup Preset")
        .task { read() }
        .sheet(item: $editing) { preset in
            PresetForm(preset: preset) { saved in
                let builtIns = repository.builtInPresets
                change { try $0.keep(saved, builtIns: builtIns) { validCleanupPrompt(prompt: $0) } }
            } drop: {
                change { $0.drop(preset: preset.id) }
            }
        }
    }

    private func read() {
        let choices = repository.choices
        presets = choices.presets(builtIns: repository.builtInPresets)
        chosen = choices.presetID
    }

    private func change(_ body: (inout PhoneSettings) throws -> Void) {
        do {
            try repository.change(body)
            repository.sharePresets()
            notice = ""
        } catch { notice = phoneError(error) }
        read()
    }
}

private struct PresetForm: View {
    @State var preset: Preset
    let save: (Preset) -> Void
    let drop: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var asking = false

    private var new: Bool { preset.id.isEmpty }
    private var builtIn: Bool { !new && preset.builtIn }

    var body: some View {
        NavigationStack {
            Form {
                if !builtIn { TextField("Name", text: $preset.name) }
                Section("Prompt") { TextEditor(text: $preset.prompt).frame(minHeight: 160).accessibilityLabel("Prompt") }
                if !new {
                    Button(builtIn ? "Reset Prompt" : "Delete Preset", role: .destructive) { asking = true }
                        .confirmationDialog(builtIn ? "Reset this prompt?" : "Delete this preset?", isPresented: $asking, titleVisibility: .visible) {
                            Button(builtIn ? "Reset" : "Delete", role: .destructive) { drop(); dismiss() }
                        }
                }
            }
            .navigationTitle(new ? "New Preset" : preset.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Done") { save(preset); dismiss() } }
            }
        }
    }
}

struct ComputerScreen: View {
    let repository: PhoneRepository
    @State private var desktops: [RemoteDesktop] = []
    @State private var chosen = ComputerChoice()
    @State private var code = ""
    @State private var address = ""
    @State private var pairing = false
    @State private var scanning = false
    @State private var notice = ""

    var body: some View {
        List {
            if !notice.isEmpty { Section { NoticeRow(text: notice) { notice = "" } } }
            SyncSection(repository: repository, desktops: desktops)
            ForEach(desktops, id: \.id) { desktop in
                Section(desktop.name) {
                    Toggle("Speech", isOn: use(\.speech, desktop.id))
                    Toggle("Cleanup", isOn: use(\.cleanup, desktop.id))
                    LabeledContent("Address", value: desktop.address)
                    Button("Forget", role: .destructive) { forget(desktop.id) }
                }
            }
            Section {
                if DataScannerViewController.isSupported {
                    Button("Scan QR Code", systemImage: "qrcode.viewfinder") {
                        Task {
                            guard await AVCaptureDevice.requestAccess(for: .video), DataScannerViewController.isAvailable else {
                                notice = "The camera is unavailable. Enter the code and address below."
                                return
                            }
                            if !pairing { scanning = true }
                        }
                    }
                    .disabled(pairing)
                    .accessibilityIdentifier("computer.scan")
                }
                TextField("8-digit code", text: $code).keyboardType(.numberPad).accessibilityIdentifier("computer.code")
                TextField("Address, such as 192.168.1.5:47321", text: $address)
                    .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                    .accessibilityIdentifier("computer.address")
                Button(pairing ? "Pairing\u{2026}" : "Pair") { pair() }
                    .disabled(pairing || code.isEmpty || address.isEmpty)
                    .accessibilityIdentifier("computer.pair")
            } header: {
                Text("Pair a computer")
            } footer: {
                Text("Run \u{201C}hushpen-host pair\u{201D} on your computer to get a pairing code. Turn on Speech to send it your recordings or Cleanup to send it your text.")
            }
        }
        .navigationTitle("Paired Computer")
        .task { read() }
        .sheet(isPresented: $scanning) {
            NavigationStack {
                PairingScanner { payload in
                    guard scanning else { return }
                    scanning = false
                    if let payload { pair(qr: payload) }
                    else { notice = "Could not scan a QR code. Enter the code and address below." }
                }
                .navigationTitle("Tap your computer’s QR code")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { scanning = false } }
                }
            }
        }
    }

    private func use(_ part: WritableKeyPath<ComputerChoice, String?>, _ id: String) -> Binding<Bool> {
        Binding(get: { chosen[keyPath: part] == id }, set: { on in
            change { settings in
                var computer = settings.computer ?? ComputerChoice()
                computer[keyPath: part] = on ? id : nil
                settings.computer = computer
            }
        })
    }

    private func read() {
        desktops = repository.remote.desktops()
        chosen = repository.choices.computer ?? ComputerChoice()
    }

    private func change(_ body: (inout PhoneSettings) throws -> Void) {
        do {
            try repository.change(body)
            notice = ""
        } catch { notice = phoneError(error) }
        read()
    }

    private func forget(_ id: String) {
        do {
            try repository.change { $0.computer = $0.computer?.without(id) }
            try repository.remote.forget(id: id)
            notice = ""
        } catch { notice = phoneError(error) }
        read()
    }

    private func pair(qr: String? = nil) {
        guard !pairing else { return }
        pairing = true
        let (remote, typed, host) = (repository.remote, code, address)
        Task {
            do {
                _ = try await Task.detached {
                    if let qr { return try remote.pairQr(payload: qr, name: "") }
                    return try remote.pairCode(code: typed, address: host, name: "")
                }.value
                code = ""
                notice = ""
            } catch { notice = phoneError(error) }
            pairing = false
            read()
        }
    }
}

/// Tapping the highlighted code selects the computer. Only the core interprets the payload.
private struct PairingScanner: UIViewControllerRepresentable {
    let finish: (String?) -> Void

    @MainActor final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let finish: (String?) -> Void
        init(finish: @escaping (String?) -> Void) { self.finish = finish }

        func dataScanner(_ scanner: DataScannerViewController, didTapOn item: RecognizedItem) {
            guard case .barcode(let barcode) = item else { return }
            scanner.stopScanning()
            finish(barcode.payloadStringValue)
        }

        func dataScanner(_ scanner: DataScannerViewController, becameUnavailableWithError error: DataScannerViewController.ScanningUnavailable) {
            finish(nil)
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(finish: finish) }

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        Task { @MainActor [weak scanner] in
            do { try scanner?.startScanning() }
            catch { finish(nil) }
        }
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}

    static func dismantleUIViewController(_ scanner: DataScannerViewController, coordinator: Coordinator) {
        scanner.delegate = nil
        scanner.stopScanning()
    }
}

struct ServerScreen: View {
    let repository: PhoneRepository
    @State private var server = ServerChoice()
    @State private var notice = ""

    var body: some View {
        Form {
            if !notice.isEmpty { Section { NoticeRow(text: notice) { notice = "" } } }
            Section {
                TextField("https://api.example.com/v1", text: $server.url).keyboardType(.URL).accessibilityIdentifier("server.url")
                SecureField("API key (optional)", text: $server.key).accessibilityIdentifier("server.key")
            } header: {
                Text("Address")
            } footer: {
                Text("A server that speaks the OpenAI API. The key stays in a locked file on this \(deviceKind).")
            }
            Section("Speech") {
                TextField("Speech model", text: $server.speechModel)
                Toggle("Use for speech", isOn: $server.usesSpeech)
            }
            Section {
                TextField("Cleanup model", text: $server.cleanupModel)
                Toggle("Use for cleanup and edits", isOn: $server.usesCleanup)
            } header: {
                Text("Cleanup")
            } footer: {
                Text("What is on here goes to the server: recordings for speech, text and your dictionary words for cleanup. A paired computer that is turned on comes first.")
            }
        }
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .navigationTitle("Your Server")
        .task { server = repository.choices.server ?? ServerChoice() }
        .onDisappear { save() }
        .toolbar { Button("Save") { save() } }
    }

    private func save() {
        let next = server.trimmed
        guard next != (repository.choices.server ?? ServerChoice()) else { return }
        do {
            try repository.change { $0.server = next }
            notice = ""
        } catch { notice = phoneError(error) }
    }
}
