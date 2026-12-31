import XCTest

/// The app's own pages: the first steps, the tabs, and the settings that are close at hand. No test opens a microphone.
@MainActor
final class AppUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")

    override func setUp() async throws {
        try await super.setUp()
        continueAfterFailure = false
    }

    override func tearDown() async throws {
        phone.terminate()
        try await super.tearDown()
    }

    private func open(onboarded: Bool = true, model: Bool = false) {
        phone.launchArguments += ["-onboarded", onboarded ? "YES" : "NO"]
        if model { phone.launchEnvironment["HUSHPEN_TEST_MODEL"] = "ggml-base-q5_1.bin" }
        phone.launch()
    }

    func testTheFirstStepsCanAllWait() {
        open(onboarded: false)
        let next = element("onboarding.next")
        // A phone where everything is set up goes straight to Home.
        guard next.waitForExistence(timeout: 30) else { return XCTAssertTrue(element("home.words").exists) }
        XCTAssertEqual(next.label, "Get Started")
        attach("Welcome")
        next.tap()
        for step in ["Microphone", "Keyboard", "Model"] {
            sleep(1)
            attach(step)
            let skip = element("onboarding.skip")
            if skip.exists { skip.tap() } else { next.tap() }
        }
        XCTAssertTrue(phone.buttons["Done"].firstMatch.waitForExistence(timeout: 5))
        attach("Last step")
        next.tap()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 10))
        attach("Home")
    }

    func testTheWholeSetupCanBeSkipped() {
        open(onboarded: false)
        let skip = element("onboarding.skipAll")
        guard skip.waitForExistence(timeout: 30) else { return XCTAssertTrue(element("home.words").exists) }
        skip.tap()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 10))
        XCTAssertTrue(phone.staticTexts["Finish setup"].firstMatch.exists)
    }

    func testThePhoneHasFourTabsAndNoNotes() {
        open()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 30))
        for name in ["Home", "History", "Stats", "Settings"] { XCTAssertTrue(phone.tab(name).exists, name) }
        XCTAssertFalse(phone.buttons["Notes"].exists)
    }

    func testHistoryOpensWithItsSearchField() {
        phone.launchEnvironment["HUSHPEN_TEST_HISTORY"] = "demo"
        open()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 30))
        phone.tab("History").tap()
        XCTAssertTrue(element("history.card").waitForExistence(timeout: 10))
        let search = phone.searchFields.firstMatch
        XCTAssertTrue(search.exists && search.isHittable, "the field shows without pulling the list down")
        attach("History")
        search.tap()
        search.typeText("zzqqxx")
        XCTAssertTrue(phone.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "No Results")).firstMatch.waitForExistence(timeout: 5))
        attach("No results")
    }

    func testQuickSettingsChangesTheKeyboardSettings() {
        open()
        let gear = element("home.quickSettings")
        XCTAssertTrue(gear.waitForExistence(timeout: 30))
        gear.tap()
        let tile = element("quick.suggestions")
        XCTAssertTrue(tile.waitForExistence(timeout: 5))
        sleep(1)
        attach("Quick Settings")
        let before = tile.value as? String
        tile.tap()
        XCTAssertNotEqual(tile.value as? String, before)
        element("quick.done").tap()
        phone.tab("Settings").tap()
        let row = phone.switches["settings.suggestions"]
        XCTAssertTrue(phone.navigationBars["Settings"].waitForExistence(timeout: 10))
        for _ in 0..<5 where !row.exists { phone.swipeUp(velocity: .slow) }
        XCTAssertTrue(row.exists)
        XCTAssertEqual(row.value as? String == "1", before != "On", "both pages show the same setting")
        attach("Settings")
        phone.tab("Home").tap()
        gear.tap()
        XCTAssertTrue(tile.waitForExistence(timeout: 5))
        tile.tap()
    }

    func testPairedComputerOffersNoSync() {
        open()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 30))
        phone.tab("Settings").tap()
        let search = phone.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        search.tap()
        search.typeText("pairing")
        element("settings.computer").tap()
        XCTAssertTrue(phone.navigationBars["Paired Computer"].waitForExistence(timeout: 10))
        XCTAssertTrue(element("computer.pair").waitForExistence(timeout: 10))
        let sync = NSPredicate(format: "label CONTAINS[c] %@", "sync")
        XCTAssertEqual(phone.buttons.matching(sync).count, 0)
        XCTAssertEqual(phone.staticTexts.matching(sync).count, 0)
        attach("Paired Computer")
    }

    func testStorageListsWhatThePhoneKeeps() {
        open(model: true)
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 60))
        phone.tab("Settings").tap()
        let search = phone.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        search.tap()
        search.typeText("storage")
        element("settings.storage").tap()
        XCTAssertTrue(phone.navigationBars["Storage"].waitForExistence(timeout: 10))
        let delete = phone.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Delete ")).firstMatch
        XCTAssertTrue(delete.waitForExistence(timeout: 10))
        attach("Storage")
        delete.tap()
        XCTAssertTrue(phone.staticTexts["You can download it again."].waitForExistence(timeout: 5), "nothing goes without a question")
        attach("Storage question")
    }

    private func element(_ id: String) -> XCUIElement {
        phone.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func attach(_ name: String) {
        let attachment = XCTAttachment(screenshot: phone.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
