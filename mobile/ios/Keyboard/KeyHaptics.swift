import CoreHaptics
import OSLog

/// The taps of the motor under the keys. iOS 27.3 drops every `UIFeedbackGenerator` of a keyboard extension ("no engine to
/// play feedback"), so the keyboard runs an engine of its own while it shows.
@MainActor
final class KeyHaptics {
    private var engine: CHHapticEngine?
    /// The motor drops a tap whose player is gone, so they live as long as the engine.
    private var players: [HapticFeel: any CHHapticPatternPlayer] = [:]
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
        if let error {
            Self.log.error("The motor did not start: \(error.localizedDescription, privacy: .public)")
            drop(id)
        }
    }

    func play(_ tap: HapticTap, _ strength: HapticStrength) {
        guard let feel = strength.feel(tap) else { return }
        guard let engine, !starting else { return start() }
        do {
            let player = try players[feel] ?? engine.makePlayer(with: CHHapticPattern(events: [CHHapticEvent(eventType: .hapticTransient, parameters: [
                CHHapticEventParameter(parameterID: .hapticIntensity, value: feel.intensity),
                CHHapticEventParameter(parameterID: .hapticSharpness, value: feel.sharpness),
            ], relativeTime: 0)], parameters: []))
            players[feel] = player
            try player.start(atTime: CHHapticTimeImmediate)
        } catch {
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
