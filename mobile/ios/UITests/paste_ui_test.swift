import XCTest

/// Needs the Hushpen keyboard with Full Access. It changes no setting. The text on the clipboard is put back at the end.
@MainActor
final class PasteUITests: XCTestCase {
    private let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")
    private var paste: XCUIElement { element("keyboard.paste") }

    override func setUp() async throws {
        try await super.setUp()
        editor.launchArguments = ["paste"]
        editor.launch()
        XCUIApplication.closeBatteryMessage()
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
            if look == "white" { editor.pickHushpenKeyboard() }
            XCTAssertTrue(pasteIs(enabled: true), "there is text to paste, \(look)")
            picture("Paste, \(look)")
            nothingBehindTheIcons(look)
        }
        // Held for a while, so that a picture can be taken from the Mac. Let go beside the icon, so nothing opens.
        for id in ["keyboard.settings", "keyboard.paste", "keyboard.mic"] {
            let icon = element(id).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            icon.press(forDuration: 2, thenDragTo: icon.withOffset(CGVector(dx: 0, dy: -200)))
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

    /// Just inside and just outside of the 44 pt of every icon the bar has one color.
    private func nothingBehindTheIcons(_ look: String) {
        let shot = XCUIScreen.main.screenshot().image
        guard let image = shot.cgImage else { return XCTFail("no picture") }
        let scale = CGFloat(image.width) / shot.size.width
        for id in ["keyboard.settings", "keyboard.paste", "keyboard.edit.undo", "keyboard.edit.redo", "keyboard.mic"] {
            let middle = CGPoint(x: element(id).frame.midX, y: element(id).frame.midY)
            for side in [-1.0, 1.0] { for height in [0.0, 10.0] {
                let inside = color(image, CGPoint(x: middle.x + side * 18, y: middle.y + height), scale)
                let outside = color(image, CGPoint(x: middle.x + side * 25, y: middle.y + height), scale)
                let far = zip(inside, outside).map { abs(Int($0) - Int($1)) }.max() ?? 255
                // The colorful page changes a little from point to point by itself.
                XCTAssertLessThanOrEqual(far, look.contains("color") ? 12 : 5, "a shape behind \(id), \(look)")
            } }
        }
    }

    private func color(_ image: CGImage, _ point: CGPoint, _ scale: CGFloat) -> [UInt8] {
        var pixel = [UInt8](repeating: 0, count: 4)
        let space = CGColorSpaceCreateDeviceRGB(), info = CGImageAlphaInfo.premultipliedLast.rawValue
        guard let one = image.cropping(to: CGRect(x: Int(point.x * scale), y: Int(point.y * scale), width: 1, height: 1)),
              let context = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4, space: space, bitmapInfo: info) else { return [] }
        context.draw(one, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        return Array(pixel.prefix(3))
    }

    private func element(_ id: String) -> XCUIElement { editor.descendants(matching: .any).matching(identifier: id).firstMatch }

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

extension XCUIApplication {
    /// Low Battery stands over every app and takes all the taps.
    static func closeBatteryMessage() {
        let message = XCUIApplication(bundleIdentifier: "com.apple.springboard").alerts["Low Battery"]
        if message.exists { message.buttons["Close"].tap() }
    }

    /// Picks the Hushpen keyboard with the key for the next keyboard, when another one is open.
    func pickHushpenKeyboard() {
        let ours = descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH %@", "keyboard.key.")).firstMatch
        guard !ours.waitForExistence(timeout: 5) else { return }
        // With two keyboards the key can be a smiley. Our own keys have names that begin with "keyboard.".
        let next = buttons.matching(NSPredicate(format: "(label == %@ OR label BEGINSWITH[c] %@) AND NOT identifier BEGINSWITH %@", "Emoji", "Next keyboard", "keyboard.")).firstMatch
        guard next.waitForExistence(timeout: 5) else { return XCTFail("no key for the next keyboard") }
        next.press(forDuration: 1)
        let row = descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", "Hushpen")).firstMatch
        guard row.waitForExistence(timeout: 5) else { return XCTFail("Hushpen is not in the keyboard list of this phone") }
        row.tap()
        XCTAssertTrue(ours.waitForExistence(timeout: 15), "the Hushpen keyboard opens")
    }
}
