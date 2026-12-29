import XCTest
@testable import Hushpen

final class SelectedTextTests: XCTestCase {
    /// Walks as the keyboard does. iOS shows one line before the cursor or several short ones, so both have to give the same.
    private func read(_ document: String, selected: String, excerpt: String, file: StaticString = #filePath, line: UInt = #line) -> String? {
        let one = read(document, selected: selected, excerpt: excerpt, lines: false, file: file, line: line)
        XCTAssertEqual(one, read(document, selected: selected, excerpt: excerpt, lines: true, file: file, line: line), file: file, line: line)
        return one
    }

    private func read(_ document: String, selected: String, excerpt: String, lines: Bool, file: StaticString, line: UInt) -> String? {
        let range = document.range(of: selected)!
        func context(_ index: String.Index) -> String {
            let text = document[..<index]
            if lines { return String(text.suffix(56)) }
            if text.last == "\n" { return "\n" }
            return String(text[(text.lastIndex(of: "\n").map(text.index(after:)) ?? text.startIndex)...].suffix(300))
        }
        var reading = SelectedText(excerpt: excerpt, before: context(range.lowerBound)), cursor = range.upperBound
        XCTAssertTrue(reading.ends(context(cursor)), file: file, line: line)
        while cursor > document.startIndex {
            let piece = context(cursor)
            reading.add(piece)
            cursor = document.index(cursor, offsetBy: -piece.count)
            if let whole = reading.whole(atStart: cursor == document.startIndex) { return whole }
        }
        return nil
    }

    func testTheMiddleThatIOSLeavesOutIsRead() {
        let text = "first line\n" + (1...10).map { "line number \($0)" }.joined(separator: "\n")
        XCTAssertEqual(read(text, selected: text, excerpt: "first line  line number 10"), text)
        XCTAssertEqual(read("Dear all,\n\n" + text + "\nBye", selected: text, excerpt: "first line  line number 10"), text)
        // The same lines come again.
        let twice = text + "\n" + text
        XCTAssertEqual(read(twice, selected: twice, excerpt: "first line  line number 10"), twice)
        // The line break at the end is selected, too.
        XCTAssertEqual(read(text + "\nBye", selected: text + "\n", excerpt: "first line  line number 10 "), text + "\n")
        let words = (1...400).map { "w\($0)" }.joined(separator: " ")
        XCTAssertEqual(read(words, selected: words, excerpt: String(words.prefix(250)) + String(words.suffix(248))), words)
    }

    func testAShortSelectionInTheMiddleOfALineIsReadExactly() {
        XCTAssertEqual(read("some words before one two\nthree and after", selected: "one two\nthree", excerpt: "one two\nthree"), "one two\nthree")
        XCTAssertEqual(read("the cat and the cat", selected: "cat and the cat", excerpt: "cat and the cat"), "cat and the cat")
        XCTAssertEqual(read("a 👩‍👩‍👧 é 🇮🇳 end", selected: "👩‍👩‍👧 é 🇮🇳", excerpt: "👩‍👩‍👧 é 🇮🇳"), "👩‍👩‍👧 é 🇮🇳")
    }

    func testATextThatDoesNotFitIsNotReplaced() {
        XCTAssertNil(read("quite another text", selected: "another text", excerpt: "some lines  another text"))
        XCTAssertFalse(SelectedText(excerpt: "one two", before: nil).ends("one two three"))
        XCTAssertFalse(SelectedText(excerpt: "one two", before: nil).ends(nil))
    }

    /// The excerpts are what an iPhone gave for the text.
    func testOnlyAPartOfOneLineIsTakenAsItIs() {
        XCTAssertTrue(SelectedText.isWhole("um the the numbers"))
        XCTAssertFalse(SelectedText.isWhole("first line  line number 6"))
        XCTAssertFalse(SelectedText.isWhole("one two\nthree"))
        XCTAssertFalse(SelectedText.isWhole(String(repeating: "word ", count: 60)))
        XCTAssertTrue(SelectedText.isCut("first line  line number 6"))
        XCTAssertTrue(SelectedText.isCut(String(repeating: "a", count: 498)))
        XCTAssertFalse(SelectedText.isCut("one two\n\nthree"))
        XCTAssertFalse(SelectedText.isCut("one two"))
    }

    func testWhatIsLeftOfADeletedTextIsCounted() {
        XCTAssertEqual(SelectedText.left(of: "one two", in: "keep on", after: "keep "), 2)
        XCTAssertEqual(SelectedText.left(of: "one two", in: "keep ", after: "keep "), 0)
        XCTAssertEqual(SelectedText.left(of: "one two", in: "on", after: nil), 2)
        XCTAssertEqual(SelectedText.left(of: "one\ntwo three", in: "two t", after: "keep "), 5)
        XCTAssertEqual(SelectedText.left(of: "one two", in: "other", after: "keep "), 0)
        // A text before the selection that iOS did not show stays.
        XCTAssertEqual(SelectedText.left(of: "one two", in: "keep\n", after: ""), 0)
        XCTAssertEqual(SelectedText.left(of: "नमस्ते", in: "keep नमस", after: "keep "), 3)
    }

    /// An Undo at the start of the field must still find the signs that one delete left of a letter.
    func testTheTextBeforeAnInsertionIsKnownAlsoAtTheStart() {
        XCTAssertEqual(SelectedText.before("नमस्ते", in: "नमस्ते"), "")
        XCTAssertEqual(SelectedText.before("नमस्ते", in: "keep नमस्ते"), "keep ")
        XCTAssertNil(SelectedText.before("नमस्ते", in: "keep"))
        XCTAssertEqual(SelectedText.left(of: "नमस्ते", in: "न", after: SelectedText.before("नमस्ते", in: "नमस्ते")), 1)
    }

    func testTwoReadingsOfOnePlaceAgree() {
        XCTAssertTrue(SelectedText.agree("one two three", "two three"))
        XCTAssertTrue(SelectedText.agree(nil, ""))
        XCTAssertFalse(SelectedText.agree("one", nil))
        XCTAssertFalse(SelectedText.agree("one two", "one"))
    }
}
