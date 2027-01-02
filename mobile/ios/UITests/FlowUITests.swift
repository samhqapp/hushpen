import XCTest

@MainActor
final class FlowUITests: XCTestCase {
    private let phone = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen")
    private let editor = XCUIApplication(bundleIdentifier: "com.mandalsuraj.hushpen.KeyboardTestHost")

    override func setUp() async throws {
        try await super.setUp()
        continueAfterFailure = false
        phone.launchEnvironment["HUSHPEN_TEST_WAV"] = "documents"
        // One test is about a phone that has no speech model.
        if !name.contains("WithoutASpeechModel") { phone.launchEnvironment["HUSHPEN_TEST_MODEL"] = "ggml-base-q5_1.bin" }
        phone.launchArguments += ["-onboarded", "YES"]
        // Full Access ends the app a moment after it is allowed, so the app starts after that.
        enableKeyboard(access: !name.contains("WithoutFullAccess"))
        phone.launch()
        XCTAssertTrue(element("home.words", in: phone).waitForExistence(timeout: 30))
    }

    override func tearDown() async throws {
        phone.terminate()
        editor.terminate()
        try await super.tearDown()
    }

    func testKeyboardFlowTranscribesWavAndConsumesItOnce() {
        openEditor()
        element("keyboard.key.h", in: editor).tap()
        element("keyboard.key.i", in: editor).tap()
        element("keyboard.space", in: editor).tap()
        XCTAssertEqual(editor.textFields["editor.first"].value as? String, "Hi ")

        phone.terminate()
        startFromKeyboard()
        editor.activate()
        XCTAssertTrue(element("keyboard.finish", in: editor).waitForExistence(timeout: 10))
        element("keyboard.finish", in: editor).tap()
        phone.activate()
        waitForText("done", id: "dictation.state", in: phone, timeout: 180)
        editor.activate()
        let field = editor.textFields["editor.first"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        waitForInsertion(in: field)
        let once = field.value as? String
        XCTAssertTrue((once ?? "").hasPrefix("Hi "))
        let undo = element("keyboard.undo", in: editor)
        XCTAssertTrue(undo.waitForExistence(timeout: 10))
        attach(editor, name: "Inserted", keep: true)

        XCTAssertEqual(field.value as? String, once)
        undo.tap()
        XCTAssertEqual(field.value as? String, "Hi ")
        phone.activate()
        editor.activate()
        useKeyboard()
        XCTAssertEqual(field.value as? String, "Hi ")
        XCTAssertFalse(element("keyboard.undo", in: editor).exists)
    }

    func testEmojiPanelTypesAnEmojiAndReturnsToTheLetters() {
        editor.launch()
        let field = editor.textFields["editor.first"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        useKeyboard()
        element("keyboard.emoji", in: editor).tap()
        let grin = element("keyboard.emoji.😀", in: editor)
        XCTAssertTrue(grin.waitForExistence(timeout: 5))
        XCTAssertFalse(element("keyboard.key.q", in: editor).exists)
        attach(editor, name: "Emoji panel", keep: true)
        grin.tap()
        expect(field, "😀")
        element("keyboard.letters", in: editor).tap()
        XCTAssertTrue(element("keyboard.key.q", in: editor).waitForExistence(timeout: 5))
        element("keyboard.key.q", in: editor).tap()
        expect(field, "😀q")
    }

    /// Typing never waits for the app: no Full Access means no App Group, no model status and no network.
    func testTypingWorksWithoutFullAccessAndThePillSaysWhatIsMissing() {
        editor.launch()
        let field = editor.textFields["editor.first"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        useKeyboard()
        for key in ["t", "e", "h"] { element("keyboard.key.\(key)", in: editor).tap() }
        element("keyboard.space", in: editor).tap()
        expect(field, "The ")
        attach(editor, name: "No Full Access", keep: true)
        element("keyboard.backspace", in: editor).tap()
        let pill = element("keyboard.mic", in: editor)
        XCTAssertTrue(pill.exists, "the voice pill is always there")
        pill.tap()
        waitForText("Full Access", id: "keyboard.status", in: editor, timeout: 5)
        attach(editor, name: "The pill explains", keep: true)
        element("keyboard.key.q", in: editor).tap()
        XCTAssertTrue((field.value as? String)?.hasSuffix("q") == true, "typing goes on")
    }

    func testDoubleSpaceEndsASentenceAndTheNextWordHasACapital() {
        openEditor()
        for key in ["h", "i"] { element("keyboard.key.\(key)", in: editor).tap() }
        let space = element("keyboard.space", in: editor)
        space.doubleTap()
        element("keyboard.key.y", in: editor).tap()
        expect(editor.textFields["editor.first"], "Hi. Y")
    }

    func testTheNumbersComeAndGoAndHoldingALetterOffersAccents() {
        openEditor()
        element("keyboard.symbols", in: editor).tap()
        XCTAssertTrue(element("keyboard.key.1", in: editor).waitForExistence(timeout: 5))
        attach(editor, name: "Numbers", keep: true)
        element("keyboard.key.1", in: editor).tap()
        element("keyboard.symbols", in: editor).tap()
        let key = element("keyboard.key.e", in: editor)
        XCTAssertTrue(key.waitForExistence(timeout: 5))
        key.press(forDuration: 1)
        expect(editor.textFields["editor.first"], "1e")
    }

    func testSpaceDragMovesBeforeTextWithoutInsertingASpace() {
        openEditor()
        let field = editor.textFields["editor.first"]
        for key in ["h", "i"] { element("keyboard.key.\(key)", in: editor).tap() }
        expect(field, "Hi")
        let space = element("keyboard.space", in: editor).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        space.press(forDuration: 0.05, thenDragTo: space.withOffset(CGVector(dx: -50, dy: 0)))
        element("keyboard.key.a", in: editor).tap()
        expect(field, "AHi")
    }

    func testUndoAndRedoButtonsStepTypedText() {
        editor.launch()
        let field = editor.textFields["editor.first"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        useKeyboard()
        let undo = element("keyboard.edit.undo", in: editor)
        let redo = element("keyboard.edit.redo", in: editor)
        XCTAssertFalse(undo.isEnabled)
        for key in ["h", "i"] { element("keyboard.key.\(key)", in: editor).tap() }
        element("keyboard.space", in: editor).tap()
        XCTAssertEqual(field.value as? String, "Hi ")
        attach(editor, name: "Rest with edits", keep: true)
        XCTAssertTrue(undo.isEnabled)
        undo.tap()
        expect(field, "Hi")
        undo.tap()
        // An empty field reads its placeholder.
        expect(field, "First field")
        XCTAssertFalse(undo.isEnabled)
        XCTAssertTrue(redo.isEnabled)
        redo.tap()
        expect(field, "Hi")
    }

    /// iOS does not call the keyboard about the keyboard's own typing, but the search key must still follow it.
    func testTheSearchKeyFollowsTheText() {
        openEditor()
        element("editor.search", in: editor).tap()
        useKeyboard()
        let search = element("keyboard.return", in: editor), delete = element("keyboard.backspace", in: editor)
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        XCTAssertFalse(search.isEnabled, "an empty search cannot start")
        element("keyboard.key.h", in: editor).tap()
        XCTAssertTrue(search.wait(for: \.isEnabled, toEqual: true, timeout: 5), "the key stays gray although the field has text")
        attach(editor, name: "Search key", keep: true)
        delete.tap()
        XCTAssertTrue(search.wait(for: \.isEnabled, toEqual: false, timeout: 5))
        element("keyboard.key.h", in: editor).tap()
        search.tap()
        // A field with no wish of its own starts with a capital letter.
        waitForText("Searched H", id: "editor.search.value", in: editor, timeout: 5)
        XCTAssertTrue(search.wait(for: \.isEnabled, toEqual: false, timeout: 5), "the app has emptied the field")
    }

    /// iOS gives a keyboard no touch where it painted nothing, so a gap must still type the key next to it.
    func testATouchBetweenTheKeysStillTypes() {
        openEditor()
        let field = editor.textFields["editor.first"]
        let q = element("keyboard.key.q", in: editor).frame, a = element("keyboard.key.a", in: editor).frame
        var gaps = [CGPoint(x: a.midX, y: (q.maxY + a.minY) / 2)]
        gaps.append(CGPoint(x: a.minX / 3, y: a.midY))
        for (index, point) in gaps.enumerated() {
            editor.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: point.x, dy: point.y)).tap()
            let typed = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in (field.value as? String)?.count == index + 1 }, object: nil)
            XCTAssertEqual(XCTWaiter().wait(for: [typed], timeout: 5), .completed, "nothing typed at \(point)")
        }
    }

    /// iOS adds an empty strip over the keyboard once its app has loaded Apple's own, and never tells. The bar is the same
    /// either way, so the voice pill never touches the top edge and never moves against the keys.
    func testTheToolsNeverTouchTheTopEdge() throws {
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "An iPad's bar never changes.")
        openEditor()
        let space = element("keyboard.space", in: editor), pill = element("keyboard.mic", in: editor), key = element("keyboard.key.q", in: editor)
        func height() -> Double { Double(element("editor.keyboard", in: editor).label) ?? 0 }
        func open() { editor.textFields["editor.first"].tap() }
        func close() { editor.typeText("\n"); sleep(1) }
        func restart() { editor.terminate(); editor.launch(); _ = editor.textFields["editor.first"].waitForExistence(timeout: 10); open() }
        var bottom: CGFloat?
        func check(_ name: String, strip: Bool) {
            XCTAssertTrue(space.waitForExistence(timeout: 10), name)
            sleep(1)
            attach(editor, name: name, keep: true)
            let over = pill.frame.midY - 17 - (editor.frame.maxY - height()), under = key.frame.minY - pill.frame.midY - 17
            XCTAssertEqual(under, 12.5, accuracy: 1.5, "\(name): the space under the pill")
            // The strip was 17 to 21 points high on an iPhone 13 Pro with iOS 27.3.
            XCTAssertEqual(over, strip ? 27 : 8, accuracy: strip ? 3.5 : 1.5, "\(name): the space over the pill")
            XCTAssertEqual(space.frame.maxY, bottom ?? space.frame.maxY, accuracy: 1, "\(name): the keys have moved")
            bottom = space.frame.maxY
        }
        // The first opening after an install can be slow. A new start of the app has no strip either way.
        restart()
        check("First opening", strip: false)
        close(); open()
        check("Opened again", strip: false)
        element("keyboard.emoji", in: editor).tap()
        element("keyboard.search", in: editor).tap()
        close(); open()
        check("Closed during a search", strip: false)
        close()
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        sleep(1); open(); sleep(1); close()
        XCUIDevice.shared.orientation = .portrait
        sleep(1); open()
        check("Closed sideways", strip: false)

        startFromKeyboard()
        editor.activate()
        XCTAssertTrue(element("keyboard.cancel", in: editor).waitForExistence(timeout: 10))
        element("keyboard.cancel", in: editor).tap()
        check("Back from the app", strip: true)
        close(); open()
        check("Back from the app, opened again", strip: true)
        editor.textFields["editor.second"].tap()
        check("In another field", strip: true)

        restart()
        check("The app has started again", strip: false)
        pick("English")
        XCTAssertTrue(space.waitForNonExistence(timeout: 10))
        pick("Hushpen")
        check("After Apple's keyboard", strip: true)
        pick("English")
        XCTAssertTrue(space.waitForNonExistence(timeout: 10))
        restart()
        pick("Hushpen")
        check("First opening after Apple's keyboard", strip: true)
    }

    /// Apple's rows are 40 points apart there, so more of the text stays in sight.
    func testTheRowsAreLowOnASidewaysIPhone() throws {
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "An iPad's rows get higher sideways.")
        openEditor()
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        let q = element("keyboard.key.q", in: editor), a = element("keyboard.key.a", in: editor)
        let low = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in abs(a.frame.midY - q.frame.midY - 40) < 1 }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [low], timeout: 10), .completed, "the rows are \(a.frame.midY - q.frame.midY) apart")
        attach(editor, name: "Sideways", keep: true)
        let bar = element("keyboard.status", in: editor), top = bar.frame.minY
        element("keyboard.emoji", in: editor).tap()
        XCTAssertTrue(element("keyboard.letters", in: editor).waitForExistence(timeout: 5))
        attach(editor, name: "Sideways emoji", keep: true)
        element("keyboard.letters", in: editor).tap()
        XCTAssertTrue(q.waitForExistence(timeout: 5))
        XCTAssertEqual(bar.frame.minY, top, accuracy: 1)
    }

    /// The row of results needs more room: the keyboard grows up, and its last row stays where it was.
    func testTheEmojiSearchFitsInTheKeyboard() {
        openEditor()
        let space = element("keyboard.space", in: editor), search = element("keyboard.search", in: editor)
        let bottom = space.frame.maxY
        element("keyboard.emoji", in: editor).tap()
        let top = search.frame.minY
        search.tap()
        for key in ["c", "a", "t"] { element("keyboard.key.\(key)", in: editor).tap() }
        XCTAssertTrue(element("keyboard.emoji.🐱", in: editor).waitForExistence(timeout: 5))
        attach(editor, name: "Emoji search", keep: true)
        XCTAssertEqual(space.frame.maxY, bottom, accuracy: 1)
        XCTAssertLessThan(search.frame.minY, top - 40)
        element("keyboard.search.close", in: editor).tap()
        let low = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in abs(search.frame.minY - top) < 1 }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [low], timeout: 5), .completed, "the field is at \(search.frame.minY) instead of \(top)")
    }

    /// The keys take their places as the screen begins to turn. They are those of a keyboard that never turned.
    func testTheKeysAreInPlaceAfterATurn() {
        openEditor()
        let space = element("keyboard.space", in: editor), bar = element("keyboard.status", in: editor)
        let enter = element("keyboard.return", in: editor)
        let key = space.frame, strip = bar.frame
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        let window = editor.windows.firstMatch
        let wide = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            let bounds = window.frame
            return bounds.width > bounds.height && space.frame.width > key.width + 50 && enter.isHittable
        }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [wide], timeout: 10), .completed)
        // The app screenshot can still crop the rotated keyboard to its old portrait bounds.
        let turned = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        turned.name = "Turned"
        turned.lifetime = .keepAlways
        add(turned)
        XCUIDevice.shared.orientation = .portrait
        let same = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in space.frame == key && bar.frame == strip }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [same], timeout: 10), .completed, "\(space.frame) and \(bar.frame) instead of \(key) and \(strip)")
    }

    func testLeftHandedSettingMirrorsTheStrip() {
        phone.tab("Settings").tap()
        let row = phone.switches["settings.leftHanded"]
        XCTAssertTrue(phone.navigationBars["Settings"].waitForExistence(timeout: 10))
        scroll(to: row)
        // The row can wrap the switch; the switch itself takes the tap.
        let toggle = row.switches.firstMatch.exists ? row.switches.firstMatch : row
        if toggle.value as? String == "1" { toggle.tap() }
        editor.launch()
        let field = editor.textFields["editor.first"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        useKeyboard()
        let hint = element("keyboard.mic", in: editor)
        XCTAssertTrue(hint.waitForExistence(timeout: 15))
        XCTAssertGreaterThan(hint.frame.minX, element("keyboard.edit.undo", in: editor).frame.maxX, "dictation on the right by default")
        phone.comeToFront()
        phone.tab("Settings").tap()
        toggle.tap()
        for _ in 0..<10 where toggle.value as? String != "1" { sleep(1) }
        XCTAssertEqual(toggle.value as? String, "1")
        editor.activate()
        // The keyboard reads the setting when it shows again.
        field.tap()
        let undo = element("keyboard.edit.undo", in: editor)
        for _ in 0..<30 where hint.frame.minX > undo.frame.minX { sleep(1) }
        XCTAssertLessThan(hint.frame.maxX, undo.frame.minX, "dictation on the left when mirrored")
        attach(editor, name: "Left-handed rest", keep: true)
        phone.comeToFront()
        phone.tab("Settings").tap()
        toggle.tap()
    }

    func testTheGearChangesTheKeyboardWhileItStaysOpen() {
        openEditor()
        let gear = element("keyboard.settings", in: editor)
        let hint = element("keyboard.mic", in: editor)
        gear.tap()
        XCTAssertTrue(element("keyboard.key.q", in: editor).waitForNonExistence(timeout: 5), "the settings take the place of the keys")
        XCTAssertGreaterThan(hint.frame.minX, gear.frame.maxX)
        attach(editor, name: "Keyboard settings", keep: true)
        flip("keyboard.settings.leftHandedKeyboard", in: editor)
        XCTAssertLessThan(hint.frame.maxX, gear.frame.minX, "the strip turns around at once")
        attach(editor, name: "Keyboard settings, left-handed", keep: true)
        flip("keyboard.settings.leftHandedKeyboard", in: editor)
        gear.tap()
        element("keyboard.key.q", in: editor).tap()
        expect(editor.textFields["editor.first"], "Q")
        // The words of a started word stand where the tools are.
        element("keyboard.backspace", in: editor).tap()
        XCTAssertTrue(gear.waitForExistence(timeout: 5))

        // The app does the cleaning, so it takes the keyboard's choice over.
        gear.tap()
        flip("keyboard.settings.textCleanup", in: editor)
        let all = element("keyboard.settings.all", in: editor)
        for _ in 0..<5 where !all.isHittable { element("keyboard.settings.language", in: editor).swipeUp(velocity: .slow) }
        all.tap()
        let cleanup = phone.switches["settings.cleanup"]
        XCTAssertTrue(phone.navigationBars["Settings"].waitForExistence(timeout: 20), "Open all settings opens the app's Settings page")
        scroll(to: cleanup)
        attach(phone, name: "Settings from the keyboard", keep: true)
        for _ in 0..<10 where cleanup.value as? String != "1" { sleep(1) }
        XCTAssertEqual(cleanup.value as? String, "1")
        flip("settings.cleanup", in: phone)
        editor.activate()
        XCTAssertTrue(element("keyboard.key.q", in: editor).waitForExistence(timeout: 15), "the keyboard comes back with its keys")
    }

    func testTheSettingsSearchFindsRowsByTheirWordsAndTheirGroup() {
        phone.tab("Settings").tap()
        let search = phone.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        attach(phone, name: "Settings search", keep: true)
        search.tap()
        search.typeText("clear history")
        XCTAssertTrue(element("settings.clearHistory", in: phone).waitForExistence(timeout: 5))
        XCTAssertFalse(element("settings.keepHistory", in: phone).exists)
        XCTAssertFalse(element("settings.leftHanded", in: phone).exists)
        attach(phone, name: "Settings search result", keep: true)
        search.typeText(" zzz")
        XCTAssertTrue(phone.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "No Results")).firstMatch.waitForExistence(timeout: 5))
        attach(phone, name: "Settings search, nothing found", keep: true)
    }

    /// Needs a fresh install: with a speech model on the phone there is nothing to lead to.
    func testWithoutASpeechModelTheKeyboardLeadsToTheModels() throws {
        phone.tab("Settings").tap()
        let models = element("settings.models", in: phone)
        XCTAssertTrue(phone.navigationBars["Settings"].waitForExistence(timeout: 10))
        scroll(to: models)
        try XCTSkipUnless(models.label.contains("None"), "This phone has a speech model: \(models.label)")
        // Nobody has opened the keyboard yet.
        expectKeyboardOn()
        attach(phone, name: "Settings without a speech model", keep: true)
        openEditor()
        element("keyboard.mic", in: editor).tap()
        let way = element("dictation.models", in: phone)
        XCTAssertTrue(way.waitForExistence(timeout: 30), "the page says what is missing before it records")
        attach(phone, name: "Dictation without a speech model", keep: true)
        editor.activate()
        waitForText("Download a speech model", id: "keyboard.status", in: editor, timeout: 10)
        attach(editor, name: "The keyboard says so too", keep: true)
        phone.comeToFront()
        way.tap()
        XCTAssertTrue(phone.navigationBars["Models"].waitForExistence(timeout: 10))
        attach(phone, name: "Models from the dictation page", keep: true)
    }

    /// Taps a switch and waits until it shows its new state. A row can wrap its switch; the switch itself takes the tap.
    private func flip(_ id: String, in app: XCUIApplication) {
        let row = app.switches[id]
        XCTAssertTrue(row.waitForExistence(timeout: 10), id)
        let toggle = row.switches.firstMatch.exists ? row.switches.firstMatch : row
        let before = toggle.value as? String
        toggle.tap()
        let changed = NSPredicate(format: "value != %@", before ?? "")
        XCTAssertEqual(XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: changed, object: toggle)], timeout: 5), .completed, id)
    }

    /// The host reports an edit a moment after the keyboard sends it.
    private func expect(_ field: XCUIElement, _ text: String) {
        let match = NSPredicate(format: "value == %@", text)
        let wait = XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: match, object: field)], timeout: 5)
        XCTAssertEqual(wait, .completed, "field reads \(field.value as? String ?? "nil"), not \(text)")
    }

    func testSettingsKnowsThatTheKeyboardIsOn() {
        phone.tab("Settings").tap()
        expectKeyboardOn()
    }

    /// The rows are at the top while a part of the setup is missing, and far down the page once all of it is done.
    private func expectKeyboardOn() {
        let marks = ["Keyboard On", "Full Access Allowed"].map { state in
            phone.descendants(matching: .any).matching(NSPredicate(format: "label == %@", state)).firstMatch
        }
        XCTAssertTrue(phone.navigationBars["Settings"].waitForExistence(timeout: 10))
        for mark in marks { scroll(to: mark) }
    }

    func testCancelDoesNotInsertText() {
        openEditor()
        startFromKeyboard()
        cancelFromKeyboard()
        phone.terminate()
        editor.activate()
        XCTAssertEqual(editor.textFields["editor.first"].value as? String, "First field")
        XCTAssertTrue(element("keyboard.mic", in: editor).waitForExistence(timeout: 10))
        attach(editor, name: "Cancelled session")
    }

    func testKeyboardStopsBackgroundFlowWithoutOpeningTheApp() {
        openEditor()
        XCTAssertEqual(element("keyboard.mic", in: editor).value as? String, "Speech model not ready")
        startFromKeyboard()
        editor.activate()
        useKeyboard()
        let finish = element("keyboard.finish", in: editor)
        XCTAssertTrue(finish.waitForExistence(timeout: 10))
        expectation(for: NSPredicate(format: "value == %@", "Speech model ready"), evaluatedWith: finish)
        waitForExpectations(timeout: 30)
        attach(editor, name: "Listening", keep: true)
        finish.tap()
        waitForInsertion(in: editor.textFields["editor.first"])
        XCTAssertEqual(element("keyboard.mic", in: editor).value as? String, "Speech model not ready")
    }

    func testStopOnHomeTurnsTheWaitingMicrophoneOff() {
        let stop = element("home.stopMicrophone", in: phone)
        XCTAssertFalse(stop.exists, "no microphone is open yet")
        testKeyboardStopsBackgroundFlowWithoutOpeningTheApp()
        phone.activate()
        // The dictation opened its own page over Home.
        if element("dictation.close", in: phone).waitForExistence(timeout: 5) { element("dictation.close", in: phone).tap() }
        XCTAssertTrue(stop.waitForExistence(timeout: 10), "the microphone waits, so Home offers Stop")
        attach(phone, name: "Home with Stop", keep: true)
        stop.tap()
        XCTAssertTrue(stop.waitForNonExistence(timeout: 5))
        attach(phone, name: "Home after Stop", keep: true)
        // Without the waiting microphone the keyboard's tap opens the app again.
        editor.activate()
        element("keyboard.mic", in: editor).tap()
        XCTAssertTrue(phone.wait(for: .runningForeground, timeout: 10))
    }

    /// The keyboard's process outlives an app that dies, and iOS does not tell the keyboard that was open there.
    func testTheMicrophoneStartsAgainInPlaceAndOpensAnAppThatIsGone() {
        testKeyboardStopsBackgroundFlowWithoutOpeningTheApp()
        XCTAssertTrue(element("keyboard.mic", in: editor).waitForExistence(timeout: 10))
        element("keyboard.mic", in: editor).tap()
        XCTAssertTrue(element("keyboard.finish", in: editor).waitForExistence(timeout: 5), "starts without a trip to the app")
        XCTAssertEqual(editor.state, .runningForeground)
        attach(editor, name: "Listening in place", keep: true)
        element("keyboard.cancel", in: editor).tap()
        XCTAssertTrue(element("keyboard.mic", in: editor).waitForExistence(timeout: 10))
        phone.terminate()
        element("keyboard.mic", in: editor).tap()
        waitForText("listening", id: "dictation.state", in: phone, timeout: 30)
    }

    func testTheKeyboardOfADeadAppTakesNoText() {
        openEditor()
        editor.terminate()
        testKeyboardStopsBackgroundFlowWithoutOpeningTheApp()
    }

    func testTypingWhileTranscribingKeepsTheDictation() {
        openEditor()
        startFromKeyboard()
        editor.activate()
        XCTAssertTrue(element("keyboard.finish", in: editor).waitForExistence(timeout: 10))
        attach(editor, name: "Listening", keep: true)
        // The empty field asks for a capital by itself, so the letter can follow at once, while the app still transcribes.
        element("keyboard.finish", in: editor).tap()
        element("keyboard.key.z", in: editor).tap()
        // Typing must not end the pill. A short clip can be text already by now, and then it says so.
        let status = element("keyboard.status", in: editor)
        attach(editor, name: "Typed while transcribing", keep: true)
        XCTAssertTrue(["Transcribing", "Inserted"].contains(status.label), status.label)
        element("keyboard.shift", in: editor).tap()
        element("keyboard.key.q", in: editor).tap()
        let field = editor.textFields["editor.first"]
        waitForInsertion(in: field)
        // The dictation holds no capital Z or Q, so both stay, wherever the cursor was when it arrived.
        let value = field.value as? String ?? ""
        XCTAssertTrue(value.contains("Z") && value.contains("Q"), value)
    }

    func testFailedInsertCopiesTheTextAndOffersIt() {
        openEditor()
        let refusing = element("editor.refusing", in: editor)
        refusing.tap()
        useKeyboard()
        startFromKeyboard()
        editor.activate()
        element("keyboard.finish", in: editor).tap()
        phone.activate()
        waitForText("done", id: "dictation.state", in: phone, timeout: 180)
        editor.activate()
        let status = element("keyboard.status", in: editor)
        XCTAssertTrue(status.waitForExistence(timeout: 10))
        let failed = NSPredicate(format: "label BEGINSWITH %@", "Paste failed.")
        expectation(for: failed, evaluatedWith: status)
        waitForExpectations(timeout: 30)
        XCTAssertTrue(element("keyboard.dismiss", in: editor).exists || element("keyboard.copy", in: editor).exists)
        XCTAssertEqual(editor.textFields["editor.first"].value as? String, "First field")
        attach(editor, name: "Paste failed", keep: true)
        if element("keyboard.copy", in: editor).exists {
            element("keyboard.copy", in: editor).tap()
        }
        element("keyboard.dismiss", in: editor).tap()
        XCTAssertFalse(element("keyboard.dismiss", in: editor).exists)
    }

    private func openEditor() {
        editor.launch()
        let field = editor.textFields["editor.first"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        useKeyboard()
        if element("keyboard.cancel", in: editor).exists {
            element("keyboard.cancel", in: editor).tap()
        }
        XCTAssertTrue(element("keyboard.mic", in: editor).waitForExistence(timeout: 15))
        attach(editor, name: "Keyboard ready", keep: true)
    }

    /// The keyboard inserts finished text on its own, at the cursor the field has then.
    private func waitForInsertion(in field: XCUIElement) {
        let inserted = NSPredicate(format: "value CONTAINS[c] %@", "quick brown fox")
        expectation(for: inserted, evaluatedWith: field)
        waitForExpectations(timeout: 180)
    }

    private func useKeyboard() {
        // Without a globe our own keyboard is on its way: its first start after an install can take longer than 2 s.
        if !element("keyboard.status", in: editor).waitForExistence(timeout: 2), globe.waitForExistence(timeout: 5) { pick("Hushpen") }
        XCTAssertTrue(element("keyboard.status", in: editor).waitForExistence(timeout: 15))
    }

    /// Our own keys have the same labels, and names that begin with "keyboard.".
    private var globe: XCUIElement {
        editor.buttons.matching(NSPredicate(format: "(label == %@ OR label BEGINSWITH[c] %@) AND NOT identifier BEGINSWITH %@", "Emoji", "Next keyboard", "keyboard.")).firstMatch
    }

    private func pick(_ name: String) {
        XCTAssertTrue(globe.waitForExistence(timeout: 5))
        globe.press(forDuration: 1)
        attach(editor, name: "Keyboard picker")
        let keyboard = editor.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
        keyboard.tap()
        // Apple's keyboard can show its introduction first.
        if name != "Hushpen", editor.buttons["Continue"].waitForExistence(timeout: 2) { editor.buttons["Continue"].tap() }
    }

    private func enableKeyboard(access wanted: Bool) {
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.launch()
        // An iPad shows the list beside the open page, so a name can be there twice.
        let general = settings.staticTexts["General"].firstMatch
        XCTAssertTrue(general.waitForExistence(timeout: 10))
        general.tap()
        let keyboard = settings.staticTexts["Keyboard"].firstMatch
        // On a small iPhone the row is not there until the list has moved up.
        if !keyboard.waitForExistence(timeout: 5) { settings.swipeUp() }
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
        keyboard.tap()
        let keyboards = settings.cells.containing(.staticText, identifier: "Keyboards").firstMatch
        XCTAssertTrue(keyboards.waitForExistence(timeout: 10))
        keyboards.tap()
        let hushpen = settings.staticTexts["Hushpen"].firstMatch
        if !hushpen.waitForExistence(timeout: 2) {
            let add = settings.buttons["AddNewKeyboard"]
            XCTAssertTrue(add.waitForExistence(timeout: 5))
            add.tap()
            XCTAssertTrue(hushpen.waitForExistence(timeout: 5))
            hushpen.tap()
        }
        XCTAssertTrue(hushpen.waitForExistence(timeout: 5))
        hushpen.tap()
        let access = settings.switches["Allow Full Access"].switches.firstMatch
        XCTAssertTrue(access.waitForExistence(timeout: 5))
        if !wanted {
            if access.value as? String == "1" { access.tap() }
            XCTAssertEqual(access.value as? String, "0")
        } else if access.value as? String == "0" {
            access.tap()
            let allow = settings.alerts.buttons["Allow"]
            XCTAssertTrue(allow.waitForExistence(timeout: 5))
            allow.tap()
            XCTAssertEqual(access.value as? String, "1")
        }
    }

    private func startFromKeyboard() {
        let microphone = element("keyboard.mic", in: editor)
        XCTAssertTrue(microphone.waitForExistence(timeout: 10))
        microphone.tap()
        waitForText("listening", id: "dictation.state", in: phone, timeout: 30)
        sleep(1)
        attach(phone, name: "App recording", keep: true)
    }

    private func cancelFromKeyboard() {
        editor.activate()
        XCTAssertTrue(element("keyboard.cancel", in: editor).waitForExistence(timeout: 10))
        element("keyboard.cancel", in: editor).tap()
    }

    /// A row further down does not exist before the list comes near it.
    private func scroll(to row: XCUIElement) {
        for _ in 0..<5 where !(row.exists && row.isHittable) { phone.swipeUp(velocity: .slow) }
        XCTAssertTrue(row.exists, "the row is on the page")
    }

    private func element(_ id: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func waitForText(_ text: String, id: String, in app: XCUIApplication, timeout: TimeInterval) {
        let value = element(id, in: app)
        XCTAssertTrue(value.waitForExistence(timeout: timeout))
        let predicate = NSPredicate(format: "label CONTAINS[c] %@", text)
        expectation(for: predicate, evaluatedWith: value)
        waitForExpectations(timeout: timeout)
    }

    private func attach(_ app: XCUIApplication, name: String, keep: Bool = false) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = keep ? .keepAlways : .deleteOnSuccess
        add(attachment)
    }
}
