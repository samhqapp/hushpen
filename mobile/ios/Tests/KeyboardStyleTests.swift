import SwiftUI
import XCTest

/// The keys let the color behind the keyboard through, as Apple's do, and stay readable on it.
final class KeyboardStyleTests: XCTestCase {
    private typealias Paint = (red: CGFloat, green: CGFloat, blue: CGFloat, alpha: CGFloat)

    private func paint(_ color: Color, _ style: UIUserInterfaceStyle) -> Paint {
        var out: Paint = (0, 0, 0, 0)
        UIColor(color).resolvedColor(with: UITraitCollection(userInterfaceStyle: style)).getRed(&out.red, green: &out.green, blue: &out.blue, alpha: &out.alpha)
        return out
    }

    private func over(_ top: Paint, _ back: Paint) -> Paint {
        func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a * top.alpha + b * (1 - top.alpha) }
        return (mix(top.red, back.red), mix(top.green, back.green), mix(top.blue, back.blue), 1)
    }

    private func light(_ color: Paint) -> CGFloat {
        func linear(_ value: CGFloat) -> CGFloat { value <= 0.04045 ? value / 12.92 : pow((value + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear(color.red) + 0.7152 * linear(color.green) + 0.0722 * linear(color.blue)
    }

    private func contrast(_ a: Paint, _ b: Paint) -> CGFloat {
        let one = light(a), two = light(b)
        return (max(one, two) + 0.05) / (min(one, two) + 0.05)
    }

    func testTheKeysAreClearAndAPressStandsOut() {
        XCTAssertLessThan(paint(Palette.key, .light).alpha, 0.95)
        let key = paint(Palette.key, .dark)
        XCTAssertLessThan(key.alpha, 0.5)
        XCTAssertGreaterThan(paint(Palette.keyPressed, .dark).alpha, key.alpha * 1.5)
        XCTAssertGreaterThan(paint(Palette.functionPressed, .dark).alpha, key.alpha * 1.5)
        XCTAssertLessThan(paint(Palette.ghost, .dark).alpha, key.alpha)
    }

    func testTheLettersStayReadable() {
        for style in [UIUserInterfaceStyle.light, .dark] {
            let ground = paint(Palette.ground, style), label = paint(Palette.label, style)
            let key = over(paint(Palette.key, style), ground)
            XCTAssertGreaterThanOrEqual(contrast(over(paint(Palette.sign, style), key), key), 4.5)
            XCTAssertGreaterThanOrEqual(contrast(paint(Palette.title, style), ground), 4.5)
            XCTAssertGreaterThanOrEqual(contrast(paint(Palette.waiting, style), (1, 1, 1, 1)), 3)
            for fill in [Palette.key, Palette.keyPressed, Palette.padPressed] {
                XCTAssertGreaterThanOrEqual(contrast(label, over(paint(fill, style), ground)), 4.5, "\(style.rawValue)")
            }
            // Icons and large words, for the moment of a press.
            XCTAssertGreaterThanOrEqual(contrast(label, over(paint(Palette.functionPressed, style), ground)), 3, "\(style.rawValue)")
        }
    }
}
