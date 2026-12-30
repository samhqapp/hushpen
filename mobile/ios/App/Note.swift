import Foundation

/// A voice note or a meeting of an earlier version, a note from a paired computer, or the saved recording of a
/// dictation that ended without text.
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
    var title = ""
    var parts: [Part] = []
    /// The names the person gave to the speakers.
    var names: [Int: String] = [:]
    var hasAudio = true
    /// The recording of a dictation. Its text goes to History. Nil in the files of earlier versions.
    var rescued: Bool?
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

    /// A note without a recording.
    init(text: String, createdAt: Date = Date()) {
        self.init(kind: .note, createdAt: createdAt, state: .done)
        hasAudio = false
        parts = [Part(start: 0, end: 0, text: text)]
    }

    var text: String { parts.compactMap(\.text).filter { !$0.isEmpty }.joined(separator: "\n\n") }
}
