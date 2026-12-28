import CoreGraphics
import Foundation
import Observation

/// The delete key of Apple's keyboard: a pause, then letters, then whole words.
enum BackspaceRepeat {
    static let startDelay: TimeInterval = 0.5
    /// After this many repeats a held delete key takes words.
    static let letters = 20

    static func interval(afterRepeats count: Int) -> TimeInterval { count < letters ? 0.1 : 0.18 }
}

/// What the fingers did. The keyboard turns it into text.
enum KeyEvent: Equatable, Sendable {
    /// A finger landed: time for the click and the tap of the motor.
    case down(KeyID)
    case press(KeyID)
    /// An exact sign from the accents or from an iPad key that was pulled down. Shift no longer changes it.
    case text(String)
    case deleteWord
    /// Shift or 123 was held, or slid from, while other keys typed. It goes back now.
    case released(KeyID)
    case accents
    case trackpad(Bool)
    case move(Int)
}

/// Follows each finger on the keys, as Apple's keyboard does. A letter shows at touch-down and types at touch-up, or
/// as soon as the next key goes down, so fast typing keeps its order.
@MainActor
@Observable
final class KeyTracker {
    struct Press: Equatable {
        let origin: KeyCap
        var current: KeyCap
        /// Where the finger landed. A pull and a hold are measured from here.
        var start: CGPoint
        let startedAt: TimeInterval
        var popup: AccentPopup?
        var choice = 0
        /// How far an iPad key is pulled down: 1 types its gray sign.
        var pull: CGFloat = 0
        /// Its text is out already, because the next key came down before this finger went up.
        var spent = false
        /// Other keys typed while this shift or 123 was down.
        var chorded = false
    }

    /// The finger travel on the held space bar that moves the cursor by one letter.
    static let cursorStep: CGFloat = 7.5
    static let spaceDelay: TimeInterval = 0.135
    private static let lineStep: CGFloat = 26
    /// The travel that turns an iPad key into its gray sign.
    static let pullLength: CGFloat = 44
    private static let slop: CGFloat = 6
    /// How far out of its key, in shares of the key, a finger must go before the letter changes. A fast finger rolls
    /// a few points while it types, and must not take the letter beside it.
    static let hold: CGFloat = 0.4

    private(set) var presses: [Int: Press] = [:]
    /// The finger that moves the cursor. The keys lose their letters meanwhile.
    private(set) var trackpad: Int?

    /// Every key on the board, set by the keyboard view as it lays out.
    @ObservationIgnored var caps: [KeyCap] = []
    /// Where an accent popup may go: the keys and the bar over them.
    @ObservationIgnored var board = CGRect.zero
    @ObservationIgnored var onEvent: (KeyEvent) -> Void = { _ in }
    /// The accents of a key with the shift of this moment.
    @ObservationIgnored var choices: (KeyID) -> [String] = { _ in [] }
    /// What a key types with the shift of this moment, to find it among its accents.
    @ObservationIgnored var shown: (KeyID) -> String? = { $0.character }
    /// How likely each letter comes next. It belongs to the text of this moment, so every typed key empties it.
    @ObservationIgnored var next: [String: Double] = [:]
    @ObservationIgnored var holdDelay: TimeInterval = 0.4
    @ObservationIgnored private var timers: [Int: Task<Void, Never>] = [:]
    @ObservationIgnored private var lastPoint = CGPoint.zero
    @ObservationIgnored private var lastTime: TimeInterval = 0
    @ObservationIgnored private var remainder = CGPoint.zero
    @ObservationIgnored var lineStride = 36

    /// The keys that look pressed. One whose letter is out already looks up again.
    var pressed: Set<String> { Set(presses.values.filter { !$0.spent }.map(\.current.id)) }

    /// The globe takes its own touches.
    func cap(at point: CGPoint) -> KeyCap? { caps.first { $0.cell.contains(point) && Self.follows($0.key) } }

    /// A finger can land between or beside the keys, so the key it means is the closest one.
    func nearest(to point: CGPoint) -> KeyCap? {
        cap(at: point) ?? caps.filter { Self.follows($0.key) }.min { distance(from: point, to: $0.cell) < distance(from: point, to: $1.cell) }
    }

    private static func follows(_ key: KeyID) -> Bool { key != .globe }

    func down(_ touch: Int, at point: CGPoint, time: TimeInterval = ProcessInfo.processInfo.systemUptime) {
        // If the hold timer is late, don't flush an already-held space as a typed key.
        if trackpad == nil, let space = presses.first(where: {
            $0.value.origin.key == .space && !$0.value.spent && time >= $0.value.startedAt + Self.spaceDelay
        }) {
            held(space.key)
        }
        guard trackpad == nil, presses[touch] == nil, let hit = nearest(to: point) else { return }
        // The click and the tap of the motor come first: the letter before this one takes time to type.
        onEvent(.down(hit.key))
        flush()
        let cap = KeyTargets.resolve(point, hit: hit, caps: caps, next: next)
        presses[touch] = Press(origin: cap, current: cap, start: point, startedAt: time)
        if cap.key == .space {
            lastPoint = point
            lastTime = time
            remainder = .zero
        }
        if cap.key.actsAtOnce {
            if cap.key == .backspace { next = [:] }
            onEvent(.press(cap.key))
            if cap.key == .backspace { repeatDelete(touch) }
        } else {
            for other in presses.keys where presses[other]?.origin.key.actsAtOnce == true { presses[other]?.chorded = true }
            waitForHold(touch)
        }
    }

    func move(_ touch: Int, to point: CGPoint, time: TimeInterval = ProcessInfo.processInfo.systemUptime) {
        guard var press = presses[touch], !press.spent else { return }
        if press.origin.key == .space {
            if trackpad == nil {
                let heldLongEnough = time >= press.startedAt + Self.spaceDelay
                let dragged = abs(point.x - press.start.x) >= 7 || abs(point.y - press.start.y) >= Self.lineStep / 2
                guard heldLongEnough || dragged else { return }
                held(touch)
            }
            if trackpad == touch { scrub(to: point, time: time) }
            return
        }
        if let popup = press.popup {
            let choice = popup.index(at: point)
            guard choice != press.choice else { return }
            press.choice = choice
            presses[touch] = press
            return
        }
        if press.current.sign != nil, press.current == press.origin {
            let down = point.y - press.start.y, across = abs(point.x - press.start.x)
            if press.pull > 0 || (down > Self.slop && down > across) {
                let pull = min(max(down / Self.pullLength, 0.001), 1)
                guard pull != press.pull else { return }
                stop(touch)
                press.pull = pull
                presses[touch] = press
                return
            }
        }
        // `KeyTargets` took the key beside the finger. A finger that rests keeps it, and one that slides chooses anew.
        if press.current == press.origin, !press.origin.cell.contains(press.start), hypot(point.x - press.start.x, point.y - press.start.y) < Self.slop { return }
        guard let cap = nearest(to: point), cap.id != press.current.id else { return }
        // Shift and 123 are there to slide from, so they let go at once.
        if press.current == press.origin, !press.origin.key.actsAtOnce {
            let cell = press.origin.cell, room = min(cell.width, cell.height) * Self.hold
            if cell.insetBy(dx: -room, dy: -room).contains(point) { return }
        }
        if press.origin.key == .backspace {
            // Delete never turns into another key. Off the key it only rests.
            stop(touch)
            return
        }
        press.current = cap
        presses[touch] = press
        if !cap.key.actsAtOnce { waitForHold(touch) } else { stop(touch) }
    }

    private func scrub(to point: CGPoint, time: TimeInterval) {
        let dx = point.x - lastPoint.x, dy = point.y - lastPoint.y
        let elapsed = max(time - lastTime, 1.0 / 240)
        lastPoint = point
        lastTime = time
        // Keep slow corrections at 1x and ease into 3x at 900 points per second.
        let speed = min(1, max(0, (abs(dx) / elapsed - 120) / 780))
        let gain = 1 + 2 * speed * speed * (3 - 2 * speed)
        // A reversal never pays off the previous direction's fractional step.
        if dx * remainder.x < 0 { remainder.x = 0 }
        if dy * remainder.y < 0 { remainder.y = 0 }
        remainder.x += dx * gain / Self.cursorStep
        remainder.y += dy / Self.lineStep
        let columns = Int(remainder.x), lines = Int(remainder.y)
        remainder.x -= CGFloat(columns)
        remainder.y -= CGFloat(lines)
        let steps = columns + lines * lineStride
        if steps != 0 { onEvent(.move(steps)) }
    }

    func up(_ touch: Int, at point: CGPoint, time: TimeInterval = ProcessInfo.processInfo.systemUptime) {
        move(touch, to: point, time: time)
        guard let press = presses[touch] else { return }
        let steers = trackpad == touch
        finish(touch)
        if steers { return }
        if press.origin.key.actsAtOnce, press.origin.key != .backspace {
            let slid = press.current.id != press.origin.id && press.current.key.character != nil
            if slid || press.popup != nil { type(press) }
            if slid || press.chorded { onEvent(.released(press.origin.key)) }
        } else if !press.spent {
            type(press)
        }
    }

    /// A cancelled touch (a call, a system gesture) types nothing.
    func cancel(_ touch: Int) {
        guard let press = presses[touch] else { return }
        finish(touch)
        if press.chorded { onEvent(.released(press.origin.key)) }
    }

    func cancelAll() { for touch in Array(presses.keys) { cancel(touch) } }

    /// Types what the other fingers still hold. A finger on shift, 123 or delete goes on.
    private func flush() {
        for (touch, press) in presses.sorted(by: { $0.key < $1.key }) where !press.spent && !press.origin.key.actsAtOnce {
            stop(touch)
            presses[touch]?.spent = true
            type(press)
        }
    }

    private func type(_ press: Press) {
        next = [:]
        if let popup = press.popup { return onEvent(.text(popup.items[press.choice])) }
        if press.pull > 0.5, let sign = press.current.sign { return onEvent(.text(sign)) }
        if !press.current.key.actsAtOnce { onEvent(.press(press.current.key)) }
    }

    private func finish(_ touch: Int) {
        stop(touch)
        presses[touch] = nil
        if trackpad == touch {
            trackpad = nil
            onEvent(.trackpad(false))
        }
    }

    // MARK: Timers

    /// A held letter offers its accents, and a held space bar becomes a trackpad.
    private func waitForHold(_ touch: Int) {
        stop(touch)
        guard let press = presses[touch], press.origin.key == .space || !choices(press.current.key).isEmpty else { return }
        let delay = press.origin.key == .space ? Self.spaceDelay : holdDelay
        timers[touch] = Task { [weak self] in
            try? await Task.sleep(for: .seconds(delay))
            guard !Task.isCancelled else { return }
            self?.held(touch)
        }
    }

    private func held(_ touch: Int) {
        guard var press = presses[touch], !press.spent else { return }
        if press.origin.key == .space {
            guard trackpad == nil else { return }
            stop(touch)
            trackpad = touch
            onEvent(.trackpad(true))
            return
        }
        let items = choices(press.current.key)
        let own = shown(press.current.key).flatMap(items.firstIndex(of:)) ?? 0
        guard let popup = AccentPopup(items: items, start: own, key: press.current.face, board: board) else { return }
        press.popup = popup
        press.choice = popup.start
        presses[touch] = press
        onEvent(.accents)
    }

    private func repeatDelete(_ touch: Int) {
        timers[touch] = Task { [weak self] in
            try? await Task.sleep(for: .seconds(BackspaceRepeat.startDelay))
            var count = 0
            while !Task.isCancelled {
                guard let self, self.presses[touch] != nil else { return }
                self.onEvent(.down(.backspace))
                self.onEvent(count < BackspaceRepeat.letters ? .press(.backspace) : .deleteWord)
                count += 1
                try? await Task.sleep(for: .seconds(BackspaceRepeat.interval(afterRepeats: count)))
            }
        }
    }

    private func stop(_ touch: Int) { timers.removeValue(forKey: touch)?.cancel() }

    private func distance(from point: CGPoint, to rect: CGRect) -> CGFloat {
        let dx = max(rect.minX - point.x, 0, point.x - rect.maxX)
        let dy = max(rect.minY - point.y, 0, point.y - rect.maxY)
        return hypot(dx, dy)
    }
}
