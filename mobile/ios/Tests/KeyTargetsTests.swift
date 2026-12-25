import CoreGraphics
import XCTest
@testable import Hushpen

/// The area of a key grows toward the letters that can follow. The middle of a key always types that key.
@MainActor
final class KeyTargetsTests: XCTestCase {
    private let caps = KeyboardLayout.caps(.of(width: 402, landscape: false, pad: false), width: 402)
    private let onlyG = ["g": 1.0]

    private func cap(_ letter: String) -> KeyCap { caps.first { $0.key == .character(letter) }! }

    /// 1 pt inside F, beside G.
    private var edge: CGPoint { CGPoint(x: cap("f").cell.maxX - 1, y: cap("f").face.midY) }

    func testAnUnlikelyLetterGivesItsEdgeToALikelyOne() {
        XCTAssertEqual(KeyTargets.resolve(edge, hit: cap("f"), caps: caps, next: onlyG).id, "keyboard.key.g")
        XCTAssertEqual(KeyTargets.resolve(edge, hit: cap("f"), caps: caps, next: ["f": 0.1, "g": 0.9]).id, "keyboard.key.f", "a letter that can follow stays")
        XCTAssertEqual(KeyTargets.resolve(edge, hit: cap("f"), caps: caps, next: [:]).id, "keyboard.key.f")
    }

    func testTheMiddleOfEveryKeyAlwaysWins() {
        for hit in caps where hit.key.character != nil {
            for other in caps {
                guard let letter = other.key.character, letter != hit.key.character else { continue }
                for x in stride(from: -0.21, through: 0.21, by: 0.07) {
                    for y in stride(from: -0.24, through: 0.24, by: 0.08) {
                        let point = CGPoint(x: hit.face.midX + x * hit.face.width, y: hit.face.midY + y * hit.cell.height)
                        XCTAssertEqual(KeyTargets.resolve(point, hit: hit, caps: caps, next: [letter: 1]).id, hit.id)
                    }
                }
            }
        }
    }

    func testAFingerInsideARowStaysInIt() {
        let point = CGPoint(x: cap("f").face.minX + 1, y: cap("f").face.minY + 1)
        XCTAssertEqual(KeyTargets.resolve(point, hit: cap("f"), caps: caps, next: ["r": 1]).id, "keyboard.key.f")
    }

    func testEveryPointOfEveryBoardHasOneKey() {
        var random = SystemRandomNumberGenerator()
        for (width, landscape, pad) in [(CGFloat(402), false, false), (440, false, false), (844, true, false), (834, false, true), (1194, true, true), (1376, true, true)] {
            let metrics = KeyMetrics.of(width: width, landscape: landscape, pad: pad)
            let tracker = KeyTracker()
            tracker.caps = KeyboardLayout.caps(metrics, width: width)
            for _ in 0..<5_000 {
                let point = CGPoint(x: .random(in: 0...width, using: &random), y: .random(in: 0...metrics.keysHeight, using: &random))
                XCTAssertNotNil(tracker.nearest(to: point))
                XCTAssertEqual(tracker.nearest(to: point), tracker.nearest(to: point))
            }
        }
    }

    func testTheNextLettersComeFromTheWordsThatStartAlike() {
        let next = KeyTargets.next(after: "Testin", common: ["the"], known: ["testing", "testings"])
        XCTAssertEqual(next, ["g": 1])
        let of = KeyTargets.next(after: "of", common: ["of", "office", "often"], known: ["off", "offer", "oft"])
        XCTAssertEqual(of.values.reduce(0, +), 1, accuracy: 0.0001)
        XCTAssertGreaterThan(of["f", default: 0], KeyTargets.plausible)
        XCTAssertEqual(KeyTargets.next(after: "zzq", common: ["the"], known: []), [:])
    }

    func testTheTrackerTypesTheKeyThatWasMeantAndForgetsTheGuess() {
        let tracker = KeyTracker()
        tracker.caps = caps
        var typed: [KeyEvent] = []
        tracker.onEvent = { if case .press = $0 { typed.append($0) } }
        tracker.next = onlyG
        tracker.down(1, at: edge)
        tracker.up(1, at: CGPoint(x: edge.x - 1, y: edge.y + 1))
        tracker.down(1, at: edge)
        tracker.up(1, at: edge)
        XCTAssertEqual(typed, [.press(.character("g")), .press(.character("f"))])
    }

    func testTheCursorStepsOverWholeSigns() {
        XCTAssertEqual(TypingRules.offset(-1, through: "Hi 👨‍👩‍👧"), -8)
        XCTAssertEqual(TypingRules.offset(2, through: "🇩🇪é"), 5)
        XCTAssertEqual(TypingRules.offset(-3, through: "ab"), -3)
        XCTAssertEqual(TypingRules.offset(1, through: nil), 1)
    }
}
