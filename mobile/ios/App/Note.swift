import Foundation

/// A voice note, a recorded meeting, or a dictation that turned out to be a note.
struct Note: Codable, Identifiable, Hashable, Sendable {
    enum Kind: String, Codable, Sendable { case note, meeting }
    enum State: String, Codable, Sendable { case recording, waiting, done, failed }

    /// A stretch of the recording. The text is nil until the speech model has read it.
    struct Part: Codable, Hashable, Sendable {
        var start: Double
        var end: Double
        /// Counts from 0. Nil without speaker labels.
        var speaker: Int?
        var text: String?
    }

    let id: UUID
    let kind: Kind
    let createdAt: Date
    var state: State
    var seconds = 0.0
    /// Empty shows the first line of the text.
    var title = ""
    var parts: [Part] = []
    /// The names the person gave to the speakers.
    var names: [Int: String] = [:]
    var hasAudio = true
    // Desktop IDs need not be UUIDs. Only the local UUID enters a file path.
    var remoteID: String?
    var mirroredIn: String?
    var syncID: String { remoteID ?? id.uuidString }

    mutating func apply(_ row: SyncNote, store: String) {
        remoteID = row.id
        mirroredIn = store
        title = row.title
        guard text != row.body else { return }
        let paragraphs = row.body.components(separatedBy: "\n\n")
        if paragraphs.count == parts.count && !paragraphs.contains("") {
            for index in parts.indices { parts[index].text = paragraphs[index] }
        } else {
            parts = [Part(start: 0, end: seconds, text: row.body)]
        }
    }

    init(id: UUID = UUID(), kind: Kind, createdAt: Date = Date(), state: State = .recording) {
        self.id = id
        self.kind = kind
        self.createdAt = createdAt
        self.state = state
    }

    /// A note without a recording, from the text of a dictation.
    init(text: String, createdAt: Date = Date()) {
        self.init(kind: .note, createdAt: createdAt, state: .done)
        hasAudio = false
        parts = [Part(start: 0, end: 0, text: text)]
    }

    var text: String { parts.compactMap(\.text).filter { !$0.isEmpty }.joined(separator: "\n\n") }
    var speakers: [Int] { Set(parts.compactMap(\.speaker)).sorted() }
    /// How much of the recording has become text, from 0 to 1.
    var progress: Double { parts.isEmpty ? 0 : Double(parts.count { $0.text != nil }) / Double(parts.count) }

    var shownTitle: String {
        if !title.isEmpty { return title }
        return Self.firstLine(text) ?? (kind == .meeting ? "Meeting" : "Voice Note")
    }

    func name(of speaker: Int) -> String { names[speaker] ?? "Speaker \(speaker + 1)" }

    /// The first sentence or line, cut at a word.
    static func firstLine(_ text: String, most: Int = 60) -> String? {
        let line = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
        let end = line.firstIndex { ".!?".contains($0) }.map { line.index(after: $0) } ?? line.endIndex
        var title = String(line[..<end]).trimmingCharacters(in: .whitespaces)
        if title.hasSuffix(".") { title.removeLast() }
        guard !title.isEmpty else { return nil }
        guard title.count > most else { return title }
        let cut = title.prefix(most)
        return "\(cut.lastIndex(of: " ").map { cut[..<$0] } ?? cut)\u{2026}"
    }

    /// What is shared and copied: the title, then the text, with names and times when people are told apart.
    var shared: String {
        let body = speakers.isEmpty ? text : parts.compactMap { part in
            guard let text = part.text, !text.isEmpty else { return nil }
            return "\(part.speaker.map(name(of:)) ?? "") (\(clock(part.start)))\n\(text)"
        }.joined(separator: "\n\n")
        return title.isEmpty && speakers.isEmpty ? body : "\(shownTitle)\n\n\(body)"
    }

    /// Whether the title, the text or a speaker's name holds every word of the search.
    func matches(_ query: String) -> Bool {
        let words = query.split(separator: " ")
        guard !words.isEmpty else { return true }
        let all = "\(shownTitle) \(text) \(speakers.map(name(of:)).joined(separator: " "))"
        return words.allSatisfy { all.localizedStandardContains($0) }
    }
}

/// "0:07", "12:30", "1:02:03".
func clock(_ seconds: Double) -> String {
    let whole = max(0, Int(seconds))
    let (hours, minutes, rest) = (whole / 3600, whole / 60 % 60, whole % 60)
    return hours > 0 ? String(format: "%d:%02d:%02d", hours, minutes, rest) : String(format: "%d:%02d", minutes, rest)
}

/// Finds the dictations that are notes to keep, by how they begin.
/// shortcut: English only and in Swift; use the shared core's rules once it has them.
enum NoteDetector {
    /// Said to the phone. They do not belong to the note.
    private static let orders = ["note to self", "take a note", "make a note", "new note", "voice note", "write this down"]
    /// Part of the note.
    private static let openings = [
        "remind me to", "remember to", "don't forget to", "do not forget to", "to do list", "to-do list", "to do", "to-do", "todo",
        "shopping list", "grocery list", "packing list", "meeting notes", "notes from", "action items",
    ]

    /// The text of the note, or nil when the dictation is ordinary text.
    static func note(in dictation: String) -> String? {
        let text = dictation.trimmingCharacters(in: .whitespacesAndNewlines).replacing("\u{2019}", with: "'")
        let low = text.lowercased()
        if let order = orders.first(where: { starts(low, with: $0) }) {
            var rest = text.dropFirst(order.count).drop { !$0.isLetter && !$0.isNumber }
            for filler in ["that ", "to "] where rest.lowercased().hasPrefix(filler) { rest = rest.dropFirst(filler.count) }
            guard rest.contains(" ") else { return nil }
            return rest.prefix(1).uppercased() + rest.dropFirst()
        }
        // "To do that, we need" is no list, so the short openings need a mark behind them.
        guard let opening = openings.first(where: { starts(low, with: $0) }) else { return nil }
        let rest = low.dropFirst(opening.count)
        if opening.hasPrefix("to") && !(rest.first.map { ":.,-\n".contains($0) } ?? false) { return nil }
        return rest.contains(where: \.isLetter) ? text : nil
    }

    private static func starts(_ text: String, with words: String) -> Bool {
        guard text.hasPrefix(words) else { return false }
        return text.dropFirst(words.count).first.map { !$0.isLetter && !$0.isNumber } ?? true
    }
}
