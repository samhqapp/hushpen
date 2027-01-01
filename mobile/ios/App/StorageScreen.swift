import Speakers
import SwiftUI

/// What Hushpen keeps on the phone, with a way to remove each part.
struct StorageScreen: View {
    private enum Item: Hashable {
        case model(String), retired(String), speakers, recordings

        /// What deleting it means.
        var consequence: String {
            switch self {
            case .model: "You can download it again."
            case .retired, .speakers: "Hushpen no longer offers this model on phones and tablets, so you cannot download it again."
            case .recordings: "Their text stays."
            }
        }
    }

    let models: ModelsModel
    let notes: NotesModel
    @State private var recordings: UInt64 = 0
    @State private var deleting: Item?

    private var stored: [Model] { models.models.filter { $0.kind != .systemCleanup && $0.status != .missing } }
    private var total: UInt64 { stored.reduce(0) { $0 + $1.bytes } + models.retired.reduce(0) { $0 + $1.bytes } + (notes.speakersReady ? SpeakerModel.bytes : 0) + recordings }

    var body: some View {
        List {
            if !models.notice.isEmpty { Section { NoticeRow(text: models.notice) { models.notice = "" } } }
            if !notes.notice.isEmpty { Section { NoticeRow(text: notes.notice) { notes.notice = "" } } }
            Section { LabeledContent("Used by Hushpen", value: sizeLabel(total)).font(.headline) }
            Section("Models") {
                ForEach(stored, id: \.id) { model in
                    row(model.name, detail: model.id == models.selectedModel || model.id == models.selectedCleanupModel ? "In use" : nil, bytes: model.bytes, .model(model.id))
                        .disabled(models.busy || models.downloads[model.id] != nil)
                }
                ForEach(models.retired, id: \.id) { model in
                    row(model.name, detail: "No longer used", bytes: model.bytes, .retired(model.id))
                        .disabled(models.busy || models.downloads[model.id] != nil)
                }
                if notes.speakersReady { row("Speaker labels", detail: "No longer used", bytes: SpeakerModel.bytes, .speakers).disabled(notes.working != nil) }
                if stored.isEmpty && models.retired.isEmpty && !notes.speakersReady { Text("No models are downloaded.").foregroundStyle(.secondary) }
            }
            // Earlier versions kept recordings of any length. This is the only way to get their space back.
            if recordings > 0 { Section("Recordings") { row("Saved recordings", detail: nil, bytes: recordings, .recordings) } }
        }
        .scrollEdgeFade(over: Color(.systemGroupedBackground))
        .background(Color(.systemGroupedBackground))
        .navigationTitle("Storage")
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .task {
            await models.refresh()
            recordings = await notes.audioBytes()
        }
    }

    private func row(_ title: String, detail: String?, bytes: UInt64, _ item: Item) -> some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                if let detail { Text(detail).font(.subheadline).foregroundStyle(.secondary) }
            }
            Spacer(minLength: 8)
            Text(sizeLabel(bytes)).foregroundStyle(.secondary)
            GlyphButton(symbol: "trash", label: "Delete \(title)", size: 17, color: .red) { deleting = item }
                .padding(.trailing, -12)
                .confirmationDialog(question(item), isPresented: Binding(get: { deleting == item }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible) {
                    Button("Delete", role: .destructive) { delete(item) }
                } message: { Text(item.consequence) }
        }
        .accessibilityElement(children: .contain)
    }

    private func question(_ item: Item) -> String {
        switch item {
        case .model(let id): "Delete \(models.models.first { $0.id == id }?.name ?? "this model")?"
        case .retired(let id): "Delete \(models.retired.first { $0.id == id }?.name ?? "this model")?"
        case .speakers: "Delete the speaker model?"
        case .recordings: "Delete all finished recordings?"
        }
    }

    private func delete(_ item: Item) {
        switch item {
        case .model(let id), .retired(let id): Task { await models.delete(id) }
        case .speakers: notes.deleteSpeakers()
        case .recordings:
            notes.deleteAudio()
            Task { recordings = await notes.audioBytes() }
        }
    }
}
