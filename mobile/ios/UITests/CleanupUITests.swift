import XCTest

/// The cleanup button over selected text. It needs an iPhone with a cleanup model and the Hushpen keyboard with Full
/// Access. Text Cleanup can be off.
@MainActor
final class CleanupUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")
    private let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")
    private let short = "hi priya um thanks for the notes i read them on the train\n\nthings to buy:\n- oat milk\n- lemons\n\nthe second section need a clearer example before we send it to the the team"

    override func setUp() async throws {
        try await super.setUp()
        continueAfterFailure = false
        executionTimeAllowance = 900
        phone.terminate()
    }

    override func tearDown() async throws {
        editor.terminate()
        phone.terminate()
        try await super.tearDown()
    }

    func testCleansTheSelectedTextWithoutTheMicrophoneAndUndoBringsItBack() throws {
        let cleaned = try clean(short, languageOfTheText: "short")
        XCTAssertEqual(cleaned.split(separator: "\n", omittingEmptySubsequences: false).count, 7, cleaned)
        XCTAssertTrue(cleaned.contains("Hi Priya"), cleaned)
        XCTAssertTrue(cleaned.contains("- Lemons") || cleaned.contains("- lemons"), cleaned)
        // The bar offers it for 4 s, the tools do as long as the text stays.
        let bar = element("keyboard.undo", in: editor)
        (bar.exists ? bar : element("keyboard.edit.undo", in: editor)).tap()
        XCTAssertTrue(wait(10) { self.text == self.short }, text)
    }

    /// iOS shows a keyboard only the first and the last part of a long selection. Nothing may get lost.
    func testCleansALongTextAndTheUndoToolBringsItBack() throws {
        let letter = [
            "hi priya um thanks for the notes from the workshop i read them on the train this morning and i think they cover the the main points well but the second section need a clearer example before we send it to the others",
            "um the garden project is going fine we planted the lemon trees on saturday and the neighbours helped with the fence so the only thing left is the the path to the shed which ravi wants to do in march when the ground is dry",
            "about the trip to lisbon i looked at the the trains and the night one is cheaper but it arrives at five in the morning so um maybe we take the later one and have breakfast on the way what do you think",
            "my sister asked if we can bring the big table for the party she has chairs for twenty people but um only two small tables and the the weather should be good enough to eat outside",
        ]
        let long = (letter + letter + letter).joined(separator: "\n\n")
        let cleaned = try clean(long, languageOfTheText: "long")
        let parts = cleaned.components(separatedBy: "\n\n")
        XCTAssertEqual(parts.count, 12)
        XCTAssertGreaterThan(cleaned.count, long.count * 8 / 10)
        for (index, part) in parts.enumerated() {
            XCTAssertFalse(part.contains("the the"), "\(index): \(part)")
            XCTAssertTrue(part.contains(["workshop", "lemon trees", "Lisbon", "table"][index % 4]), "\(index): \(part)")
        }
        // Longer than the bar offers its own Undo.
        sleep(6)
        let undo = element("keyboard.edit.undo", in: editor)
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        undo.tap()
        XCTAssertTrue(wait(60) { self.text == long }, "the original is back: \(text.count) of \(long.count) characters")
    }

    func testCleansTextThatIsNotEnglish() throws {
        let cleaned = try clean("hola priya gracias por las notas las leí en el tren la segunda parte necesita un ejemplo más claro", languageOfTheText: "spanish")
        XCTAssertTrue(cleaned.lowercased().contains("gracias por las notas"), cleaned)
        XCTAssertTrue(cleaned.contains("."), cleaned)
    }

    /// The text around the selection stays as it is, also after Undo.
    func testCleansSomeLinesInTheMiddleAndLeavesTheRest() throws {
        let start = "Dear all,\nthis um stays the the same.\n", end = "\nthis um stays too 👍🏽"
        let lines = "hi priya um thanks for the notes 👩‍👩‍👧\nनमस्ते दुनिया हम कल मिलते हैं\nwe meet at the the station at ten\num bring the printed invoices please"
        let whole = start + lines + end
        let cleaned = try clean(whole, languageOfTheText: "middle", selected: lines)
        XCTAssertTrue(cleaned.hasPrefix(start), cleaned)
        XCTAssertTrue(cleaned.hasSuffix(end), cleaned)
        let middle = cleaned.dropFirst(start.count).dropLast(end.count)
        XCTAssertEqual(middle.split(separator: "\n").count, 4, cleaned)
        XCTAssertFalse(middle.contains("the the"), cleaned)
        XCTAssertTrue(middle.contains("दुनिया"), cleaned)
        let undo = element("keyboard.edit.undo", in: editor)
        XCTAssertTrue(undo.waitForExistence(timeout: 8))
        undo.tap()
        XCTAssertTrue(wait(20) { self.text == whole }, text)
        let redo = element("keyboard.edit.redo", in: editor)
        XCTAssertTrue(redo.waitForExistence(timeout: 5))
        sleep(2)
        redo.tap()
        XCTAssertTrue(wait(20) { self.text == cleaned }, text)
    }

    private var text: String { editor.textViews["editor.text"].value as? String ?? "" }

    private func clean(_ raw: String, languageOfTheText name: String, selected: String? = nil) throws -> String {
        editor.launchEnvironment["EDITOR_TEXT"] = raw
        editor.launchEnvironment["EDITOR_SELECTION"] = selected
        editor.launch()
        editor.buttons["Select everything"].tap()
        useKeyboard()
        let button = element("keyboard.edit.cleanup", in: editor)
        XCTAssertTrue(button.waitForExistence(timeout: 10))
        keep("\(name) selected")
        let start = Date()
        button.tap()
        // The page says what it does. It never says that it listens.
        let state = element("dictation.state", in: phone)
        XCTAssertTrue(state.waitForExistence(timeout: 20))
        keep("\(name) app")
        var seen: [String] = []
        XCTAssertTrue(wait(600) {
            let label = state.label
            if seen.last != label { seen.append(label) }
            return !["Cleaning up", "Listening", "Transcribing"].contains(label)
        })
        print("PHONE_MEASUREMENT cleanup \(name) characters=\(raw.count) seconds=\(Date().timeIntervalSince(start)) states=\(seen)")
        keep("\(name) done")
        if seen.last == "No Cleanup Model" { throw XCTSkip("This iPhone has no cleanup model.") }
        XCTAssertEqual(seen.last, "Done", element("dictation.notice", in: phone).label)
        XCTAssertFalse(seen.contains("Listening"))
        editor.activate()
        let back = Date()
        XCTAssertTrue(wait(20) { self.text != raw }, "the text was replaced")
        // A long text goes away letter by letter.
        var last = "", still = Date()
        XCTAssertTrue(wait(60) {
            let now = self.text
            if now != last { (last, still) = (now, Date()) }
            return Date().timeIntervalSince(still) > 2
        })
        print("PHONE_MEASUREMENT cleanup \(name) replaced after \(still.timeIntervalSince(back)) s")
        keep("\(name) replaced")
        print("PHONE_MEASUREMENT cleanup \(name) text=\(text.prefix(400).debugDescription)")
        return text
    }

    private func wait(_ seconds: TimeInterval, until done: () -> Bool) -> Bool {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end {
            if done() { return true }
            Thread.sleep(forTimeInterval: 0.1)
        }
        return done()
    }

    private func useKeyboard() {
        let ours = element("keyboard.status", in: editor)
        if ours.waitForExistence(timeout: 4) { return }
        let globe = editor.buttons.matching(NSPredicate(format: "label BEGINSWITH[c] %@", "Next keyboard")).firstMatch
        // Without a globe our own keyboard is on its way: its first start after an install takes longer.
        guard globe.waitForExistence(timeout: 5) else { return XCTAssertTrue(ours.waitForExistence(timeout: 15)) }
        globe.press(forDuration: 1.5)
        let keyboard = editor.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "Hushpen")).firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5), "the Hushpen keyboard is on")
        keyboard.tap()
        XCTAssertTrue(ours.waitForExistence(timeout: 15))
    }

    private func element(_ id: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
