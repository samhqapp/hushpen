import XCTest
@testable import Hushpen

/// The return key of a field that wants text first, such as a search.
final class FieldTextTests: XCTestCase {
    private let search = UUID()

    func testAFieldThatTellsItsTextDecidesItself() {
        var text = FieldText()
        text.heard(hasText: false, in: search)
        XCTAssertFalse(text.hasText(told: false))
        XCTAssertTrue(text.hasText(told: true))
        text.edited(added: 5, removed: 0, in: search)
        text.heard(hasText: true, in: search)
        // The app sent the text and emptied the field.
        text.heard(hasText: false, in: search)
        XCTAssertFalse(text.hasText(told: false))
    }

    func testWhatTheKeyboardTypedCountsInAFieldThatTellsNothing() {
        var text = FieldText()
        text.heard(hasText: false, in: search)
        text.edited(added: 2, removed: 0, in: search)
        text.heard(hasText: false, in: search)
        XCTAssertTrue(text.hasText(told: false), "the return key stays gray although the field has text")
        text.edited(added: 0, removed: 1, in: search)
        XCTAssertTrue(text.hasText(told: false))
        text.edited(added: 0, removed: 1, in: search)
        XCTAssertFalse(text.hasText(told: false))
        // Delete in an empty field must not count against the next letter.
        text.edited(added: 0, removed: 1, in: search)
        text.edited(added: 1, removed: 0, in: search)
        XCTAssertTrue(text.hasText(told: false))
    }

    func testAnotherFieldStartsEmptyAndANamelessMomentDoesNot() {
        var text = FieldText()
        text.edited(added: 4, removed: 0, in: search)
        text.heard(hasText: false, in: nil)
        XCTAssertTrue(text.hasText(told: false))
        text.heard(hasText: false, in: UUID())
        XCTAssertFalse(text.hasText(told: false))
    }
}
