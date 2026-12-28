import CoreGraphics
import Foundation
import XCTest
@testable import Hushpen

/// The fingers on the real board of an iPhone and of an iPad.
@MainActor
final class KeyTouchTests: XCTestCase {
    private final class Box { var events: [KeyEvent] = [] }

    private func board(_ width: CGFloat = 402, pad: Bool = false, page: KeyPage = .letters) -> (KeyTracker, Box) {
        let box = Box()
        let tracker = KeyTracker()
        let metrics = KeyMetrics.of(width: width, landscape: false, pad: pad)
        tracker.caps = KeyboardLayout.caps(metrics, width: width, page: page)
        tracker.board = CGRect(x: 2, y: -metrics.bar, width: width - 4, height: metrics.keysHeight + metrics.bar)
        tracker.holdDelay = 0.05
        tracker.onEvent = { event in
            if case .down = event { return }
            box.events.append(event)
        }
        tracker.choices = { $0.character.map { KeyboardLayout.choices(for: $0, upper: false) } ?? [] }
        return (tracker, box)
    }

    private func center(_ key: KeyID, in tracker: KeyTracker) -> CGPoint {
        let face = tracker.caps.first { $0.key == key }!.face
        return CGPoint(x: face.midX, y: face.midY)
    }

    private func letter(_ text: String) -> KeyID { .character(text) }

    func testALetterTypesAtTouchUp() {
        let (keys, box) = board()
        keys.down(1, at: center(letter("h"), in: keys))
        XCTAssertEqual(keys.pressed, ["keyboard.key.h"])
        XCTAssertEqual(box.events, [], "a letter waits for touch-up")
        keys.up(1, at: center(letter("h"), in: keys))
        XCTAssertEqual(box.events, [.press(letter("h"))])
        XCTAssertTrue(keys.pressed.isEmpty)
    }

    func testAFingerThatSlidesTypesTheKeyUnderIt() {
        let (keys, box) = board()
        keys.down(1, at: center(letter("h"), in: keys))
        keys.move(1, to: center(letter("j"), in: keys))
        XCTAssertEqual(keys.pressed, ["keyboard.key.j"])
        keys.up(1, at: center(letter("j"), in: keys))
        XCTAssertEqual(box.events, [.press(letter("j"))])
    }

    /// A fast finger rolls over the edge of its key while it types.
    func testAFingerThatDriftsKeepsItsKey() {
        let (keys, box) = board()
        let h = keys.caps.first { $0.key == letter("h") }!
        for end in [CGPoint(x: h.cell.maxX + 10, y: h.cell.midY), CGPoint(x: h.cell.minX - 10, y: h.cell.midY), CGPoint(x: h.cell.midX, y: h.cell.maxY + 10)] {
            keys.down(1, at: CGPoint(x: h.cell.midX, y: h.cell.midY))
            keys.move(1, to: end)
            XCTAssertEqual(keys.pressed, ["keyboard.key.h"])
            keys.up(1, at: end)
        }
        XCTAssertEqual(box.events, Array(repeating: .press(letter("h")), count: 3))
    }

    func testTheNextKeyTypesTheOneBeforeSoFastTypingKeepsItsOrder() {
        let (keys, box) = board()
        keys.down(1, at: center(letter("h"), in: keys))
        keys.down(2, at: center(letter("i"), in: keys))
        XCTAssertEqual(box.events, [.press(letter("h"))])
        XCTAssertEqual(keys.pressed, ["keyboard.key.i"], "the first key looks up again")
        keys.up(2, at: center(letter("i"), in: keys))
        keys.up(1, at: center(letter("h"), in: keys))
        XCTAssertEqual(box.events, [.press(letter("h")), .press(letter("i"))], "each key types once")
    }

    func testAFingerBesideTheKeysMeansTheClosestOne() {
        let (keys, box) = board()
        keys.down(1, at: CGPoint(x: -3, y: 80))
        keys.up(1, at: CGPoint(x: -3, y: 80))
        XCTAssertEqual(box.events, [.press(letter("a"))])
    }

    func testACancelledTouchTypesNothing() {
        let (keys, box) = board()
        keys.down(1, at: center(letter("h"), in: keys))
        keys.cancel(1)
        XCTAssertEqual(box.events, [])
        XCTAssertTrue(keys.pressed.isEmpty)
    }

    func testAHeldLetterOffersItsAccentsAndTheFingerPicksOne() async throws {
        let (keys, box) = board()
        let e = center(letter("e"), in: keys)
        keys.down(1, at: e)
        try await Task.sleep(for: .seconds(0.3))
        XCTAssertEqual(box.events, [.accents])
        let popup = try XCTUnwrap(keys.presses[1]?.popup)
        XCTAssertEqual(popup.items[keys.presses[1]!.choice], "e", "the letter itself is chosen first")
        let index = try XCTUnwrap(popup.items.firstIndex(of: "é"))
        keys.up(1, at: CGPoint(x: popup.center(of: index).x, y: e.y))
        XCTAssertEqual(box.events, [.accents, .text("é")])
    }

    func testAHeldSpaceBarMovesTheCursorAndTypesNoSpace() async throws {
        let (keys, box) = board()
        let space = center(.space, in: keys)
        keys.holdDelay = 0.4
        XCTAssertTrue((0.12...0.15).contains(KeyTracker.spaceDelay))
        keys.down(1, at: space, time: 0)
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(keys.trackpad, 1)
        keys.move(1, to: CGPoint(x: space.x + KeyTracker.cursorStep * 3 + 1, y: space.y), time: 0.3)
        keys.up(1, at: CGPoint(x: space.x + KeyTracker.cursorStep + 1, y: space.y), time: 0.5)
        XCTAssertEqual(box.events, [.trackpad(true), .move(3), .move(-2), .trackpad(false)])
        XCTAssertNil(keys.trackpad)
    }

    func testSpaceReleaseUsesTouchTimeEvenWhenTheHoldTimerHasNotRun() {
        let (keys, box) = board()
        let p = center(.space, in: keys)
        keys.down(1, at: p, time: 0)
        keys.up(1, at: p, time: KeyTracker.spaceDelay)
        XCTAssertEqual(box.events, [.trackpad(true), .trackpad(false)])
        XCTAssertNil(keys.trackpad)

        keys.down(2, at: p, time: 1)
        keys.up(2, at: p, time: 1 + KeyTracker.spaceDelay - 0.001)
        XCTAssertEqual(box.events.last, .press(.space))
    }

    func testAnotherFingerDoesNotFlushAnOverdueSpaceHold() {
        let (keys, box) = board(834, pad: true)
        let p = center(.space, in: keys)
        let h = center(letter("h"), in: keys)
        keys.down(1, at: p, time: 0)
        keys.down(2, at: h, time: KeyTracker.spaceDelay)
        keys.up(2, at: h, time: 0.15)
        keys.up(1, at: p, time: 0.17)
        XCTAssertEqual(box.events, [.trackpad(true), .trackpad(false)])

        keys.down(3, at: p, time: 1)
        keys.down(4, at: h, time: 1.05)
        keys.up(3, at: p, time: 1.07)
        keys.up(4, at: h, time: 1.08)
        XCTAssertEqual(box.events.suffix(2), [.press(.space), .press(letter("h"))])
    }

    func testDragActivatesBeforeHoldAndConsumesEvenTheLastSample() {
        let (keys, box) = board()
        let p = center(.space, in: keys)
        keys.down(1, at: p, time: 0)
        keys.move(1, to: CGPoint(x: p.x + 7, y: p.y), time: 0.08)
        XCTAssertEqual(box.events, [.trackpad(true)])
        keys.down(2, at: center(letter("h"), in: keys))
        keys.up(1, at: p, time: 0.16)
        keys.up(2, at: p)
        XCTAssertEqual(box.events, [.trackpad(true), .trackpad(false)])
        keys.down(3, at: p, time: 1)
        keys.up(3, at: CGPoint(x: p.x - 30, y: p.y), time: 1.02)
        XCTAssertEqual(box.events.suffix(3), [.trackpad(true), .move(-12), .trackpad(false)])
        keys.down(4, at: p)
        keys.up(4, at: CGPoint(x: p.x + 4, y: p.y))
        XCTAssertEqual(box.events.filter { $0 == .press(.space) }.count, 1)
    }

    func testSwipeSpeedScalesTravelAndFractionalMovesReverseCleanly() {
        for (duration, steps) in [(0.4, 4), (0.06, 7), (0.02, 12)] {
            let (keys, box) = board()
            let p = center(.space, in: keys)
            keys.down(1, at: p, time: 0)
            keys.up(1, at: CGPoint(x: p.x + 30, y: p.y), time: duration)
            XCTAssertEqual(box.events, [.trackpad(true), .move(steps), .trackpad(false)])
        }
        let (keys, box) = board()
        let p = center(.space, in: keys)
        keys.down(1, at: p, time: 0)
        for i in 1...58 {
            keys.move(1, to: CGPoint(x: p.x + CGFloat(i) / 4, y: p.y), time: Double(i) / 100)
        }
        XCTAssertEqual(box.events, [.trackpad(true), .move(1)])
        keys.move(1, to: CGPoint(x: p.x + 7, y: p.y), time: 0.7)
        keys.cancel(1)
        XCTAssertEqual(box.events, [.trackpad(true), .move(1), .move(-1), .trackpad(false)])
    }

    func testVerticalTravelMovesLinesAndCancellationResetsTheNextTouch() {
        let (keys, box) = board(834, pad: true)
        let p = center(.space, in: keys)
        keys.lineStride = 65
        keys.down(1, at: p)
        keys.move(1, to: CGPoint(x: p.x, y: p.y - 30))
        keys.move(1, to: p)
        keys.cancelAll()
        keys.down(2, at: p)
        keys.up(2, at: p)
        XCTAssertEqual(box.events, [.trackpad(true), .move(-65), .move(65), .trackpad(false), .press(.space)])
    }

    func testShiftAndNumbersActAtOnceAndSlideOnToAKey() {
        let (keys, box) = board()
        keys.down(1, at: center(.shift, in: keys))
        XCTAssertEqual(box.events, [.press(.shift)])
        keys.up(1, at: center(letter("a"), in: keys))
        XCTAssertEqual(box.events, [.press(.shift), .press(letter("a")), .released(.shift)])
        box.events = []
        keys.down(1, at: center(.symbols, in: keys))
        keys.up(1, at: center(.symbols, in: keys))
        XCTAssertEqual(box.events, [.press(.symbols)], "a tap stays on the numbers")
    }

    func testAHeldShiftServesEveryLetterOfTheOtherHand() {
        let (keys, box) = board()
        keys.down(1, at: center(.shift, in: keys))
        for text in ["a", "b"] {
            keys.down(2, at: center(letter(text), in: keys))
            keys.up(2, at: center(letter(text), in: keys))
        }
        keys.up(1, at: center(.shift, in: keys))
        XCTAssertEqual(box.events, [.press(.shift), .press(letter("a")), .press(letter("b")), .released(.shift)])
    }

    func testAnIPadKeyPulledDownTypesItsSign() {
        let (keys, box) = board(834, pad: true)
        let q = center(letter("q"), in: keys)
        keys.down(1, at: q)
        keys.move(1, to: CGPoint(x: q.x, y: q.y + 12))
        XCTAssertGreaterThan(keys.presses[1]!.pull, 0)
        keys.up(1, at: CGPoint(x: q.x, y: q.y + 40))
        XCTAssertEqual(box.events, [.text("1")])
        box.events = []
        keys.down(1, at: q)
        keys.up(1, at: CGPoint(x: q.x, y: q.y + 10))
        XCTAssertEqual(box.events, [.press(letter("q"))], "a small slip stays the letter")
    }

    func testDeleteActsAtTouchDownRepeatsAndStops() async throws {
        let (keys, box) = board()
        let delete = center(.backspace, in: keys)
        keys.down(1, at: delete)
        XCTAssertEqual(box.events, [.press(.backspace)])
        try await Task.sleep(for: .seconds(BackspaceRepeat.startDelay + 0.5))
        XCTAssertGreaterThan(box.events.count, 2)
        keys.up(1, at: delete)
        let count = box.events.count
        try await Task.sleep(for: .seconds(0.4))
        XCTAssertEqual(box.events.count, count)
        XCTAssertEqual(BackspaceRepeat.interval(afterRepeats: 0), 0.1)
        XCTAssertGreaterThan(BackspaceRepeat.interval(afterRepeats: BackspaceRepeat.letters), 0.1, "words go slower than letters")
    }

    /// The keys press and release at once, as Apple's do. Only the letters fade when the space bar becomes a trackpad.
    func testKeyViewsHaveNoAnimationModifiers() throws {
        let file = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "KeysView", withExtension: "txt"))
        let source = try String(contentsOf: file, encoding: .utf8)
        let section = try XCTUnwrap(source.components(separatedBy: "// MARK: - Keys").last?.components(separatedBy: "// MARK: - Trackpad").first)
        for banned in [".animation(", "withAnimation", ".opacity(", ".scaleEffect(", ".transition(", "Animation", ".blur("] {
            XCTAssertFalse(section.contains(banned), "Keys section uses \(banned)")
        }
        XCTAssertTrue(section.contains("$0.animation = nil"), "the key area must strip inherited animations")
    }
}
