import Foundation

/// What the microphone of the keyboard shows. It is always there, so every state has a look.
enum VoicePillLook: Equatable, Sendable {
    /// Filled: a dictation can start.
    case ready
    /// Empty with a light that crosses it, while the app loads the speech model.
    case loading
    /// Empty: the speech model is not loaded, or Full Access is missing. A tap says or opens what to do.
    case waiting
    static func resting(access: Bool, linked: Bool, speech: SpeechStatus?, now: Date = Date()) -> VoicePillLook {
        guard access, linked, let speech else { return .waiting }
        if speech.loads(now: now) { return .loading }
        return speech.loaded(now: now) ? .ready : .waiting
    }

    var label: String {
        switch self {
        case .waiting: "Speech model not ready"
        case .loading: "Loading the speech model"
        case .ready: "Speech model ready"
        }
    }
}
