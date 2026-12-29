import XCTest

/// A model download that goes on after the person left the app. It needs the internet and a real iPhone: a simulator
/// suspends no app. Start the app first with `devicectl device process launch`, because iOS sets no limit for an app that
/// a test started, and name a speech model that is not downloaded in `TEST_RUNNER_HUSHPEN_DOWNLOAD_MODEL`.
@MainActor
final class BackgroundDownloadUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")

    func testADownloadGoesOnWhileTheAppIsClosed() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let model = environment["HUSHPEN_DOWNLOAD_MODEL"] else { throw XCTSkip("Downloads hundreds of megabytes.") }
        let away = UInt32(environment["HUSHPEN_DOWNLOAD_SECONDS"] ?? "") ?? 120
        continueAfterFailure = false
        phone.activate()
        phone.tab("Settings").tap()
        open("settings.models")
        open("models.download.\(model)")
        let line = phone.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Downloading '")).firstMatch
        XCTAssertTrue(line.waitForExistence(timeout: 30))
        XCTAssertTrue(phone.staticTexts["This can take a few minutes. It goes on while you use other apps."].exists, "iOS did not take the task")
        sleep(2)
        keep("in the app")
        let before = line.exists ? line.label : "done"
        XCUIDevice.shared.press(.home)
        sleep(6)
        keep("on the Home Screen")
        sleep(away)
        phone.activate()
        let ready = element("models.select.\(model)").waitForExistence(timeout: 3) || element("models.inuse.\(model)").exists
        print("PHONE_MEASUREMENT background-download away=\(away + 6) before=\(before) after=\(ready ? "ready" : line.exists ? line.label : "stopped")")
        XCTAssertTrue(ready)
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// Scrolls down to a row and taps it.
    private func open(_ id: String) {
        for _ in 0..<12 where !element(id).exists || !element(id).isHittable { phone.swipeUp(velocity: .slow) }
        element(id).tap()
        sleep(1)
    }

    private func element(_ id: String) -> XCUIElement {
        phone.descendants(matching: .any).matching(identifier: id).firstMatch
    }
}
