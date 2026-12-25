import Foundation

/// The notes on this phone: a folder for each, with `note.json` and its recording. Nothing of it goes into a backup.
final class NoteStore: Sendable {
    private let root: URL

    init(data: URL) throws {
        root = data.appendingPathComponent("notes", isDirectory: true)
        // A meeting goes on while the phone is locked, so the files stay open to the app after the first unlock.
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true, attributes: [.protectionKey: PhoneRepository.historyProtection])
        var folder = root
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try folder.setResourceValues(values)
    }

    func all() -> [Note] {
        let folders = (try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)) ?? []
        return folders.compactMap { folder in
            guard let data = try? Data(contentsOf: folder.appendingPathComponent("note.json")) else { return nil }
            return try? JSONDecoder().decode(Note.self, from: data)
        }.sorted { $0.createdAt > $1.createdAt }
    }

    func save(_ note: Note) throws {
        try FileManager.default.createDirectory(at: folder(note.id), withIntermediateDirectories: true, attributes: [.protectionKey: PhoneRepository.historyProtection])
        try JSONEncoder().encode(note).write(to: folder(note.id).appendingPathComponent("note.json"), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    func delete(_ id: UUID) throws { try FileManager.default.removeItem(at: folder(id)) }

    /// Where the microphone writes. A CAF file stays readable when the app ends in the middle of a recording.
    func recording(_ id: UUID) -> URL { folder(id).appendingPathComponent("recording.caf") }
    /// The small copy that is kept once the text is there.
    func kept(_ id: UUID) -> URL { folder(id).appendingPathComponent("audio.m4a") }

    func audio(_ id: UUID) -> URL? {
        [kept(id), recording(id)].first { FileManager.default.fileExists(atPath: $0.path) }
    }

    /// The bytes of all recordings, for the Storage page.
    func audioBytes() -> UInt64 {
        all().compactMap { audio($0.id) }.reduce(0) { sum, file in
            sum + UInt64((try? file.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0)
        }
    }

    private func folder(_ id: UUID) -> URL { root.appendingPathComponent(id.uuidString, isDirectory: true) }
}
