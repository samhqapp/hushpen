import SwiftUI
import UIKit

extension Color {
    init(light: UInt32, dark: UInt32, lightAlpha: CGFloat = 1, darkAlpha: CGFloat = 1) {
        func color(_ value: UInt32, _ alpha: CGFloat) -> UIColor {
            UIColor(
                red: CGFloat((value >> 16) & 0xFF) / 255, green: CGFloat((value >> 8) & 0xFF) / 255,
                blue: CGFloat(value & 0xFF) / 255, alpha: alpha
            )
        }
        self.init(uiColor: UIColor { $0.userInterfaceStyle == .dark ? color(dark, darkAlpha) : color(light, lightAlpha) })
    }
}

/// Colors read from Apple's iOS 27 keyboard. Letters and function keys have the same fill there.
enum Palette {
    /// Behind the keys, where iOS paints nothing itself.
    static let ground = Color(light: 0xE1E2E8, dark: 0x212121)
    static let key = Color(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 0.88, darkAlpha: 0.16)
    /// A letter under a finger. An iPhone also shows it bigger over the key, an iPad does not.
    static let keyPressed = Color(light: 0x000000, dark: 0xFFFFFF, lightAlpha: 0.02, darkAlpha: 0.32)
    static let padPressed = Color(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 0.2, darkAlpha: 0.07)
    /// Space, delete, return, shift and 123 under a finger.
    static let functionPressed = Color(light: 0x000000, dark: 0xFFFFFF, lightAlpha: 0.13, darkAlpha: 0.44)
    /// Every key while the space bar works as a trackpad.
    static let ghost = Color(light: 0xFFFFFF, dark: 0xFFFFFF, lightAlpha: 0.55, darkAlpha: 0.1)
    static let label = Color(light: 0x000000, dark: 0xFFFFFF)
    static let sign = Color(light: 0x000000, dark: 0xFFFFFF, lightAlpha: 0.63, darkAlpha: 0.68)
    static let keyShadow = Color(light: 0x000000, dark: 0x000000, lightAlpha: 0.1, darkAlpha: 0.25)
    static let popup = Color(light: 0xFFFFFF, dark: 0x4A4A4B)
    static let picked = Color(light: 0x007AFF, dark: 0x0A84FF)
    static let popupShadow = Color(light: 0x000000, dark: 0x000000, lightAlpha: 0.17, darkAlpha: 0.4)
    static let action = Color(light: 0x007AFF, dark: 0x007AFF)
    static let field = Color(light: 0xEFF0F5, dark: 0x3B3B3C)
    static let tab = Color(light: 0xBDBFCA, dark: 0x4A4A4D)
    static let otherTab = Color(light: 0x6C6D70, dark: 0x98989D)
    static let title = Color(light: 0x56575D, dark: 0xB9BBC0)
    static let separator = Color(light: 0x3C3C43, dark: 0xFFFFFF, lightAlpha: 0.2, darkAlpha: 0.18)
    static let blue = Color(uiColor: .systemBlue)
    /// The tools of the bar.
    static let icon = Color(light: 0x000000, dark: 0xFFFFFF, lightAlpha: 0.75, darkAlpha: 0.75)
    /// `icon` over `ground` as one solid color, for the paste button, which may not be see-through.
    static let pasteIcon = Color(light: 0x38383A, dark: 0xC8C8C8)
    /// The microphone until the speech model is ready.
    static let waiting = Color(light: 0x707075, dark: 0x98989D)
    /// The ink of a control that cannot act now. A color, not a fade.
    static let dimInk = Color(uiColor: .tertiaryLabel)
    static let group = Color(light: 0xFFFFFF, dark: 0x363638)
}

/// Kept in one place: the press look of a button that is not a key, with the click that iOS gives to keys only.
struct TapStyle: ButtonStyle {
    let onPress: () -> Void

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .opacity(configuration.isPressed ? 0.55 : 1)
            .onChange(of: configuration.isPressed) { _, down in if down { onPress() } }
    }
}
