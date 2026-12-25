import Foundation

/// What the person chose, kept in `config/phone.json`. Every field added after the first release is optional:
/// a file without it must still be read, or it would be set aside as damaged.
struct PhoneSettings: Codable, Equatable {
    var speechModel = ""
    var cleanup = false
    var cleanupModel: String?
    /// The cleanup preset in use. Nil is General.
    var preset: String?
    /// Changed prompts of the built-in presets.
    var prompts: [String: String]?
    var ownPresets: [Preset]?
    var server: ServerChoice?
    var computer: ComputerChoice?
}

struct Preset: Codable, Equatable, Identifiable {
    var id: String
    var name: String
    var prompt: String

    static let general = "general"
    static let nameLimit = 40
    /// `PROMPT_MAX_CHARS` of the phone core, which has the last word through `valid_cleanup_prompt`.
    static let promptLimit = 32_768
    static let ownPrefix = "custom-"

    var builtIn: Bool { !id.hasPrefix(Self.ownPrefix) }
}

extension PhoneSettings {
    /// The same choices without the computer and the server, for sound that must not leave the phone.
    var onThisPhone: PhoneSettings {
        var here = self
        here.server = nil
        here.computer = nil
        return here
    }

    /// The built-in presets with their changed prompts, then the person's own.
    func presets(builtIns: [Preset]) -> [Preset] {
        builtIns.map { Preset(id: $0.id, name: $0.name, prompt: prompts?[$0.id] ?? $0.prompt) } + (ownPresets ?? [])
    }

    var presetID: String { preset ?? Preset.general }

    /// The profile and the prompt that the core takes. An empty prompt is the built-in one. A preset of one's own
    /// runs as General with its prompt.
    func plan(builtIns: [Preset]) -> (profile: String, prompt: String) {
        if builtIns.contains(where: { $0.id == presetID }) { return (presetID, prompts?[presetID] ?? "") }
        return (Preset.general, ownPresets?.first { $0.id == presetID }?.prompt ?? "")
    }

    /// Keeps a changed built-in prompt, or adds or changes a preset of one's own. An empty id adds one.
    mutating func keep(_ preset: Preset, builtIns: [Preset], valid: (String) -> Bool) throws {
        let prompt = preset.prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard valid(prompt) else { throw ChoiceError("Write a prompt of at most \(Preset.promptLimit) characters.") }
        if let builtIn = builtIns.first(where: { $0.id == preset.id }) {
            var all = prompts ?? [:]
            all[builtIn.id] = prompt == builtIn.prompt ? nil : prompt
            prompts = all
            return
        }
        let name = String(preset.name.trimmingCharacters(in: .whitespacesAndNewlines).prefix(Preset.nameLimit))
        guard !name.isEmpty else { throw ChoiceError("Name the preset.") }
        var own = ownPresets ?? []
        if let index = own.firstIndex(where: { $0.id == preset.id }) {
            own[index] = Preset(id: preset.id, name: name, prompt: prompt)
        } else {
            own.append(Preset(id: Preset.ownPrefix + UUID().uuidString, name: name, prompt: prompt))
        }
        ownPresets = own
    }

    /// Deletes a preset of one's own, or resets the prompt of a built-in one.
    mutating func drop(preset id: String) {
        prompts?[id] = nil
        ownPresets?.removeAll { $0.id == id }
        if preset == id, id.hasPrefix(Preset.ownPrefix) { preset = nil }
    }
}

struct ChoiceError: LocalizedError {
    let errorDescription: String?
    init(_ words: String) { errorDescription = words }
}

/// A server of one's own, or an online service, that speaks the OpenAI API.
struct ServerChoice: Codable, Equatable {
    var url = ""
    var key = ""
    var speechModel = ""
    var cleanupModel = ""
    var usesSpeech = false
    var usesCleanup = false

    var trimmed: ServerChoice {
        var next = self
        next.url = url.trimmingCharacters(in: .whitespacesAndNewlines)
        next.key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        next.speechModel = speechModel.trimmingCharacters(in: .whitespacesAndNewlines)
        next.cleanupModel = cleanupModel.trimmingCharacters(in: .whitespacesAndNewlines)
        return next
    }

    /// Set only while the switch is on and the address and the model are there.
    var speech: String? { usesSpeech && !url.isEmpty && !speechModel.isEmpty ? speechModel : nil }
    var cleanup: String? { usesCleanup && !url.isEmpty && !cleanupModel.isEmpty ? cleanupModel : nil }
}

/// Which paired computer does what. Nil leaves the work on the phone.
struct ComputerChoice: Codable, Equatable {
    var speech: String?
    var cleanup: String?

    func without(_ id: String) -> ComputerChoice {
        ComputerChoice(speech: speech == id ? nil : speech, cleanup: cleanup == id ? nil : cleanup)
    }
}
