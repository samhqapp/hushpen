import CoreHaptics
import OSLog

/// The taps of the motor under the keys. iOS 27.3 drops every `UIFeedbackGenerator` of a keyboard extension ("no engine to
/// play feedback"), so the keyboard runs an engine of its own while it shows.
@MainActor
final class KeyHaptics {
    enum Tap: CaseIterable {
        /// A letter, a key that types nothing, and a step such as an accent that opens.
        case letter, strong, tick

        fileprivate var feel: (intensity: Float, sharpness: Float) {
            switch self {
            case .letter: (0.55, 0.5)
            case .strong: (0.8, 0.35)
            case .tick: (0.4, 0.7)
            }
        }
    }

    private var engine: CHHapticEngine?
    /// The motor drops a tap whose player is gone, so they live as long as the engine.
    private var players: [Tap: any CHHapticPatternPlayer] = [:]
    private var starting = false
    private static let log = Logger(subsystem: "com.mandalsuraj.hushpen", category: "Haptics")

    /// Takes about a tenth of a second, so it runs before the first key.
    func start() {
        guard engine == nil, !starting, CHHapticEngine.capabilitiesForHardware().supportsHaptics else { return }
        starting = true
        do {
            let next = try CHHapticEngine()
            next.playsHapticsOnly = true
            // iOS stops the engine for a call or when its audio server restarts. The next key starts a new one.
            let id = ObjectIdentifier(next)
            // These come on a thread of the engine.
            next.stoppedHandler = { @Sendable [weak self] _ in Task { @MainActor in self?.drop(id) } }
            next.resetHandler = { @Sendable [weak self] in Task { @MainActor in self?.drop(id) } }
            engine = next
            next.start { @Sendable [weak self] error in Task { @MainActor in self?.started(id, error) } }
        } catch {
            starting = false
            Self.log.error("The motor did not start: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func started(_ id: ObjectIdentifier, _ error: (any Error)?) {
        guard let next = engine, ObjectIdentifier(next) == id else { return }
        starting = false
        do {
            if let error { throw error }
            for tap in Tap.allCases {
                let event = CHHapticEvent(eventType: .hapticTransient, parameters: [
                    CHHapticEventParameter(parameterID: .hapticIntensity, value: tap.feel.intensity),
                    CHHapticEventParameter(parameterID: .hapticSharpness, value: tap.feel.sharpness),
                ], relativeTime: 0)
                players[tap] = try next.makePlayer(with: CHHapticPattern(events: [event], parameters: []))
            }
        } catch {
            Self.log.error("The motor did not start: \(error.localizedDescription, privacy: .public)")
            drop(id)
        }
    }

    func play(_ tap: Tap) {
        guard let player = players[tap] else { return start() }
        do { try player.start(atTime: CHHapticTimeImmediate) } catch {
            Self.log.error("A tap was lost: \(error.localizedDescription, privacy: .public)")
            stop()
            start()
        }
    }

    func stop() {
        guard let engine else { return }
        drop(ObjectIdentifier(engine))
        engine.stop()
    }

    private func drop(_ id: ObjectIdentifier) {
        guard let engine, ObjectIdentifier(engine) == id else { return }
        self.engine = nil
        players = [:]
        starting = false
    }
}
