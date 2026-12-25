import Security
import SwiftUI

/// The person's Hugging Face token, in the Keychain of this device only: no backup and no iCloud gets it.
struct TokenStore {
    var service = "com.mandalsuraj.hushpen.huggingface"

    private var query: [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: "token"]
    }

    func read() -> String? {
        var item: CFTypeRef?
        var wanted = query
        wanted[kSecReturnData] = true
        guard SecItemCopyMatching(wanted as CFDictionary, &item) == errSecSuccess, let data = item as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    func save(_ token: String) throws {
        delete()
        var new = query
        new[kSecValueData] = Data(token.utf8)
        new[kSecAttrAccessible] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let status = SecItemAdd(new as CFDictionary, nil)
        guard status == errSecSuccess else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
    }

    func delete() { SecItemDelete(query as CFDictionary) }
}

/// Downloads that wait for a Hugging Face token.
struct TokenRequest: Identifiable {
    let id = UUID()
    let entries: [VoiceModel]
    /// Why the saved token did not do. Empty when there is none yet.
    let reason: String
}

extension View {
    /// Shows the steps to a token when a download needs one. Only the page in front may do it.
    @MainActor func asksForToken(_ model: ReadAloudModel, active: Bool = true) -> some View {
        let request = active ? model.asking : nil
        // The download starts only once the sheet is gone: a refused token opens it again.
        return sheet(item: Binding(get: { request }, set: { if $0 == nil { model.asking = nil } }), onDismiss: { Task { await model.resume() } }) {
            HuggingFaceSheet(request: $0, model: model)
        }
    }
}

private struct HuggingFaceSheet: View {
    let request: TokenRequest
    let model: ReadAloudModel
    @Environment(\.dismiss) private var dismiss
    @State private var token = ""
    @State private var notice = ""

    private var typed: String { token.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var name: String { request.entries.first?.name ?? "This model" }

    var body: some View {
        NavigationStack {
            List {
                if !request.reason.isEmpty { Section { NoticeRow(text: request.reason).accessibilityIdentifier("token.reason") } }
                Section {
                    step(1, "Open the page of the model, sign in with a free Hugging Face account and accept the terms.") {
                        link("Open Model Page", request.entries.first?.sourcePage)
                    }
                    step(2, "Create a token with Read access and copy it.") {
                        link("Open Token Settings", "https://huggingface.co/settings/tokens")
                    }
                    step(3, "Paste the token here.") {
                        SecureField(model.hasToken ? "New token" : "Token", text: $token)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .submitLabel(.done)
                            .onSubmit(save)
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("token.field")
                    }
                } header: {
                    Text("\(name) needs a Hugging Face token")
                }
                Section {
                    if !notice.isEmpty { NoticeRow(text: notice) }
                    // The usual fix is to accept the terms, and the saved token is right then.
                    Button(typed.isEmpty && model.hasToken ? "Try Again With the Saved Token" : "Save and Download", action: save)
                        .disabled(typed.isEmpty && !model.hasToken)
                        .accessibilityIdentifier("token.save")
                } footer: {
                    Text("The token stays on this \(deviceKind) and is sent only to Hugging Face.")
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .scrollEdgeFade()
            .background(Color(.systemGroupedBackground))
            .navigationTitle("Hugging Face")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() }.accessibilityIdentifier("token.cancel") }
            }
        }
        .presentationDetents([.large])
    }

    private func step(_ number: Int, _ text: String, @ViewBuilder content: () -> some View) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text("\(number)").font(.headline).monospacedDigit().foregroundStyle(.tint).accessibilityLabel("Step \(number)")
            VStack(alignment: .leading, spacing: 0) {
                Text(text)
                content()
            }
        }
    }

    @ViewBuilder private func link(_ title: String, _ address: String?) -> some View {
        if let address, let url = URL(string: address) {
            Link(destination: url) { Text(title).font(.subheadline.weight(.semibold)).frame(minHeight: 44).contentShape(Rectangle()) }
                .buttonStyle(.borderless)
        }
    }

    private func save() {
        guard !typed.isEmpty || model.hasToken else { return }
        do { try model.answer(request, token: typed) }
        catch { notice = "The token could not be saved on this \(deviceKind). Try again." }
    }
}
