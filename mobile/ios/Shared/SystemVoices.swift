import Foundation

/// A Hushpen voice that iOS can use in every app.
struct SystemVoice: Codable, Equatable {
    /// The core's id of the voice.
    let id: String
    let name: String
    /// A BCP 47 code, such as `en-GB`.
    let language: String
    let female: Bool

    /// The name iOS knows the voice by.
    var identifier: String { SystemVoices.prefix + id }
}

/// What the app shares with the extensions that speak outside of it. They cannot see the app's own folder and iOS gives
/// them no network, so the voice model has to be in the App Group.
struct SystemVoices: Codable, Equatable {
    static let prefix = "com.mandalsuraj.hushpen.voice."

    /// The voice model that all of them belong to.
    let model: String
    let bytes: Int64
    let voices: [SystemVoice]
    /// The voice and the speed chosen in Read Aloud. Empty is the default voice of the core.
    var chosen = ""
    var speed = 1.0

    static let group = "group.com.mandalsuraj.hushpen"
    static var root: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appendingPathComponent("system-voices", isDirectory: true)
    }
    private static func list(_ root: URL) -> URL { root.appendingPathComponent("voices.json") }

    /// Nil while no voice model is downloaded.
    static func read(_ root: URL?) -> SystemVoices? {
        guard let root, let data = try? Data(contentsOf: list(root)) else { return nil }
        return try? JSONDecoder().decode(Self.self, from: data)
    }

    var preferred: SystemVoice? { voices.first { $0.id == chosen } ?? voices.first { $0.id == "easton" } ?? voices.first }

    /// Shares the model in `source`, or takes the shared one away when `source` is nil. The files become hard links, so they
    /// take no more space, and a file that is deleted in the app stays whole here until this runs again.
    /// True when the list of voices changed, so iOS has to read it again.
    static func update(_ value: SystemVoices?, source: URL?, root: URL) throws -> Bool {
        let files = FileManager.default
        let before = read(root)
        guard let value, let source else {
            if files.fileExists(atPath: root.path) { try files.removeItem(at: root) }
            return before != nil
        }
        guard before != value else { return false }
        if before?.model != value.model || before?.bytes != value.bytes {
            if files.fileExists(atPath: root.path) { try files.removeItem(at: root) }
            let folder = root.appendingPathComponent("models/tts/\(value.model)", isDirectory: true)
            try files.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication])
            for file in try files.contentsOfDirectory(at: source, includingPropertiesForKeys: nil) {
                try files.linkItem(at: file, to: folder.appendingPathComponent(file.lastPathComponent))
            }
            var excluded = URLResourceValues()
            excluded.isExcludedFromBackup = true
            var place = root
            try place.setResourceValues(excluded)
        }
        // Last, so the list never names a voice whose files are not there.
        try JSONEncoder().encode(value).write(to: list(root), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        return before?.voices != value.voices
    }
}
