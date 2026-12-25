import Foundation
import XCTest
@testable import Hushpen

final class HapticStrengthTests: XCTestCase {
    private var defaults: UserDefaults!
    private let suite = "HapticStrengthTests"

    override func setUp() {
        defaults = UserDefaults(suiteName: suite)
        defaults.removePersistentDomain(forName: suite)
    }

    override func tearDown() { defaults.removePersistentDomain(forName: suite) }

    func testMediumIsTheDefaultAndAChoiceIsKept() {
        XCTAssertEqual(KeyboardSetting.haptics(defaults), .medium)
        for strength in HapticStrength.allCases {
            defaults.set(strength.rawValue, forKey: KeyboardSetting.hapticsKey)
            XCTAssertEqual(KeyboardSetting.haptics(defaults), strength)
        }
        defaults.set("loud", forKey: KeyboardSetting.hapticsKey)
        XCTAssertEqual(KeyboardSetting.haptics(defaults), .medium)
    }

    func testASwitchThatWasOffStaysOff() {
        defaults.set(false, forKey: KeyboardSetting.hapticsSwitchKey)
        XCTAssertEqual(KeyboardSetting.haptics(defaults), .off)
        defaults.set(HapticStrength.light.rawValue, forKey: KeyboardSetting.hapticsKey)
        XCTAssertEqual(KeyboardSetting.haptics(defaults), .light, "a new choice wins")
        defaults.removeObject(forKey: KeyboardSetting.hapticsKey)
        defaults.set(true, forKey: KeyboardSetting.hapticsSwitchKey)
        XCTAssertEqual(KeyboardSetting.haptics(defaults), .medium)
    }

    func testMediumIsRestrainedAndTheLettersAreTheLightestKeys() throws {
        let letter = try XCTUnwrap(HapticStrength.medium.feel(.character))
        XCTAssertEqual(letter.intensity, 0.4, accuracy: 0.05)
        XCTAssertEqual(letter.sharpness, 0.55, accuracy: 0.01)
        for tap in HapticTap.allCases where tap != .character && tap != .tick {
            let other = try XCTUnwrap(HapticStrength.medium.feel(tap))
            XCTAssertGreaterThan(other.intensity, letter.intensity, "\(tap)")
            XCTAssertNotEqual(other, letter, "\(tap)")
        }
    }

    func testOffIsSilentAndLightIsSofterThanStrong() throws {
        for tap in HapticTap.allCases {
            XCTAssertNil(HapticStrength.off.feel(tap))
            let light = try XCTUnwrap(HapticStrength.light.feel(tap))
            let medium = try XCTUnwrap(HapticStrength.medium.feel(tap))
            let strong = try XCTUnwrap(HapticStrength.strong.feel(tap))
            XCTAssertLessThan(light.intensity, medium.intensity)
            XCTAssertLessThan(medium.intensity, strong.intensity)
            XCTAssertLessThanOrEqual(strong.intensity, 1)
        }
    }

    func testEachKindOfKeyHasItsTap() {
        XCTAssertEqual(HapticTap(.character("a")), .character)
        XCTAssertEqual(HapticTap(.space), .space)
        XCTAssertEqual(HapticTap(.backspace), .delete)
        XCTAssertEqual(HapticTap(.enter), .enter)
        for key: KeyID in [.shift, .capsLock, .symbols, .more, .emoji, .globe] { XCTAssertEqual(HapticTap(key), .modifier) }
    }
}
