import XCTest

/// Attach Instruments to all processes. Measure input to display in the trace,
/// since XCTest waits for animations and accessibility before it returns.
@MainActor
final class PhoneLatencyTests: XCTestCase {
    func testSettingsNavigation() throws {
        continueAfterFailure = false
        let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")
        phone.launch()
        XCTAssertTrue(phone.tab("Settings").waitForExistence(timeout: 15))
        phone.tab("Settings").tap()
        let models = phone.descendants(matching: .any).matching(identifier: "settings.models").firstMatch
        XCTAssertTrue(models.waitForExistence(timeout: 5))
        phone.swipeUp()
        phone.swipeDown()
        for swipe in [false, true] {
            models.tap()
            let bar = phone.navigationBars["Models"]
            XCTAssertTrue(bar.waitForExistence(timeout: 5))
            if swipe {
                let start = phone.coordinate(withNormalizedOffset: CGVector(dx: 0.005, dy: 0.5))
                let end = phone.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5))
                start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0)
            } else {
                bar.buttons.firstMatch.tap()
            }
            XCTAssertTrue(phone.tab("Settings").waitForExistence(timeout: 5))
            XCTAssertTrue(models.isHittable)
        }
    }

    /// Run ten times, starting each trace with the extension process absent.
    /// Count the second tap as warm only if the extension PID stayed the same.
    func testKeyboardPair() throws {
        continueAfterFailure = false
        let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")
        editor.launchArguments = ["selection"]
        editor.launch()
        let field = editor.textViews["editor.long"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        let key = editor.descendants(matching: .any).matching(identifier: "keyboard.key.a").firstMatch
        for _ in 0..<2 {
            field.tap()
            XCTAssertTrue(key.waitForExistence(timeout: 5), "Select the Hushpen keyboard before profiling")
            editor.buttons["Close keyboard"].tap()
            XCTAssertTrue(key.waitForNonExistence(timeout: 5))
        }
    }
}
