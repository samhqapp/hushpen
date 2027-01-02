import XCTest

/// Going back to a page with the tab bar: by Back, by a swipe, and by a swipe that is let go. Look at the
/// recording of the run for the moment in which the bar comes.
@MainActor
final class TabBarTests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")
    /// Where the name of the first tab is written.
    private var label = CGRect.zero

    func testBarComesBackWithThePage() throws {
        XCUIApplication.closeBatteryMessage()
        phone.launch()
        XCTAssertTrue(phone.tab("Settings").waitForExistence(timeout: 15))
        phone.tab("Settings").tap()
        label = phone.tab("Home").frame
        look("Settings", bar: true)
        backFrom("settings.models", "Models")
        // Two pages without the bar, one over the other.
        row("settings.models").tap()
        scroll(to: row("models.storage"))
        row("models.storage").tap()
        look("Storage", bar: false)
        swipe(to: 0.9)
        look("Models under Storage", bar: false)
        // Another app in between changes nothing.
        XCUIDevice.shared.press(.home)
        sleep(1)
        phone.comeToFront()
        look("Models after another app", bar: false)
        swipe(to: 0.9)
        look("Settings after Storage", bar: true)
        backFrom("settings.readAloud", "Read Aloud")
        phone.tab("History").tap()
        guard row("history.card").waitForExistence(timeout: 5) else { throw XCTSkip("no dictation in History") }
        backFrom("history.card", "Entry")
        // A link that changes the tab without going back first.
        row("history.card").tap()
        look("Entry before the link", bar: false)
        phone.open(URL(string: "hushpen://settings")!)
        look("Settings after the link", bar: true)
    }

    private func backFrom(_ id: String, _ name: String) {
        scroll(to: row(id))
        row(id).tap()
        look(name, bar: false)
        phone.navigationBars.buttons.firstMatch.tap()
        look(name + ", after Back", bar: true)
        row(id).tap()
        swipe(to: 0.25)
        look(name + ", swipe let go", bar: false)
        swipe(to: 0.9)
        look(name + ", after the swipe", bar: true)
    }

    private func row(_ id: String) -> XCUIElement { phone.descendants(matching: .any).matching(identifier: id).firstMatch }

    private func scroll(to row: XCUIElement) {
        for _ in 0..<8 where !(row.exists && row.isHittable) { phone.swipeUp() }
    }

    private func swipe(to x: CGFloat) {
        sleep(1)
        let start = phone.coordinate(withNormalizedOffset: CGVector(dx: 0.005, dy: 0.5))
        let end = phone.coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.5))
        start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: x < 0.5 ? 0.4 : 0)
    }

    /// The name of the first tab is written where the bar is, so this looks at that spot of the picture.
    private func look(_ name: String, bar: Bool) {
        sleep(1)
        let picture = phone.screenshot()
        let shot = XCTAttachment(screenshot: picture)
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
        guard let image = picture.image.cgImage else { return XCTFail("no picture") }
        let scale = CGFloat(image.width) / picture.image.size.width
        let area = CGRect(x: label.midX - 14, y: label.maxY - 16, width: 28, height: 12).applying(CGAffineTransform(scaleX: scale, y: scale)).integral
        var gray = [UInt8](repeating: 0, count: Int(area.width * area.height))
        guard let part = image.cropping(to: area),
              let context = CGContext(data: &gray, width: Int(area.width), height: Int(area.height), bitsPerComponent: 8, bytesPerRow: Int(area.width), space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0)
        else { return XCTFail("no picture of the bar") }
        context.draw(part, in: CGRect(origin: .zero, size: area.size))
        let contrast = Int(gray.max() ?? 0) - Int(gray.min() ?? 0)
        print("BAR \(name): contrast \(contrast)")
        XCTAssertEqual(contrast > 100, bar, "\(name): the tab bar is \(bar ? "there" : "away")")
    }
}
