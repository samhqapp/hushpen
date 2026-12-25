@preconcurrency import ActivityKit
import AppIntents
import Foundation

/// Shared by the app, which starts the activity, and the widget extension, which draws it.
struct PhoneActivityAttributes: ActivityAttributes, Sendable {
    enum Kind: String, Codable, Sendable {
        case dictation, note, meeting
        /// The microphone waits for the next dictation. Only drawn: the activity of a dictation turns into it.
        case ready
    }

    struct ContentState: Codable, Hashable, Sendable {
        /// "listening", "transcribing", "cleaning", "recording", "paused" or "ready".
        let phase: String
        /// The system counts the time from here, so the app never wakes to tick it.
        var since: Date?
        /// The time of a paused recording, which stands still.
        var held: TimeInterval?
        /// When the microphone closes by itself.
        var until: Date?
    }

    let id: UUID
    let kind: Kind

    func kind(in state: ContentState) -> Kind { state.phase == "ready" ? .ready : kind }
}

/// The buttons of a Live Activity. iOS runs them in the app.
struct ActivityButton: LiveActivityIntent {
    enum Action: String, AppEnum {
        case stop, pause

        static let typeDisplayRepresentation: TypeDisplayRepresentation = "Action"
        static let caseDisplayRepresentations: [Action: DisplayRepresentation] = [.stop: "Stop", .pause: "Pause or resume"]
    }

    static let title: LocalizedStringResource = "Control the microphone"
    static let isDiscoverable = false
    /// Set by the app only.
    @MainActor static var perform: ((Action) -> Void)?

    @Parameter(title: "Action") var action: Action

    init() {}
    init(_ action: Action) { self.action = action }

    @MainActor func perform() async throws -> some IntentResult {
        Self.perform?(action)
        return .result()
    }
}
