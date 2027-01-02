import Foundation
import notify

struct KeyboardHeartbeat: Codable, Equatable {
    let seenAt: Date
    let hasFullAccess: Bool

    static func read(root: URL?, now: Date = Date()) -> KeyboardHeartbeat? {
        guard let root else { return nil }
        let file = root.appendingPathComponent("keyboard-status.json")
        guard let size = (try? file.resourceValues(forKeys: [.fileSizeKey]))?.fileSize,
              size <= 4096,
              let data = try? Data(contentsOf: file),
              data.count <= 4096,
              let value = try? JSONDecoder().decode(Self.self, from: data),
              value.seenAt <= now else { return nil }
        return value
    }

    func write(root: URL?) throws {
        guard let root else { throw FlowSessionError.unavailable }
        var options: Data.WritingOptions = [.atomic]
        #if os(iOS)
        options.insert(.completeFileProtectionUnlessOpen)
        #endif
        try JSONEncoder().encode(self).write(to: root.appendingPathComponent("keyboard-status.json"), options: options)
    }
}

/// Settings in the App Group. The app's Settings page and the keyboard's own settings both change them.
enum KeyboardSetting {
    static let leftHandedKey = "leftHandedKeyboard"
    static let hapticsKey = "keyboardHapticStrength"
    /// The on and off switch of 2.5.0 and before.
    static let hapticsSwitchKey = "keyboardHaptics"
    static let cleanupKey = "textCleanup"
    static let presetsKey = "keyboardPresets"
    static let presetKey = "keyboardPreset"
    static let suggestionsKey = "keyboardSuggestions"
    static let correctionKey = "keyboardCorrection"
    static let gifsKey = "gifSearch"
    static let gifsNotice = "Shows GIFs from KLIPY. KLIPY gets your search words, your network address and which GIFs you look at, and may use them for ads. Nothing is sent while this is off."
    /// A keyboard without Full Access cannot open Settings, so its texts give the whole way.
    static let accessPath = "Settings > General > Keyboard > Keyboards > Hushpen > Allow Full Access"
    static let readyMinutesKey = "readyMinutes"
    static let voicePictureKey = "keyboardVoicePicture"
    /// Opens the app on its Settings page.
    static let page = URL(string: "hushpen://settings")!
    static var defaults: UserDefaults? { UserDefaults(suiteName: FlowSessionStore.groupIdentifier) }

    /// Mirrors the strip: dictate on the left, Undo and Redo on the right. Off without Full Access.
    static var leftHanded: Bool { defaults?.bool(forKey: leftHandedKey) ?? false }
    /// A tap on every key. Who switched it off before keeps it off.
    static var haptics: HapticStrength { haptics(defaults) }
    static func haptics(_ defaults: UserDefaults?) -> HapticStrength {
        if let chosen = defaults?.string(forKey: hapticsKey).flatMap(HapticStrength.init) { return chosen }
        return defaults?.object(forKey: hapticsSwitchKey) as? Bool == false ? .off : .medium
    }
    /// Text cleanup. The app does the cleaning and takes a choice made in the keyboard over from here.
    static var cleanup: Bool { defaults?.bool(forKey: cleanupKey) ?? false }
    /// The words over the keys, on until someone turns them off.
    static var suggestions: Bool { defaults?.object(forKey: suggestionsKey) as? Bool ?? true }
    static var correction: Bool { defaults?.object(forKey: correctionKey) as? Bool ?? true }
    /// The GIF search asks a service on the internet, so it waits for the user's yes.
    static var gifs: Bool { defaults?.bool(forKey: gifsKey) ?? false }
    /// How long the microphone stays ready after its last use, so the next dictation starts without a trip to the app.
    /// 0 is off, and only a person sets it: who never chose gets the default, also after an update.
    static var readyMinutes: Int { readyMinutes(defaults) }
    static func readyMinutes(_ defaults: UserDefaults?) -> Int { defaults?.object(forKey: readyMinutesKey) as? Int ?? readyDefault }
    static let readyDefault = 5
    static let readyChoices = [0, 5, 10, 15, 30, 45, 60]
    static func readyName(_ minutes: Int) -> String { minutes == 0 ? "Off" : minutes == 60 ? "1 hour" : "\(minutes) min" }
    /// What moves with the voice while the microphone listens.
    static func voicePicture(_ defaults: UserDefaults?) -> VoicePicture { defaults?.string(forKey: voicePictureKey).flatMap(VoicePicture.init) ?? .liquid }
}

/// Only explicit snippets belong in the keyboard. Keep ordinary dictionary entries and prompts in the app.
struct KeyboardSnippet: Codable, Equatable, Identifiable {
    let id: Int64
    let name: String
    let text: String

    static func save(_ snippets: [Self], root: URL?) throws {
        guard let root else { throw FlowSessionError.unavailable }
        let file = root.appendingPathComponent("keyboard_snippets.json")
        try JSONEncoder().encode(snippets).write(to: file, options: [.atomic, .completeFileProtection])
        var excluded = file
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try excluded.setResourceValues(values)
    }

    static func read(root: URL?) -> [Self] {
        guard let file = root?.appendingPathComponent("keyboard_snippets.json"),
              let data = try? Data(contentsOf: file) else { return [] }
        return (try? JSONDecoder().decode([Self].self, from: data)) ?? []
    }
}

/// What the app says about speech, for the voice pill of the keyboard.
struct SpeechStatus: Codable, Equatable, Sendable {
    enum Model: String, Codable, Sendable { case missing, idle, loading, ready }

    // Older builds wrote "ready" for a file on disk.
    static let key = "liveSpeechStatus"
    static let lifetime: TimeInterval = 3
    /// A model that still loads after this long belongs to an app that iOS has ended.
    static let longestLoad: TimeInterval = 90

    var model = Model.idle
    var since = Date()
    /// The app holds the microphone open until then, and starts a dictation when the keyboard asks.
    var readyUntil: Date?

    static func read(_ defaults: UserDefaults? = KeyboardSetting.defaults) -> SpeechStatus? {
        defaults?.data(forKey: key).flatMap { try? JSONDecoder().decode(Self.self, from: $0) }
    }

    func write(_ defaults: UserDefaults? = KeyboardSetting.defaults) {
        defaults?.set(try? JSONEncoder().encode(self), forKey: Self.key)
        notify_post(FlowSessionObservation.name)
    }

    func loads(now: Date = Date()) -> Bool { model == .loading && (0..<Self.longestLoad).contains(now.timeIntervalSince(since)) }
    func loaded(now: Date = Date()) -> Bool { model == .ready && (0..<Self.lifetime).contains(now.timeIntervalSince(since)) }
    func startsInPlace(now: Date = Date()) -> Bool { model != .missing && readyUntil.map { $0 > now } ?? false }
}

struct KeyboardStatus: Equatable {
    static let bundleIdentifier = "com.mandalsuraj.hushpen.keyboard"
    let added: Bool
    let fullAccess: Bool

    /// `keyboards` is iOS's list of the keyboards that are switched on, `access` its answer about Full Access. Apple
    /// promises neither to an app, so a keyboard that ran in the last day counts too.
    init(keyboards: [String]?, access: Bool, heartbeat: KeyboardHeartbeat?, now: Date = Date()) {
        let recent = heartbeat.flatMap { (0..<86_400).contains(now.timeIntervalSince($0.seenAt)) ? $0 : nil }
        // iOS can grant Full Access before the app sees the updated keyboard list.
        added = access || (keyboards?.contains(Self.bundleIdentifier) ?? (recent != nil))
        fullAccess = access || recent?.hasFullAccess == true
    }

    static var groupRoot: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: FlowSessionStore.groupIdentifier)
    }
}
