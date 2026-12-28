import XCTest
@testable import Hushpen

/// The orders of events are the ones measured on an iPhone 13 Pro with iOS 27.3.
final class StripSignsTests: XCTestCase {
    private let phone = KeyMetrics.of(width: 390, landscape: false, pad: false)

    private func strip(_ signs: StripSigns) -> Bool {
        phone.hasStrip(openedAt: signs.openedAt ?? phone.keysHeight, loaded: signs.loaded)
    }

    /// The Google app opens its search field by itself when it comes back. Its keyboard was closed, so there is no strip.
    func testAFieldThatOpensByItselfOnTheWayBackHasNoStrip() {
        var signs = StripSigns()
        signs.appCameToFront(paused: false)
        signs.opened(at: phone.height, switched: false)
        XCTAssertFalse(strip(signs))
    }

    func testAKeyboardThatWasLeftOpenComesBackUnderTheStrip() {
        var signs = StripSigns()
        signs.opened(at: phone.height, switched: false)
        XCTAssertFalse(strip(signs), "not known before the app is in front")
        signs.appCameToFront(paused: false)
        XCTAssertTrue(strip(signs))
    }

    /// Control Center or a call covers the app for a moment.
    func testAPauseWithTheKeyboardOpenAddsNoStrip() {
        var signs = StripSigns()
        signs.opened(at: phone.height, switched: false)
        signs.appCameToFront(paused: true)
        XCTAssertFalse(strip(signs))
    }

    func testAnotherKeyboardLeavesTheStrip() {
        var signs = StripSigns()
        signs.opened(at: phone.height, switched: true)
        XCTAssertTrue(strip(signs))
    }
}
