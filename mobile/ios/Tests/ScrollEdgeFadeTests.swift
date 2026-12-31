@testable import Hushpen
import SwiftUI
import XCTest

@MainActor
final class ScrollEdgeFadeTests: XCTestCase {
    /// With the keyboard open, the two insets are more than the space between them. A mask that grew to them
    /// would be moved up and leave an empty band above the keyboard.
    func testTheMaskTakesOnlyTheSizeItIsOffered() {
        let edges = ScrollEdgeFadeMask.Edges(insets: EdgeInsets(top: 168, leading: 0, bottom: 347, trailing: 0))
        let offered = CGSize(width: 440, height: 441)
        let mask = UIHostingController(rootView: ScrollEdgeFadeMask().shape(edges))
        XCTAssertEqual(mask.sizeThatFits(in: offered), offered)
    }
}
