import XCTest

/// Needs the Hushpen keyboard with Full Access. It changes no setting. The text on the clipboard is put back at the end.
@MainActor
final class PasteUITests: XCTestCase {
    private let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")
    private var paste: XCUIElement { editor.descendants(matching: .any).matching(identifier: "keyboard.paste").firstMatch }

    override func setUp() async throws {
        try await super.setUp()
        editor.launchArguments = ["paste"]
        editor.launch()
        // The page first keeps the text that is on the clipboard.
        allowPaste()
    }

    override func tearDown() async throws {
        editor.buttons["Put back"].tap()
        XCTAssertTrue(shows("put back"))
        editor.terminate()
        try await super.tearDown()
    }

    func testPasteIsAPlainIconAndPutsInTheText() {
        for look in ["white", "black", "color", "white dark", "black dark", "color dark"] {
            if look != "white" { editor.buttons["Next page"].tap() }
            XCTAssertTrue(shows(look))
            XCTAssertTrue(pasteIs(enabled: true), "there is text to paste, \(look)")
            picture("Paste, \(look)")
        }
        paste.tap()
        sleep(1)
        picture("After the tap on Paste")
        // iOS asks until Paste from Other Apps is set to Allow.
        allowPaste()
        let text = NSPredicate(format: "value CONTAINS %@", "Pasted by the test")
        let pasted = XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: text, object: editor.textViews["editor.paste"])], timeout: 8)
        picture("After the answer")
        XCTAssertEqual(pasted, .completed)
        editor.buttons["Next page"].tap()
        XCTAssertTrue(shows("white empty"))
        XCTAssertTrue(pasteIs(enabled: false), "nothing to paste")
        picture("Nothing to paste")
    }

    /// The question of iOS can belong to the app or to the home screen.
    private func allowPaste() {
        for app in [editor, XCUIApplication(bundleIdentifier: "com.apple.springboard")] {
            let allow = app.alerts.buttons["Allow Paste"]
            if allow.waitForExistence(timeout: 2) { return allow.tap() }
        }
    }

    private func shows(_ state: String) -> Bool {
        let label = editor.staticTexts["editor.paste.state"]
        return XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", state), object: label)], timeout: 10) == .completed
    }

    private func pasteIs(enabled: Bool) -> Bool {
        guard paste.waitForExistence(timeout: 15) else { return false }
        // iOS shows the clipboard to a new keyboard after a moment.
        sleep(1)
        return XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == %@", NSNumber(value: enabled)), object: paste)], timeout: 10) == .completed
    }

    private func picture(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
