@preconcurrency import ActivityKit
import Foundation
import OSLog

/// One Live Activity: a dictation, a recording, or the microphone that waits.
@MainActor
final class PhoneActivity {
    typealias Kind = PhoneActivityAttributes.Kind
    typealias Phase = PhoneActivityAttributes.ContentState

    /// What the buttons of the activity do now. Only one of the owners uses the microphone at a time.
    static var actions: ((ActivityButton.Action) -> Void)? {
        get { ActivityButton.perform }
        set { ActivityButton.perform = newValue }
    }

    private static var cleanup: Task<Void, Never>?
    private var activity: Activity<PhoneActivityAttributes>?
    private var kind: Kind?
    private var operation: Task<Void, Never>?
    private var state: Phase?
    private let logger = Logger(subsystem: "com.mandalsuraj.hushpen", category: "PhoneActivity")

    /// Takes away what an app that iOS ended has left on the Lock Screen. Call once, before the first activity.
    static func endAbandoned() {
        let abandoned = Activity<PhoneActivityAttributes>.activities
        cleanup = Task { for activity in abandoned { await activity.end(nil, dismissalPolicy: .immediate) } }
    }

    func show(_ kind: Kind, id: UUID, state: Phase, stale: Date? = nil) {
        guard self.state != state else { return }
        if kind != self.kind { end() }
        self.kind = kind
        self.state = state
        let content = ActivityContent(state: state, staleDate: stale)
        if let activity {
            let previous = operation
            operation = Task {
                await previous?.value
                await activity.update(content)
            }
        } else if ActivityAuthorizationInfo().areActivitiesEnabled {
            do { activity = try Activity.request(attributes: PhoneActivityAttributes(id: id, kind: kind), content: content, pushType: nil) }
            catch { logger.error("Live Activity could not start: \(error.localizedDescription, privacy: .public)") }
        }
    }

    func end() {
        state = nil
        kind = nil
        guard let activity else { return }
        self.activity = nil
        let previous = operation
        operation = Task {
            await previous?.value
            await activity.end(nil, dismissalPolicy: .immediate)
        }
    }
}
