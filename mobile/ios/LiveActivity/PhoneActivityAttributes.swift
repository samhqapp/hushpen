@preconcurrency import ActivityKit
import AppIntents
import Foundation

/// Shared by the app, which starts the activity, and the widget extension, which draws it.
struct PhoneActivityAttributes: ActivityAttributes, Sendable {
    enum Kind: String, Codable, Sendable {
        case dictation
        /// The microphone waits for the next dictation. Only drawn: the activity of a dictation turns into it.
        case ready
    }

    struct ContentState: Codable, Hashable, Sendable {
        /// "listening", "transcribing", "cleaning" or "ready".
        let phase: String
        /// The system counts the time from here, so the app never wakes to tick it.
        var since: Date?
        /// When the microphone closes by itself.
        var until: Date?
    }

    let id: UUID
    let kind: Kind

    func kind(in state: ContentState) -> Kind { state.phase == "ready" ? .ready : kind }
}

/// The button of a Live Activity that turns the waiting microphone off. iOS runs it in the app.
struct ActivityButton: LiveActivityIntent {
    static let title: LocalizedStringResource = "Turn the microphone off"
    static let isDiscoverable = false
    /// Set by the app only.
    @MainActor static var perform: (() -> Void)?

    @MainActor func perform() async throws -> some IntentResult {
        Self.perform?()
        return .result()
    }
}
