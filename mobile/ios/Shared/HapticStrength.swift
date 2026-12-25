/// Which kind of key the motor answers. Apple's keyboard gives the letters its lightest tap.
enum HapticTap: CaseIterable, Sendable {
    /// `tick` is a step under a finger that stays down, such as an accent that opens.
    case character, space, delete, modifier, enter, tick

    init(_ key: KeyID) {
        self = switch key {
        case .character: .character
        case .space: .space
        case .backspace: .delete
        case .enter: .enter
        default: .modifier
        }
    }
}

struct HapticFeel: Hashable, Sendable {
    let intensity: Float
    let sharpness: Float
}

/// How hard the keys tap. `medium` is close to Apple's own keyboard.
enum HapticStrength: String, CaseIterable, Sendable {
    case off, light, medium, strong

    var title: String { rawValue.capitalized }

    /// One tap of the motor, or nothing while off.
    func feel(_ tap: HapticTap) -> HapticFeel? {
        let scale: Float
        switch self {
        case .off: return nil
        case .light: scale = 0.65
        case .medium: scale = 1
        case .strong: scale = 1.5
        }
        let (intensity, sharpness): (Float, Float) = switch tap {
        case .character: (0.4, 0.55)
        case .space: (0.44, 0.4)
        case .delete: (0.46, 0.45)
        case .modifier: (0.46, 0.65)
        case .enter: (0.5, 0.4)
        case .tick: (0.35, 0.7)
        }
        return HapticFeel(intensity: intensity * scale, sharpness: sharpness)
    }
}
