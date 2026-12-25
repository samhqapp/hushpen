import SwiftUI

/// Voice notes, meetings, and the dictations that were notes: newest first, with search.
struct NotesScreen: View {
    let notes: NotesModel
    let speechReady: Bool
    let record: (Note.Kind) -> Void
    let showModels: () -> Void
    @State private var query = ""
    @State private var kind: Note.Kind?
    @State private var deleting: Note?

    private var found: [Note] { notes.notes.filter { (kind == nil || $0.kind == kind) && $0.matches(query) } }

    var body: some View {
        List {
            if !notes.notice.isEmpty { Section { NoticeRow(text: notes.notice) { notes.notice = "" } } }
            if !speechReady, notes.notes.contains(where: { $0.state == .waiting }) {
                Section {
                    Button(action: showModels) { RowTitle(title: "Download a speech model", symbol: "arrow.down.circle", detail: "Your recordings are transcribed after that.") }
                        .foregroundStyle(.primary)
                }
            }
            if !notes.notes.isEmpty {
                Picker("Show", selection: $kind) {
                    Text("All").tag(Note.Kind?.none)
                    Text("Notes").tag(Note.Kind?.some(.note))
                    Text("Meetings").tag(Note.Kind?.some(.meeting))
                }
                .pickerStyle(.segmented)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
                .accessibilityIdentifier("notes.kind")
            }
            ForEach(months(found), id: \.title) { group in
                Section(group.title) {
                    ForEach(group.notes) { note in
                        NavigationLink(value: note.id) { NoteRow(note: note, working: notes.working == note.id, query: query) }
                            .accessibilityIdentifier("notes.row")
                            .swipeActions {
                                Button("Delete", systemImage: "trash", role: .destructive) { deleting = note }.tint(.red)
                                ShareLink(item: note.shared).tint(.blue)
                            }
                            .contextMenu {
                                Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = note.shared }
                                ShareLink(item: note.shared)
                                Button("Delete", systemImage: "trash", role: .destructive) { deleting = note }
                            }
                    }
                }
            }
        }
        .listSectionSpacing(16)
        .scrollEdgeFade()
        .background(Color(.systemGroupedBackground))
        .animation(.snappy(duration: 0.25), value: found.map(\.id))
        .overlay {
            if notes.notes.isEmpty { empty } else if found.isEmpty {
                if query.isEmpty { ContentUnavailableView(kind == .meeting ? "No meetings yet" : "No notes yet", systemImage: kind == .meeting ? "person.2" : "note.text") }
                else { ContentUnavailableView.search(text: query) }
            }
        }
        .navigationTitle("Notes")
        .toolbarTitleDisplayMode(.large)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .automatic), prompt: "Search")
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Record a meeting", systemImage: "person.2") { record(.meeting) }.accessibilityIdentifier("notes.meeting")
                Button("Record a voice note", systemImage: "mic") { record(.note) }.accessibilityIdentifier("notes.note")
            }
        }
        .navigationDestination(for: UUID.self) { NoteDetail(id: $0, notes: notes, query: query, speechReady: speechReady, showModels: showModels) }
        .confirmationDialog("Delete this note?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible, presenting: deleting) { note in
            Button("Delete", role: .destructive) { notes.delete(note.id) }
        } message: { _ in Text("The text and the recording are removed from this \(deviceKind).") }
    }

    private var empty: some View {
        ContentUnavailableView {
            Label("No notes yet", systemImage: "note.text")
        } description: {
            Text("Record a voice note or a meeting. A dictation that starts with \u{201C}note to self\u{201D} comes here, too.")
        } actions: {
            Button("Voice Note", systemImage: "mic.fill") { record(.note) }.buttonStyle(.glassProminent).controlSize(.large)
            Button("Meeting", systemImage: "person.2.fill") { record(.meeting) }.buttonStyle(.glass).controlSize(.large)
        }
    }

    private func months(_ notes: [Note]) -> [(title: String, notes: [Note])] {
        notes.reduce(into: []) { groups, note in
            let title = Calendar.current.isDateInToday(note.createdAt) ? "Today"
                : Calendar.current.isDateInYesterday(note.createdAt) ? "Yesterday" : note.createdAt.formatted(.dateTime.month(.wide).year())
            if groups.last?.title == title { groups[groups.count - 1].notes.append(note) } else { groups.append((title, [note])) }
        }
    }
}

private struct NoteRow: View {
    let note: Note
    let working: Bool
    let query: String

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: note.kind == .meeting ? "person.2" : note.hasAudio ? "mic" : "note.text")
                .foregroundStyle(.tint)
                .frame(width: 26, height: 22)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(note.shownTitle).font(.headline).lineLimit(1)
                status
                Text(facts).font(.footnote).foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var status: some View {
        switch note.state {
        case .waiting where working: Text("Turning speech into text").font(.subheadline).foregroundStyle(.secondary)
        case .waiting, .recording: Text("Not transcribed yet").font(.subheadline).foregroundStyle(.secondary)
        case .failed: Text("Transcription failed. Open to try again.").font(.subheadline).foregroundStyle(.orange)
        case .done:
            if let line = snippet { Text(line).font(.subheadline).foregroundStyle(.secondary).lineLimit(2) }
        }
    }

    /// The place the search found, or what follows the title.
    private var snippet: String? {
        let text = note.text.split(whereSeparator: \.isNewline).joined(separator: " ")
        guard !text.isEmpty else { return "No speech was heard." }
        if let word = query.split(separator: " ").first, let range = text.localizedStandardRange(of: word) {
            let from = text.index(range.lowerBound, offsetBy: -30, limitedBy: text.startIndex) ?? text.startIndex
            return (from == text.startIndex ? "" : "\u{2026}") + text[from...]
        }
        if note.title.isEmpty, let first = Note.firstLine(text), !first.hasSuffix("\u{2026}") {
            let rest = text.dropFirst(first.count).drop { !$0.isLetter && !$0.isNumber }
            return rest.isEmpty ? nil : String(rest)
        }
        return text
    }

    private var facts: String {
        var facts = [note.createdAt.formatted(Calendar.current.isDateInToday(note.createdAt) || Calendar.current.isDateInYesterday(note.createdAt)
            ? .dateTime.hour().minute() : .dateTime.day().month(.abbreviated))]
        if note.seconds > 0 { facts.append(clock(note.seconds)) }
        if !note.speakers.isEmpty { facts.append(note.speakers.count == 1 ? "1 speaker" : "\(note.speakers.count) speakers") }
        if !note.hasAudio && note.seconds == 0 { facts.append("From a dictation") }
        return facts.joined(separator: " \u{B7} ")
    }
}
