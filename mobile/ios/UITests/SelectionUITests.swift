import XCTest

/// Double-taps on words with Apple's keyboard and with Hushpen. The page reports each selection a text gets and loses, so a
/// keyboard that takes a selection away shows up here.
@MainActor
final class SelectionUITests: XCTestCase {
    /// What happens right before each double tap.
    private enum Before: String { case nothing, typing, keyboardClosed, keyboardClosedLowOnPage }

    private let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")
    private static let taps = 20

    override func setUp() async throws {
        try await super.setUp()
        continueAfterFailure = true
        executionTimeAllowance = 900
        editor.launchArguments = ["selection"]
        editor.launch()
        let field = editor.textViews["editor.long"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
    }

    override func tearDown() async throws {
        editor.terminate()
        try await super.tearDown()
    }

    func testDoubleTapSelectsWithApplesKeyboard() { measure("English", .nothing) }
    func testDoubleTapSelectsWithHushpen() { measure("Hushpen", .nothing) }
    func testDoubleTapSelectsRightAfterTypingWithHushpen() { measure("Hushpen", .typing) }
    func testDoubleTapThatOpensApplesKeyboardSelects() { measure("English", .keyboardClosed) }
    func testDoubleTapThatOpensHushpenSelects() { measure("Hushpen", .keyboardClosed) }
    func testDoubleTapThatOpensApplesKeyboardSelectsLowOnThePage() { measure("English", .keyboardClosedLowOnPage) }
    func testDoubleTapThatOpensHushpenSelectsLowOnThePage() { measure("Hushpen", .keyboardClosedLowOnPage) }

    private func measure(_ keyboard: String, _ before: Before) {
        use(keyboard)
        let field = editor.textViews[before == .keyboardClosedLowOnPage ? "editor.low" : "editor.long"], report = editor.staticTexts["editor.selection"]
        var kept = 0
        for index in 0..<Self.taps {
            // The cursor goes to the end first, so each double tap makes a new selection.
            field.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.95)).tap()
            sleep(1)
            switch before {
            case .nothing: break
            case .typing: editor.descendants(matching: .any)["keyboard.key.a"].firstMatch.tap()
            case .keyboardClosed, .keyboardClosedLowOnPage:
                editor.buttons["Close keyboard"].tap()
                sleep(1)
            }
            let spot = CGVector(dx: 0.12 + 0.07 * Double(index % 10), dy: index % 2 == 0 ? 0.12 : 0.36)
            field.coordinate(withNormalizedOffset: spot).doubleTap()
            // Longer than the keyboard's own late work.
            Thread.sleep(forTimeInterval: 1.5)
            let label = report.label
            print("SELECTION \(keyboard) \(before.rawValue) \(index) \(label)")
            if label.hasPrefix("[") && !label.hasPrefix("[]") { kept += 1 }
        }
        print("SELECTION_TOTAL \(keyboard) \(before.rawValue) kept \(kept) of \(Self.taps)")
        XCTAssertEqual(kept, Self.taps)
    }

    private func use(_ name: String) {
        let ours = editor.descendants(matching: .any).matching(identifier: "keyboard.status").firstMatch
        let isOurs = ours.waitForExistence(timeout: 4)
        guard isOurs != (name == "Hushpen") else { return }
        let globe = editor.buttons.matching(NSPredicate(format: "label == %@ OR label BEGINSWITH[c] %@", "Emoji", "Next keyboard")).firstMatch
        XCTAssertTrue(globe.waitForExistence(timeout: 5))
        globe.press(forDuration: 1)
        let keyboard = editor.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
        keyboard.tap()
        XCTAssertEqual(ours.waitForExistence(timeout: 5), name == "Hushpen")
    }
}
