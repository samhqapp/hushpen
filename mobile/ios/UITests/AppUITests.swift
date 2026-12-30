import XCTest

/// The app's own pages: the first steps, voice notes, meetings, and the settings that are close at hand. The recordings
/// come from `Documents/flow-test.wav` (or `meeting-test.wav`), so no test opens a microphone.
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

    func testAVoiceNoteIsRecordedAndBecomesText() {
        open(model: true)
        let record = element("home.note")
        XCTAssertTrue(record.waitForExistence(timeout: 60))
        record.tap()
        let pause = element("recorder.pause")
        XCTAssertTrue(pause.waitForExistence(timeout: 10))
        sleep(2)
        attach("Recording")
        pause.tap()
        XCTAssertTrue(phone.buttons["Resume"].waitForExistence(timeout: 5))
        attach("Paused")
        pause.tap()
        element("recorder.done").tap()
        let title = element("note.title")
        XCTAssertTrue(title.waitForExistence(timeout: 10), "the finished note opens")
        attach("Note at work")
        XCTAssertTrue(element("note.text").waitForExistence(timeout: 180))
        XCTAssertTrue(element("note.play").exists)
        attach("Note")
        title.tap()
        title.typeText("Test note\n")
        phone.navigationBars.buttons.firstMatch.tap()
        let row = phone.descendants(matching: .any).matching(identifier: "notes.row").matching(NSPredicate(format: "label CONTAINS %@", "Test note")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        attach("Notes")
        row.tap()
        element("note.delete").tap()
        confirmDelete()
        XCTAssertTrue(row.waitForNonExistence(timeout: 10))
    }

    func testAMeetingAsksForConsentAndCanBeThrownAway() {
        open()
        let record = element("home.meeting")
        XCTAssertTrue(record.waitForExistence(timeout: 30))
        record.tap()
        XCTAssertTrue(phone.staticTexts["Tell everyone that you are recording."].waitForExistence(timeout: 10))
        sleep(4)
        attach("Meeting")
        element("recorder.discard").tap()
        confirmDelete()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 10))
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

    func testSyncIsReachableFromSettingsSearch() {
        open()
        XCTAssertTrue(element("home.words").waitForExistence(timeout: 30))
        phone.tab("Settings").tap()
        let search = phone.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        search.tap()
        search.typeText("sync")
        element("settings.computer").tap()
        let action = phone.buttons.matching(NSPredicate(format: "label IN %@", ["Start New Sync", "Show Sync Code"])).firstMatch
        XCTAssertTrue(action.waitForExistence(timeout: 10))
        XCTAssertFalse(phone.buttons["Hide Sync Code"].exists)
        attach("Encrypted Sync")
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

    /// The question's own button has no identifier. The one that asked has.
    private func confirmDelete() {
        let answer = phone.buttons.matching(NSPredicate(format: "label == %@ AND identifier != %@ AND identifier != %@", "Delete", "note.delete", "recorder.discard")).firstMatch
        XCTAssertTrue(answer.waitForExistence(timeout: 5))
        answer.tap()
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
