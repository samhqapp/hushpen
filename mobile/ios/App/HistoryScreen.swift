import SwiftUI
import UIKit

/// Every dictation this phone kept: one card each, grouped by day, with search.
struct HistoryScreen: View {
    let history: HistoryModel
    let models: ModelsModel
    let notes: NotesModel
    let practice: (() -> Void)?

    var body: some View {
        @Bindable var history = history
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 8) {
                if !history.notice.isEmpty { NoticeRow(text: history.notice) { history.notice = "" }.card() }
                ForEach(days(history.entries), id: \.day) { group in
                    Text(dayTitle(group.day))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 4)
                        .padding(.top, 10)
                        .accessibilityAddTraits(.isHeader)
                    ForEach(group.entries) { entry in
                        HistoryCard(entry: entry)
                            .contextMenu {
                                Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = entry.text }
                                ShareLink(item: entry.text)
                                Button("Save as Note", systemImage: "note.text.badge.plus") { notes.add(text: entry.text) }
                                Button("Delete", systemImage: "trash", role: .destructive) { Task { await history.delete(entry.id) } }
                            }
                    }
                }
                if history.hasMore {
                    ProgressView().frame(maxWidth: .infinity).padding(.vertical, 12)
                        .task { await history.loadMore() }
                }
            }
            .padding(.horizontal, 16)
        }
        .scrollEdgeFade()
        .background(Color(.systemGroupedBackground))
        .overlay {
            if history.loaded && history.entries.isEmpty {
                if history.query.isEmpty {
                    ContentUnavailableView {
                        Label("No dictations yet", systemImage: "clock")
                    } description: {
                        Text(howToDictate)
                    } actions: {
                        if let practice { Button("Try Dictation", action: practice).buttonStyle(.glassProminent).controlSize(.large) }
                    }
                } else {
                    ContentUnavailableView.search(text: history.query)
                }
            }
        }
        .navigationTitle("History")
        .toolbarTitleDisplayMode(.large)
        .searchable(text: $history.query, placement: .navigationBarDrawer(displayMode: .automatic), prompt: "Search")
        .toolbar {
            if !history.entries.isEmpty {
                Menu("Export", systemImage: "square.and.arrow.up.on.square") {
                    ForEach(HistoryExport.Format.allCases, id: \.self) { format in
                        ShareLink(item: history.export(format), preview: SharePreview(format.fileName)) { Text(format.title) }
                    }
                }
                .accessibilityIdentifier("history.export")
            }
        }
        .navigationDestination(for: HistoryEntry.self) { HistoryDetail(entry: $0, history: history, models: models, notes: notes) }
        .task(id: history.query) {
            if !history.query.isEmpty { try? await Task.sleep(for: .milliseconds(250)) }
            if !Task.isCancelled { await history.refresh() }
        }
    }

    private func days(_ entries: [HistoryEntry]) -> [(day: Date, entries: [HistoryEntry])] {
        var groups: [(day: Date, entries: [HistoryEntry])] = []
        for entry in entries {
            let day = Calendar.current.startOfDay(for: entry.date)
            if groups.last?.day == day { groups[groups.count - 1].entries.append(entry) } else { groups.append((day, [entry])) }
        }
        return groups
    }

    private func dayTitle(_ day: Date) -> String {
        if Calendar.current.isDateInToday(day) { return "Today" }
        if Calendar.current.isDateInYesterday(day) { return "Yesterday" }
        return day.formatted(.dateTime.weekday(.wide).day().month(.wide))
    }
}

/// One dictation, with one row under the text: the time, the stats, and a plain copy icon.
/// The time and the copy icon never shrink; the stats drop "Transcribed in" first, then end in an ellipsis.
struct HistoryCard: View {
    let entry: HistoryEntry
    @State private var copied = false

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            NavigationLink(value: entry) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(entry.text).font(.body).lineLimit(3).multilineTextAlignment(.leading)
                        .padding(.trailing, 2)
                    statsRow.padding(.top, 6)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("history.card")
            GlyphButton(symbol: copied ? "checkmark" : "doc.on.doc", label: "Copy", size: 16, action: copy)
                .padding(.trailing, -14)
        }
        .padding(.leading, 16).padding(.trailing, 16).padding(.top, 14)
        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 20, style: .continuous))
        .sensoryFeedback(.success, trigger: copied) { _, now in now }
    }

    private var time: String { entry.date.formatted(date: .omitted, time: .shortened) }

    private var statsRow: some View {
        HStack(spacing: 8) {
            Text(time).font(.footnote.weight(.semibold)).fixedSize()
            ViewThatFits(in: .horizontal) {
                Text(stats(took: true)).fixedSize()
                Text(stats(took: false)).fixedSize()
                Text(wordCount(entry.words)).lineLimit(1)
            }
            .font(.footnote).foregroundStyle(.secondary)
            Spacer(minLength: 0)
            Color.clear.frame(width: 44, height: 44)
        }
        .accessibilityElement(children: .combine)
    }

    private func stats(took: Bool) -> String {
        var parts = ["Spoke \(spokenLabel(entry.spokenMs))"]
        if took && entry.tookMs > 0 { parts.append("Transcribed in \(tookLabel(entry.tookMs))") }
        parts.append(wordCount(entry.words))
        return parts.joined(separator: " \u{B7} ")
    }

    private func copy() {
        UIPasteboard.general.string = entry.text
        copied = true
        Task { try? await Task.sleep(for: .seconds(1.5)); copied = false }
    }
}

/// History detail: the text in a card, then the facts about it, with Copy within thumb reach.
struct HistoryDetail: View {
    let entry: HistoryEntry
    let history: HistoryModel
    let models: ModelsModel
    let notes: NotesModel
    @State private var saved = false
    @Environment(\.dismiss) private var dismiss
    @State private var showsOriginal = false
    @State private var deleting = false
    @State private var copied = false

    private var shown: String { showsOriginal && !entry.rawText.isEmpty ? entry.rawText : entry.text }

    var body: some View {
        List {
            if !entry.rawText.isEmpty {
                Section {
                    Picker("Version", selection: $showsOriginal) {
                        Text("Cleaned up").tag(false)
                        Text("Original").tag(true)
                    }
                    .pickerStyle(.segmented)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
                }
            }
            Section {
                VStack(alignment: .leading, spacing: 16) {
                    Text(shown).font(.system(.title3)).textSelection(.enabled).accessibilityIdentifier("history.text")
                    Divider()
                    Text(stats).font(.subheadline).foregroundStyle(.secondary)
                }
                .padding(.vertical, 8)
            } footer: {
                Text(showsOriginal && !entry.rawText.isEmpty ? "Exactly what the speech model heard." : cleanupNote)
            }
            Section("Details") {
                LabeledContent("Speech model", value: modelName)
                LabeledContent("Cleanup", value: entry.cleanup == "used" ? "AI model" : "Basic rules")
                LabeledContent("Language", value: languageName(entry.language))
            }
        }
        .listSectionSpacing(20)
        .contentMargins(.top, 12, for: .scrollContent)
        .scrollEdgeFade()
        .background(Color(.systemGroupedBackground))
        .navigationTitle(entry.date.formatted(date: .omitted, time: .shortened))
        .navigationSubtitle(entry.date.formatted(.dateTime.weekday(.wide).day().month(.wide)))
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button(saved ? "Saved as a note" : "Save as Note", systemImage: saved ? "checkmark" : "note.text.badge.plus") {
                    notes.add(text: shown)
                    saved = true
                }
                .contentTransition(.symbolEffect(.replace))
                .disabled(saved)
                .accessibilityIdentifier("history.saveNote")
            }
        }
        .safeAreaInset(edge: .bottom) { actions }
        .sensoryFeedback(.success, trigger: copied) { _, now in now }
    }

    private var actions: some View {
        HStack(spacing: 12) {
            ShareLink(item: shown) { Image(systemName: "square.and.arrow.up").font(.title3).frame(width: 44, height: 44) }
                .buttonStyle(.glass).buttonBorderShape(.circle)
                .accessibilityLabel("Share")
            Button { copy(shown) } label: {
                Label(copied ? "Copied" : "Copy", systemImage: copied ? "checkmark" : "doc.on.doc")
                    .font(.headline).frame(maxWidth: .infinity, minHeight: 44)
            }
            .buttonStyle(.glassProminent).buttonBorderShape(.capsule)
            .accessibilityIdentifier("history.copy")
            Button(role: .destructive) { deleting = true } label: { Image(systemName: "trash").font(.title3).frame(width: 44, height: 44) }
                .buttonStyle(.glass).buttonBorderShape(.circle).tint(.red)
                .accessibilityLabel("Delete")
                .confirmationDialog("Delete this dictation?", isPresented: $deleting, titleVisibility: .visible) {
                    Button("Delete", role: .destructive) {
                        Task { await history.delete(entry.id); dismiss() }
                    }
                } message: { Text("It is removed from this \(deviceKind).") }
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
    }

    private var stats: String {
        var parts = ["Spoke \(spokenLabel(entry.spokenMs))"]
        if entry.tookMs > 0 { parts.append("Transcribed in \(tookLabel(entry.tookMs))") }
        parts.append(wordCount(entry.words))
        return parts.joined(separator: " \u{B7} ")
    }

    private var cleanupNote: String { entry.cleanup == "used" ? "Cleaned up with an AI model." : "Cleaned up without an AI model: filler words, capitals and punctuation." }

    private var modelName: String { models.models.first { $0.id == entry.modelId }?.name ?? (entry.modelId.isEmpty ? "Unknown" : entry.modelId) }

    private func copy(_ text: String) {
        UIPasteboard.general.string = text
        copied = true
        Task { try? await Task.sleep(for: .seconds(1.5)); copied = false }
    }
}
