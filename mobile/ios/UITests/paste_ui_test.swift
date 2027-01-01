import XCTest

/// Needs the Hushpen keyboard with Full Access. Changes no setting, and replaces what is on the clipboard.
@MainActor
final class PasteUITests: XCTestCase {
    private let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")
    private var paste: XCUIElement { editor.descendants(matching: .any).matching(identifier: "keyboard.paste").firstMatch }

    override func tearDown() async throws {
        editor.terminate()
        try await super.tearDown()
    }

    func testPasteIsAPlainIconAndPutsInTheText() {
        for look in ["white", "black", "color", "white dark", "black dark", "color dark"] {
            open(look)
            XCTAssertTrue(wait(enabled: true), "there is text to paste, \(look)")
            picture("Paste, \(look)")
        }
        paste.tap()
        sleep(1)
        picture("After the tap on Paste")
        // iOS asks until Paste from Other Apps is set to Allow. Its window can belong to the app or to the home screen.
        for app in [editor, XCUIApplication(bundleIdentifier: "com.apple.springboard")] {
            let allow = app.alerts.buttons["Allow Paste"]
            if allow.waitForExistence(timeout: 2) { allow.tap(); break }
        }
        let text = NSPredicate(format: "value CONTAINS %@", "Pasted by the test")
        let pasted = XCTNSPredicateExpectation(predicate: text, object: editor.textViews["editor.paste"])
        let result = XCTWaiter.wait(for: [pasted], timeout: 8)
        picture("After the answer")
        XCTAssertEqual(result, .completed)
    }

    func testPasteIsGrayWithoutText() {
        open("white empty")
        XCTAssertTrue(wait(enabled: false))
        picture("Nothing to paste")
    }

    private func open(_ look: String) {
        editor.terminate()
        editor.launchEnvironment["PASTE_PAGE"] = look
        editor.launch()
        XCTAssertTrue(paste.waitForExistence(timeout: 15))
    }

    private func wait(enabled: Bool) -> Bool {
        // iOS shows the clipboard to a new keyboard after a moment.
        sleep(2)
        return XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == %@", NSNumber(value: enabled)), object: paste)], timeout: 10) == .completed
    }

    private func picture(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
