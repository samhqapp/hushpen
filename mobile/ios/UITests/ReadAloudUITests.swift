import XCTest

/// The Read Aloud page with the Phonon voices downloaded.
@MainActor
final class ReadAloudUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")

    func testAShortTextAndALongVoiceNameTakeOneRow() throws {
        continueAfterFailure = false
        // The longest name, whatever voice the person chose. The argument changes no setting.
        phone.launchArguments += ["-onboarded", "YES", "-readAloud.voice", "juniper", "-readAloud.model", "phonon-31m-en-q8"]
        phone.launch()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 30))
        phone.tab("Settings").tap()
        for _ in 0..<8 where !element("settings.readAloud").exists || !element("settings.readAloud").isHittable { phone.swipeUp(velocity: .slow) }
        element("settings.readAloud").tap()
        let voice = element("readAloud.voice")
        XCTAssertTrue(voice.waitForExistence(timeout: 15))
        guard voice.isEnabled else { throw XCTSkip("Download Phonon first.") }
        let text = element("readAloud.text")
        text.tap()
        text.typeText("This is a test of the voice.")
        keep("text")
        XCTAssertLessThan(text.frame.height, 60)
        phone.swipeUp(velocity: .slow)
        sleep(1)
        keep("voice")
        XCTAssertLessThan(voice.frame.height, 60, voice.label)
        XCTAssertFalse(element("readAloud.clone").exists)
        phone.swipeUp()
        sleep(1)
        keep("end")
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func element(_ id: String) -> XCUIElement {
        phone.descendants(matching: .any).matching(identifier: id).firstMatch
    }
}
