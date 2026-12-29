import XCTest

/// Long dictations that become text while another app is in front, with the speech model chosen in the app.
/// Put a recording of five minutes in `Documents/flow-test.wav`, turn the keyboard on with Full Access, and run it on an
/// iPhone with `TEST_RUNNER_HUSHPEN_LONG_DICTATION=1`: a simulator has no limit on CPU time.
@MainActor
final class BackgroundDictationUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")
    private let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")

    override func setUp() async throws {
        try await super.setUp()
        guard ProcessInfo.processInfo.environment["HUSHPEN_LONG_DICTATION"] == "1" else { throw XCTSkip("Takes minutes on a real iPhone.") }
        continueAfterFailure = false
        phone.launchEnvironment["HUSHPEN_TEST_WAV"] = "documents"
    }

    override func tearDown() async throws {
        editor.terminate()
        phone.terminate()
        try await super.tearDown()
    }

    /// The recording grows as fast as a person speaks, and the open microphone keeps the app running.
    func testALongDictationBecomesTextInTheBackground() {
        phone.launchEnvironment["HUSHPEN_TEST_MICROPHONE"] = "live"
        let (field, start) = dictate(speaking: 296)
        var seconds = 0, saved = false
        while seconds < 420, !saved, (field.value as? String ?? "").count < 1_000 {
            sleep(1)
            seconds = Int(Date().timeIntervalSince(start))
            saved = pill.contains("Your recording is saved")
            XCTAssertEqual(phone.state, .runningBackground, "iOS ended the app after \(seconds) s: \(pill)")
        }
        print("PHONE_MEASUREMENT background-dictation seconds=\(seconds) characters=\((field.value as? String ?? "").count) pill=\(pill)")
        // A large model on an old iPhone is too slow for this. Then the recording has to be in Notes.
        if saved { return findTheNote() }
        XCTAssertGreaterThan((field.value as? String ?? "").count, 1_000)
    }

    /// Without the microphone, such as after a call, iOS gives the app about 30 s. The keyboard says where the recording is.
    /// iOS sets no limit for an app that a test started. Start it first with `devicectl device process launch` and the
    /// environment `HUSHPEN_TEST_WAV=documents` and `HUSHPEN_TEST_MICROPHONE=lost`.
    func testARecordingIsSavedWhenIOSGivesNoMoreTime() {
        // The model is still far from the end of the recording.
        let (_, start) = dictate(speaking: 4, started: true)
        var last = ""
        while Date().timeIntervalSince(start) < 120, !last.contains("saved") {
            usleep(300_000)
            let shown = pill
            guard shown != last else { continue }
            last = shown
            print("PHONE_MEASUREMENT background-time seconds=\(Int(Date().timeIntervalSince(start))) pill=\(last)")
        }
        XCTAssertTrue(last.contains("Your recording is saved"), last)
        findTheNote()
    }

    private func findTheNote() {
        phone.activate()
        phone.tabBars.buttons["Notes"].tap()
        XCTAssertTrue(phone.staticTexts["Voice Note"].firstMatch.waitForExistence(timeout: 10))
    }

    private var pill: String { element("keyboard.status", in: editor).label }

    private func dictate(speaking seconds: UInt32, started: Bool = false) -> (XCUIElement, Date) {
        if !started {
            phone.launch()
            XCTAssertTrue(element("home.words", in: phone).waitForExistence(timeout: 30))
        }
        editor.launch()
        let field = editor.textFields["editor.first"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        XCTAssertTrue(element("keyboard.mic", in: editor).waitForExistence(timeout: 15), "choose Hushpen first")
        element("keyboard.mic", in: editor).tap()
        // iOS opens the microphone only while the app is in front.
        if started { sleep(8) } else {
            expectation(for: NSPredicate(format: "label CONTAINS[c] 'listening'"), evaluatedWith: element("dictation.state", in: phone))
            waitForExpectations(timeout: 30)
        }
        editor.activate()
        XCTAssertTrue(element("keyboard.finish", in: editor).waitForExistence(timeout: 10))
        sleep(seconds)
        element("keyboard.finish", in: editor).tap()
        return (field, Date())
    }

    private func element(_ id: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }
}
