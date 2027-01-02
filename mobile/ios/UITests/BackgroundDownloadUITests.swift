import XCTest

/// A model download that goes on after the person left the app. It needs the internet and a real iPhone: a simulator
/// suspends no app. Start the app first with `devicectl device process launch`, because iOS sets no limit for an app that
/// a test started, and name a speech model that is not downloaded in `TEST_RUNNER_HUSHPEN_DOWNLOAD_MODEL`.
@MainActor
final class BackgroundDownloadUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")

    /// Opt in on a phone with a working speech model and the Hushpen keyboard already selected.
    /// Set TEST_RUNNER_HUSHPEN_THREE_DOWNLOADS=1 and dictate a short sentence when Listening appears.
    func testThreeDownloadsOnDevice() throws {
        guard ProcessInfo.processInfo.environment["HUSHPEN_THREE_DOWNLOADS"] == "1" else {
            throw XCTSkip("Needs three real downloads and dictation on the phone.")
        }
        // Every TinyASR pack in the catalog is under 40 MB. Leave another 3 GB free.
        let volume = try FileManager.default.attributesOfFileSystem(forPath: NSHomeDirectory())
        let free = try XCTUnwrap(volume[.systemFreeSize] as? NSNumber).uint64Value
        try XCTSkipIf(free < 3_000_000_000 + 3 * 40_000_000, "Only \(free) bytes free on the phone.")
        phone.activate()
        phone.tab("Settings").tap()
        open("settings.models")
        open("models.packs")
        phone.swipeUp()
        let prefix = "models.download.tinyasr-"
        let buttons = phone.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", prefix))
        let ids = buttons.allElementsBoundByIndex.compactMap { button -> String? in
            guard button.isHittable else { return nil }
            let id = String(button.identifier.dropFirst("models.download.".count))
            let row = element("packs.\(id)")
            guard row.exists, !element("packs.delete.\(id)").exists,
                  !row.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Damaged'")).firstMatch.exists else { return nil }
            return id
        }
        try XCTSkipIf(ids.count < 3, "Need three visible, uninstalled language packs.")
        var started = [String]()
        defer { removeTestPacks(started) }
        for id in ids.prefix(3) {
            let button = element("models.download.\(id)")
            guard button.isHittable else { return XCTFail("Pack moved before download: \(id)") }
            button.tap()
            started.append(id)
            print("Started test pack \(id)")
        }
        let lines = phone.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Downloading '"))
        for _ in 0..<30 {
            if lines.count >= 3 { break }
            usleep(300_000)
        }
        keep("three downloads")
        XCTAssertGreaterThanOrEqual(lines.count, 3)
        element("packs.close").tap()
        let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")
        editor.launch()
        let field = editor.textFields["editor.first"]
        guard field.waitForExistence(timeout: 10) else { return XCTFail("Missing test field") }
        field.tap()
        let mic = editor.descendants(matching: .any)["keyboard.mic"]
        guard mic.waitForExistence(timeout: 10) else { return XCTFail("Hushpen keyboard unavailable") }
        mic.tap()
        let state = element("dictation.state")
        expectation(for: NSPredicate(format: "label CONTAINS[c] 'listening'"), evaluatedWith: state)
        waitForExpectations(timeout: 30)
        editor.activate()
        let finish = editor.descendants(matching: .any)["keyboard.finish"]
        guard finish.waitForExistence(timeout: 10) else { return XCTFail("Missing Finish button") }
        sleep(4)
        finish.tap()
        phone.activate()
        expectation(for: NSPredicate(format: "label CONTAINS[c] 'done'"), evaluatedWith: state)
        waitForExpectations(timeout: 90)
    }

    private func removeTestPacks(_ ids: [String]) {
        phone.activate()
        if element("dictation.cancel").exists { element("dictation.cancel").tap() }
        if element("dictation.close").exists { element("dictation.close").tap() }
        if !element("packs.close").exists {
            if !element("models.packs").exists {
                phone.tab("Settings").tap()
                open("settings.models")
            }
            open("models.packs")
            phone.swipeUp()
        }
        for id in ids {
            let delete = element("packs.delete.\(id)")
            if element("models.download.\(id)").exists { continue }
            guard delete.waitForExistence(timeout: 90) else {
                XCTFail("Test pack still pending: \(id)")
                continue
            }
            delete.tap()
            phone.buttons["Delete"].tap()
            XCTAssertTrue(element("models.download.\(id)").waitForExistence(timeout: 10), id)
        }
    }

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
