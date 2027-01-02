import Foundation
import XCTest
@testable import Hushpen

final class TypingTests: XCTestCase {
    func testCapitalsFollowTheField() {
        for (text, capital) in [("", true), ("Hi. ", true), ("Hi.", false), ("Hi ", false), ("Really?) ", true), ("one\n", true), ("wow!\u{201D} ", true), ("3.5 ", false)] {
            XCTAssertEqual(TypingRules.capital(before: text, .sentences), capital, text.debugDescription)
        }
        XCTAssertTrue(TypingRules.capital(before: nil, .sentences))
        XCTAssertTrue(TypingRules.capital(before: "Jane ", .words))
        XCTAssertFalse(TypingRules.capital(before: "Jane", .words))
        XCTAssertTrue(TypingRules.capital(before: "x", .all))
        XCTAssertFalse(TypingRules.capital(before: "", .none))
    }

    func testShiftTapsOnceTwiceAndLocks() {
        var shift = ShiftKey()
        shift.tap(at: 10)
        XCTAssertEqual(shift.state, .once)
        shift.typed()
        XCTAssertEqual(shift.state, .off)
        shift.tap(at: 20)
        shift.tap(at: 20.2)
        XCTAssertEqual(shift.state, .locked)
        shift.typed()
        shift.follow(capital: false)
        XCTAssertEqual(shift.state, .locked, "the lock belongs to the user")
        shift.tap(at: 30)
        XCTAssertEqual(shift.state, .off)
        shift.follow(capital: true)
        shift.tap(at: 40)
        XCTAssertEqual(shift.state, .off, "a tap takes the automatic capital away")
    }

    func testTwoSpacesEndASentenceOnlyAfterAWord() {
        XCTAssertTrue(TypingRules.endsSentence(before: "Hello "))
        XCTAssertTrue(TypingRules.endsSentence(before: "(yes) "))
        for text in ["Hello. ", "Hello  ", "Hello", " ", "", "Hi, "] { XCTAssertFalse(TypingRules.endsSentence(before: text), text.debugDescription) }
    }

    func testSignsGoBackToTheLetters() {
        XCTAssertTrue(TypingRules.returnsToLetters(typed: "'", signTyped: true))
        XCTAssertTrue(TypingRules.returnsToLetters(typed: " ", signTyped: true))
        XCTAssertFalse(TypingRules.returnsToLetters(typed: " ", signTyped: false))
        XCTAssertFalse(TypingRules.returnsToLetters(typed: "7", signTyped: true))
    }

    func testAHeldDeleteTakesOneWord() {
        for (text, count) in [("one two", 3), ("one two ", 4), ("don't", 5), ("wait...", 3), ("", 1), ("   ", 3)] {
            XCTAssertEqual(TypingRules.wordLength(before: text), count, text.debugDescription)
        }
    }

    // MARK: Words

    @MainActor private struct Words: WordSource {
        var usesEnglish = true
        var known: Set<String> = ["the", "hello", "well", "were", "form", "from"]
        var guessed = ["teh": ["the", "tech"], "helo": ["hello", "help"], "zzgh": ["laugh"], "hel": ["hey", "help"]]
        func isWord(_ word: String) -> Bool { known.contains(word.lowercased()) }
        func guesses(for word: String) -> [String] { guessed[word] ?? [] }
        func completions(of word: String) -> [String] { known.filter { $0.hasPrefix(word) && $0 != word }.sorted() }
        func replacement(for word: String) -> String? { word.lowercased() == "omw" ? "On my way!" : nil }
    }

    @MainActor func testOneSlipIsCorrectedAndKeepsItsCapital() {
        let other = Words(usesEnglish: false, known: ["bonjour"], guessed: [:])
        XCTAssertNil(WordSuggestions.make(for: "dont", corrects: true, from: other).correction)
        XCTAssertFalse(WordSuggestions.make(for: "th", corrects: true, from: other).options.contains("the"))
        func fix(_ word: String) -> String? { WordSuggestions.make(for: word, corrects: true, from: Words()).correction }
        XCTAssertEqual(fix("teh"), "the")
        XCTAssertEqual(fix("Helo"), "Hello")
        XCTAssertEqual(fix("Hel"), "Help", "the start of an everyday word does not turn into another word")
        XCTAssertEqual(fix("dont"), "don't")
        XCTAssertEqual(fix("i"), "I")
        XCTAssertEqual(fix("omw"), "On my way!")
        XCTAssertNil(fix("zzgh"), "a guess that is far away waits in the bar")
        for word in ["well", "were", "form", "iPhoen", "I", "I'm"] { XCTAssertNil(fix(word), word) }
        XCTAssertNil(WordSuggestions.make(for: "teh", corrects: false, from: Words()).correction)
    }

    @MainActor func testTheBarOffersThreeWordsWithTheTypedOneAmongThem() {
        let words = WordSuggestions.make(for: "teh", corrects: true, from: Words())
        XCTAssertEqual(words.options.prefix(2), ["the", "teh"])
        let th = WordSuggestions.make(for: "Th", corrects: true, from: Words())
        XCTAssertEqual(th.options, ["Th", "The", "That"], "everyday words come first")
        XCTAssertEqual(WordSuggestions.make(for: "", corrects: true, from: Words()), .none)
    }

    func testASlipIsOneFinger() {
        for (from, to) in [("teh", "the"), ("helo", "hello"), ("helllo", "hello"), ("hrllo", "hello")] { XCTAssertTrue(WordSuggestions.slip(from: from, to: to), from) }
        for (from, to) in [("hello", "hello"), ("hxlxo", "hello"), ("he", "hello")] { XCTAssertFalse(WordSuggestions.slip(from: from, to: to), from) }
    }

    // MARK: Emoji

    func testTheEmojiListReadsAndSearches() throws {
        let file = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "emoji", withExtension: "txt"))
        let text = try String(contentsOf: file, encoding: .utf8)
        let sections = EmojiBook.parse(text)
        XCTAssertEqual(sections.map(\.title), ["Smileys & People", "Animals & Nature", "Food & Drink", "Activity", "Travel & Places", "Objects", "Symbols", "Flags"])
        XCTAssertGreaterThan(sections.flatMap(\.emoji).count, 1_800)
        // iOS 27 knows all but a few of the newest signs. The couples are drawn from two halves and must stay.
        XCTAssertLessThan(sections.flatMap(\.emoji).filter { !EmojiBook.draws($0.text) }.count, 40)
        for text in ["😀", "👩‍❤️‍👨", "👨‍👩‍👧", "🇨🇦", "1️⃣", "❤️"] { XCTAssertTrue(EmojiBook.draws(text), text) }
        for text in ["\u{1FAFF}", "😀😀", "a"] { XCTAssertFalse(EmojiBook.draws(text), text) }
        XCTAssertEqual(EmojiBook.search(sections, "pizza").first?.text, "🍕")
        XCTAssertTrue(EmojiBook.search(sections, "Thumbs up").first?.text.hasPrefix("👍") == true)
        XCTAssertEqual(EmojiBook.search(sections, "  ").count, 0)
        let thumb = try XCTUnwrap(sections.flatMap(\.emoji).first { $0.text.hasPrefix("👍") })
        XCTAssertEqual(thumb.variants.count, 6)
        XCTAssertEqual(EmojiBook.adding("b", to: ["a", "b"]), ["b", "a"])
    }

    // MARK: Voice pill

    func testTheVoicePillAlwaysHasALook() {
        let now = Date()
        func look(_ model: SpeechStatus.Model?, age: TimeInterval = 1, access: Bool = true, linked: Bool = true) -> VoicePillLook {
            .resting(access: access, linked: linked, speech: model.map { SpeechStatus(model: $0, since: now.addingTimeInterval(-age)) }, now: now)
        }
        XCTAssertEqual(look(nil), .waiting)
        XCTAssertEqual(look(.idle), .waiting)
        XCTAssertEqual(look(.loading), .loading)
        XCTAssertEqual(look(.ready), .ready)
        XCTAssertEqual(look(.ready, age: SpeechStatus.lifetime), .waiting)
        XCTAssertEqual(look(.ready, age: -1), .waiting)
        XCTAssertEqual(look(.loading, age: SpeechStatus.longestLoad + 1), .waiting)
        XCTAssertEqual(look(.missing), .waiting)
        XCTAssertEqual(look(.ready, access: false), .waiting)
        XCTAssertEqual(look(.ready, linked: false), .waiting)
        let until = now.addingTimeInterval(60)
        for model in [SpeechStatus.Model.idle, .loading, .ready, .idle] {
            let status = SpeechStatus(model: model, since: now, readyUntil: until)
            XCTAssertTrue(status.startsInPlace(now: now))
            XCTAssertEqual(VoicePillLook.resting(access: true, linked: true, speech: status, now: now) == .ready, model == .ready)
        }
    }

    func testTheMicrophoneStaysReadyForFiveMinutesUnlessAPersonChose() throws {
        let defaults = try XCTUnwrap(UserDefaults(suiteName: "ready-test"))
        defer { defaults.removePersistentDomain(forName: "ready-test") }
        XCTAssertEqual(KeyboardSetting.readyMinutes(defaults), 5)
        defaults.set(0, forKey: KeyboardSetting.readyMinutesKey)
        XCTAssertEqual(KeyboardSetting.readyMinutes(defaults), 0, "off stays off")
        XCTAssertTrue(KeyboardSetting.readyChoices.contains(KeyboardSetting.readyDefault))
        // The times offered before stay, so nobody's choice is lost.
        XCTAssertTrue(Set([0, 5, 15, 60]).isSubset(of: KeyboardSetting.readyChoices))
        XCTAssertEqual(KeyboardSetting.readyChoices.map(KeyboardSetting.readyName), ["Off", "5 min", "10 min", "15 min", "30 min", "45 min", "1 hour"])
    }

    func testTheVoicePictureIsLiquidUnlessAPersonChoseAnother() throws {
        let defaults = try XCTUnwrap(UserDefaults(suiteName: "picture-test"))
        defer { defaults.removePersistentDomain(forName: "picture-test") }
        XCTAssertEqual(KeyboardSetting.voicePicture(defaults), .liquid)
        for picture in VoicePicture.allCases {
            defaults.set(picture.rawValue, forKey: KeyboardSetting.voicePictureKey)
            XCTAssertEqual(KeyboardSetting.voicePicture(defaults), picture)
        }
        defaults.set("row", forKey: KeyboardSetting.voicePictureKey)
        XCTAssertEqual(KeyboardSetting.voicePicture(defaults), .top, "the old whole row")
        defaults.set("fireworks", forKey: KeyboardSetting.voicePictureKey)
        XCTAssertEqual(KeyboardSetting.voicePicture(defaults), .liquid)
        XCTAssertEqual(VoicePicture.allCases, [.liquid, .top, .middle, .pulse, .bars], "the order of the setting")
    }

    func testTheVoicePicturesFollowTheVoiceAndCalmDown() {
        var motion = VoiceMotion()
        for _ in 0..<6 { motion.advance(by: 1 / 60, loud: 1) }
        XCTAssertGreaterThan(motion.level, 0.9, "speech shows at once")
        let time = motion.time
        motion.advance(by: 600, loud: 1)
        XCTAssertEqual(motion.time, time + 0.1, accuracy: 0.01, "a closed keyboard goes on from where it was")
        for _ in 0..<60 { motion.advance(by: 1 / 60, loud: 0) }
        XCTAssertLessThan(motion.level, 0.05)
        XCTAssertEqual(motion.before(500), 0)
        let voice = (0...1200).map { VoiceMotion.madeUpVoice(CGFloat($0) / 60) }
        XCTAssertTrue(voice.allSatisfy { (0...1).contains($0) })
        XCTAssertGreaterThan(voice.max() ?? 0, 0.8)
    }

    func testTheWaveformHoldsWhatWasMeasured() {
        var trace = LevelTrace(count: 12)
        _ = trace.advance(to: 100, level: 0)
        XCTAssertEqual(trace.values, Array(repeating: 0, count: 12))
        for step in 1...30 { _ = trace.advance(to: 100 + Double(step) / 60, level: 1) }
        XCTAssertGreaterThan(trace.values.last!, 0.95, "speech shows at once")
        XCTAssertEqual(trace.values.first, 0, "the bars from before are still there")
        for step in 1...60 { _ = trace.advance(to: 100.5 + Double(step) / 60, level: 0) }
        XCTAssertLessThan(trace.values.last!, 0.05)
        _ = trace.advance(to: 5_000, level: 0)
        XCTAssertEqual(trace.values.count, 12)
    }

    func testADictationStartsInPlaceOnlyWhileTheMicrophoneIsHeld() throws {
        let now = Date()
        var status = SpeechStatus(model: .ready, since: now, readyUntil: now.addingTimeInterval(60))
        XCTAssertTrue(status.startsInPlace(now: now))
        XCTAssertFalse(status.startsInPlace(now: now.addingTimeInterval(61)))
        status.model = .missing
        XCTAssertFalse(status.startsInPlace(now: now))
        let defaults = try XCTUnwrap(UserDefaults(suiteName: "speech-status-test"))
        defer { defaults.removePersistentDomain(forName: "speech-status-test") }
        XCTAssertNil(SpeechStatus.read(defaults))
        status.write(defaults)
        XCTAssertEqual(SpeechStatus.read(defaults), status)
    }
}
