import Foundation

/// What the voice pill of the keyboard shows. It is always there, so every state has a look.
enum VoicePillLook: Equatable, Sendable {
    /// Blue with a microphone: a dictation can start.
    case ready
    /// Gray with a light that crosses it, while the app loads the speech model.
    case loading
    /// Gray: Full Access or a speech model is missing. A tap says or opens what to do.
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
