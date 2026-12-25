import SwiftUI

/// The last moments of a microphone level, one value for each slice of time, newest last.
struct LevelTrace {
    /// The time one bar stands for.
    static let slice: TimeInterval = 0.06
    /// Speech starts at once and ends slowly, so the bars do not flicker.
    private static let rise = 0.03, fall = 0.14

    private(set) var values: [Double]
    private var shown = 0.0
    private var last: TimeInterval?

    init(count: Int) { values = Array(repeating: 0, count: count) }

    /// Moves on to `time`, and returns how much of the newest slice is over, 0...1.
    mutating func advance(to time: TimeInterval, level: Double) -> Double {
        let before = last ?? time
        last = time
        shown += (level - shown) * (1 - exp(-min(max(time - before, 0), 0.1) / (level > shown ? Self.rise : Self.fall)))
        let index = (time / Self.slice).rounded(.down)
        let steps = Int(min(max(index - (before / Self.slice).rounded(.down), 0), Double(values.count)))
        if steps > 0 {
            values.removeFirst(steps)
            values += Array(repeating: shown, count: steps)
        } else if let newest = values.last { values[values.count - 1] = max(newest, shown) }
        return time / Self.slice - index
    }
}

/// The voice as bars that run from right to left, as in Voice Memos. Every bar is a loudness that was measured, and
/// silence is a row of dots. With Reduce Motion the bars only step on when a new loudness comes.
struct Waveform: View {
    /// 0...1
    let level: Double
    var bar: CGFloat = 3
    var gap: CGFloat = 2.5
    @State private var store = Store()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Changed while it draws, so SwiftUI must not watch it.
    private final class Store { var trace = LevelTrace(count: 96) }

    var body: some View {
        TimelineView(.animation(paused: reduceMotion)) { context in
            let time = (reduceMotion ? Date() : context.date).timeIntervalSinceReferenceDate
            let part = store.trace.advance(to: time, level: level)
            let values = store.trace.values
            Canvas { graphics, size in
                let pitch = bar + gap
                for back in 0..<min(values.count, Int(size.width / pitch) + 2) {
                    // The newest bar grows in at the right edge while its slice lasts.
                    let x = size.width - (CGFloat(back) + (reduceMotion ? 1 : CGFloat(part))) * pitch
                    let edge = min(max((x + bar) / (pitch * 5), 0), 1) * min(max((size.width - x) / (pitch * 2), 0), 1)
                    let height = bar + (size.height - bar) * values[values.count - 1 - back] * edge
                    let rect = CGRect(x: x, y: (size.height - height) / 2, width: bar, height: height)
                    var context = graphics
                    context.opacity = edge
                    context.fill(Path(roundedRect: rect, cornerRadius: bar / 2), with: .foreground)
                }
            }
        }
        .accessibilityHidden(true)
    }
}
