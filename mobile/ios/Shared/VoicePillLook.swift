import Foundation

/// What the voice pill of the keyboard shows. It is always there, so every state has a look.
enum VoicePillLook: Equatable, Sendable {
    /// Blue with a microphone: a dictation can start.
    case ready
    /// Gray with a light that crosses it, while the app loads the speech model.
    case loading
    /// Gray: Full Access or a speech model is missing. A tap says or opens what to do.
    case waiting
    /// Blue with a check that ends the take.
    case finish
    /// Blue with a spinner, while text is made.
    case busy

    static func resting(access: Bool, linked: Bool, speech: SpeechStatus?, now: Date = Date()) -> VoicePillLook {
        guard access, linked, speech?.model != .missing else { return .waiting }
        return speech?.loads(now: now) == true ? .loading : .ready
    }
}
