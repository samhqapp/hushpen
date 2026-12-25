import XCTest

/// Saves a screenshot of every phone screen with demo history. Skips unless `TEST_RUNNER_HUSHPEN_SHOTS_DIR`
/// names the output folder. `TEST_RUNNER_HUSHPEN_SHOTS_SUFFIX` ends each file name (`light`, `dark`, `large`);
/// "large" also sets a big Dynamic Type size and keeps only the History list.
@MainActor
final class PhoneScreensUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")

    func testScreens() throws {
        let environment = ProcessInfo.processInfo.environment
        let folder = try XCTUnwrap(environment["HUSHPEN_SHOTS_DIR"], "HUSHPEN_SHOTS_DIR is not set")
        let suffix = environment["HUSHPEN_SHOTS_SUFFIX"] ?? "light"
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        continueAfterFailure = false
        phone.launchArguments += ["-onboarded", "YES"]
        phone.launchEnvironment["HUSHPEN_TEST_HISTORY"] = "demo"
        if suffix == "large" { phone.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXL"] }
        phone.launch()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 30))
        sleep(2)
        func shot(_ name: String) {
            try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: folder).appendingPathComponent("\(name)-\(suffix).png"))
        }
        shot("home")
        if suffix != "large" {
            phone.swipeUp()
            sleep(1)
            shot("home-end")
            phone.tab("Home").tap()
            sleep(1)
            element("home.quickSettings").tap()
            sleep(1)
            shot("quick-settings")
            element("quick.done").tap()
            phone.tab("Notes").tap()
            sleep(1)
            shot("notes")
            phone.descendants(matching: .any).matching(identifier: "notes.row").matching(NSPredicate(format: "label CONTAINS %@", "Beta release")).firstMatch.tap()
            sleep(1)
            shot("meeting")
            phone.navigationBars.buttons.firstMatch.tap()
        }
        phone.tab("History").tap()
        sleep(1)
        shot("history")
        guard suffix != "large" else { return }
        phone.scrollViews.descendants(matching: .any).matching(identifier: "history.card").firstMatch.tap()
        XCTAssertTrue(element("history.copy").waitForExistence(timeout: 10))
        sleep(1)
        shot("history-detail")
        phone.navigationBars.buttons.firstMatch.tap()
        phone.tab("Stats").tap()
        sleep(2)
        shot("stats")
        phone.tab("Settings").tap()
        sleep(1)
        shot("settings")
        open("settings.readAloud")
        shot("read-aloud")
        phone.navigationBars.buttons.firstMatch.tap()
        sleep(1)
        shot("settings-middle")
        open("settings.advanced")
        phone.swipeUp()
        sleep(1)
        shot("settings-advanced")
        phone.tab("Settings").tap()
        sleep(1)
        let search = phone.searchFields.firstMatch
        search.tap()
        search.typeText("key")
        sleep(1)
        shot("settings-search")
        // A found row opens with one tap. On an iPad the first tap beside an empty search only closes the search.
        phone.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3) + "models")
        element("settings.models").tap()
        XCTAssertTrue(phone.navigationBars["Models"].waitForExistence(timeout: 10))
        sleep(1)
        shot("models")
        phone.swipeUp()
        phone.swipeUp()
        sleep(1)
        shot("models-end")
    }

    /// Scrolls down to a row and taps it.
    private func open(_ id: String) {
        for _ in 0..<8 where !element(id).exists || !element(id).isHittable { phone.swipeUp(velocity: .slow) }
        element(id).tap()
        sleep(1)
    }

    private func element(_ id: String) -> XCUIElement {
        phone.descendants(matching: .any).matching(identifier: id).firstMatch
    }
}

extension XCUIApplication {
    /// An iPad has its tabs in the bar at the top, and tests see no tab bar there.
    func tab(_ name: String) -> XCUIElement {
        let inBar = tabBars.buttons[name]
        return inBar.exists ? inBar : buttons[name].firstMatch
    }

    /// Brings the app to the front for a tap. iOS drops a tap while the app still slides in.
    func comeToFront() {
        activate()
        sleep(1)
    }
}
