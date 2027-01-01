import SwiftUI
import UIKit

/// What moves with the voice in the keyboard while the microphone listens.
enum VoicePicture: String, CaseIterable, Sendable {
    /// `top` keeps the stored name of the picture that it replaced, which rose from the keys.
    case liquid, top = "row", middle, pulse, bars

    /// How much of the free room a picture takes at a loud voice.
    static let width: CGFloat = 0.85, height: CGFloat = 0.75

    /// Lies behind the whole bar. The others stand between the cross and the check mark.
    var behind: Bool { self == .top || self == .middle }

    /// How many times as wide as tall the picture may be. Wider, its bars would be blocks.
    var widest: CGFloat {
        switch self {
        case .pulse: 4.5
        case .bars: 10.2
        default: .infinity
        }
    }

    var title: String {
        switch self {
        case .liquid: "Liquid"
        case .top: "From the Top"
        case .middle: "Through the Middle"
        case .pulse: "Thick Pulse"
        case .bars: "Running Bars"
        }
    }
}

/// The loudness as the pictures show it. Everything is made once, so a frame makes nothing new.
struct VoiceMotion {
    /// One running bar stands for this long.
    private static let slice: CGFloat = 0.055
    private static let pulses = 9
    private static let running = 30

    private(set) var time: CGFloat = 0
    /// Speech shows at once and ends slowly.
    private(set) var level: CGFloat = 0
    /// The same a moment later, for the outer bars of the pulse.
    private(set) var late: CGFloat = 0
    /// How much of the newest slice of time is over, 0 to 1.
    private(set) var part: CGFloat = 0
    private var past = [CGFloat](repeating: 0, count: 64)
    private var newest = 0

    mutating func advance(by seconds: CGFloat, loud: CGFloat) {
        // After a pause the picture goes on from where it was.
        let step = min(max(seconds, 0), 0.1)
        time += step
        level += (loud - level) * (1 - exp(-step / (loud > level ? 0.03 : 0.14)))
        late += (level - late) * (1 - exp(-step / 0.07))
        part += step / Self.slice
        while part >= 1 {
            part -= 1
            newest = (newest + 1) % past.count
            past[newest] = 0
        }
        past[newest] = max(past[newest], level)
    }

    /// The loudness some slices before now.
    func before(_ slices: Int) -> CGFloat { slices < past.count ? past[(newest - slices + past.count) % past.count] : 0 }

    /// One moment of speech that stands still, for who turned motion off.
    static let still: VoiceMotion = {
        var motion = VoiceMotion()
        for frame in 0..<160 { motion.advance(by: 1 / 60, loud: madeUpVoice(20 + CGFloat(frame) / 60)) }
        motion.level = 0.6
        motion.late = 0.5
        return motion
    }()

    /// Draws with the fill and stroke color that the context has.
    func draw(_ picture: VoicePicture, in context: CGContext, size: CGSize) {
        switch picture {
        case .liquid: liquid(context, size)
        case .top: top(context, size)
        case .middle: middle(context, size)
        case .pulse: pulse(context, size)
        case .bars: bars(context, size)
        }
    }

    /// One of the three layers of the faint pictures.
    private struct Layer {
        let order: CGFloat, ink: CGFloat, waves: CGFloat, speed: CGFloat, tall: CGFloat

        static let all = [
            Layer(order: 0, ink: 0.1, waves: 1.1, speed: 1, tall: 1),
            Layer(order: 1, ink: 0.13, waves: 1.7, speed: -1.3, tall: 0.74),
            Layer(order: 2, ink: 0.2, waves: 2.3, speed: 1.8, tall: 0.46),
        ]

        /// How tall the layer is at `u` of the width, 0 to 1.
        func wave(_ u: CGFloat, _ time: CGFloat) -> CGFloat {
            let swing: CGFloat = 0.5 + 0.5 * sin(u * 2 * .pi * waves - time * speed * 2 + order * 2)
            return tall * swing * (0.35 + 0.65 * sin(.pi * u))
        }
    }

    /// Three faint waves that hang down from the upper edge, so the keys stay clear.
    private func top(_ context: CGContext, _ size: CGSize) {
        let reach = size.height * 0.8 * (0.14 + 0.86 * level), points = Self.points(size.width)
        for layer in Layer.all {
            context.beginPath()
            context.move(to: .zero)
            for index in 0...points {
                let u = CGFloat(index) / CGFloat(points)
                context.addLine(to: CGPoint(x: u * size.width, y: reach * layer.wave(u, time)))
            }
            context.addLine(to: CGPoint(x: size.width, y: 0))
            context.closePath()
            context.setAlpha(layer.ink)
            context.fillPath()
        }
    }

    /// The same waves around the middle line, with free room above and below.
    private func middle(_ context: CGContext, _ size: CGSize) {
        let reach = size.height * 0.4 * (0.1 + 0.9 * level), points = Self.points(size.width), middle = size.height / 2
        for layer in Layer.all {
            context.beginPath()
            for index in 0...(points * 2 + 1) {
                let above = index <= points
                let u = CGFloat(above ? index : points * 2 + 1 - index) / CGFloat(points)
                let tall = reach * layer.wave(u, time)
                let point = CGPoint(x: u * size.width, y: above ? middle - tall : middle + tall)
                if index == 0 { context.move(to: point) } else { context.addLine(to: point) }
            }
            context.closePath()
            context.setAlpha(layer.ink * 1.15)
            context.fillPath()
        }
    }

    /// Three filled waves around the middle line that swell with the voice.
    private func liquid(_ context: CGContext, _ size: CGSize) {
        let loud = 0.1 + 0.9 * level, points = Self.points(size.width), middle = size.height / 2
        // The faint ones stay tall, so the picture fills its room, and the strong one has deep valleys.
        wave(0, ink: 0.28, waves: 1.5, speed: 1, tall: 1, calm: 0.7)
        wave(1, ink: 0.34, waves: 2.1, speed: -1.4, tall: 0.78, calm: 0.7)
        wave(2, ink: 0.95, waves: 2.6, speed: 1.9, tall: 0.5, calm: 0.55)

        func wave(_ layer: CGFloat, ink: CGFloat, waves: CGFloat, speed: CGFloat, tall: CGFloat, calm: CGFloat) {
            context.beginPath()
            for index in 0...(points * 2 + 1) {
                let above = index <= points
                let u = CGFloat(above ? index : points * 2 + 1 - index) / CGFloat(points)
                let swing = calm + (1 - calm) * sin(u * 2 * .pi * waves - time * speed * 3 + layer)
                let reach = 1 + (middle - 1) * tall * loud * pow(max(sin(.pi * u), 0), 1.6) * swing
                let point = CGPoint(x: u * size.width, y: above ? middle - reach : middle + reach)
                if index == 0 { context.move(to: point) } else { context.addLine(to: point) }
            }
            context.closePath()
            context.setAlpha(ink)
            context.fillPath()
        }
    }

    /// Nine thick bars that jump with the voice, the middle ones most.
    private func pulse(_ context: CGContext, _ size: CGSize) {
        let span = CGFloat(Self.pulses * 11 - 5), unit = min(size.width, size.height * VoicePicture.pulse.widest) / span, first = (size.width - span * unit) / 2
        context.setLineCap(.round)
        for index in 0..<Self.pulses {
            let out = CGFloat(abs(index - Self.pulses / 2)) / CGFloat(Self.pulses / 2)
            let loud = (out < 0.5 ? level : late) * (1 - out * 0.62) * (0.72 + 0.28 * sin(time * 9 + CGFloat(index) * 1.9))
            bar(context, size, x: first + CGFloat(index) * 11 * unit, wide: 6 * unit, loud: loud, ink: 1 - out * 0.35)
        }
    }

    /// Every bar is a moment of the voice, and all of them run to the left.
    private func bars(_ context: CGContext, _ size: CGSize) {
        guard size.width > 0, size.height > 0 else { return }
        // The same number of bars in any room, but fewer in a narrow one, where so many would be hairlines.
        let span = min(size.width, size.height * VoicePicture.bars.widest), left = (size.width - span) / 2
        let count = min(Self.running, max(1, Int(span / (size.height * 0.14))))
        let pitch = span / CGFloat(count), wide = pitch * 0.55
        context.setLineCap(.round)
        for back in 0...(count + 1) {
            let x = span - (CGFloat(back) + part) * pitch
            // They fade at both ends, and the newest one grows in.
            let seen = Self.smooth((x + wide) / (pitch * 5)) * Self.smooth((span - x) / (pitch * 2))
            bar(context, size, x: left + x, wide: wide, loud: before(back) * seen, ink: seen)
        }
    }

    private func bar(_ context: CGContext, _ size: CGSize, x: CGFloat, wide: CGFloat, loud: CGFloat, ink: CGFloat) {
        // The round ends make a silent bar a dot.
        let half = (size.height - wide) / 2 * loud
        context.beginPath()
        context.move(to: CGPoint(x: x + wide / 2, y: size.height / 2 - half))
        context.addLine(to: CGPoint(x: x + wide / 2, y: size.height / 2 + half + 0.01))
        context.setLineWidth(wide)
        context.setAlpha(ink)
        context.strokePath()
    }

    private static func points(_ width: CGFloat) -> Int { min(max(Int(width / 6), 40), 200) }

    private static func smooth(_ value: CGFloat) -> CGFloat {
        let x = min(max(value, 0), 1)
        return x * x * (3 - 2 * x)
    }

    /// A voice for the previews: words with short gaps, and a breath every few seconds.
    static func madeUpVoice(_ time: CGFloat) -> CGFloat {
        let word = smooth((sin(time * 0.95) + 0.72) * 1.9)
        let syllable = 0.18 + 0.82 * pow(abs(sin(time * 4.3 + sin(time * 1.7) * 1.4)), 1.3)
        return word * syllable * (0.7 + 0.3 * sin(time * 0.6 + 1))
    }
}

/// Draws a picture for a `level` from 0 to 1, or for a made-up voice when there is none. Each frame draws this one view again and
/// nothing around it. It rests while it is not on the screen, and stands still with Reduce Motion.
struct VoiceCanvas: UIViewRepresentable {
    let picture: VoicePicture
    var level: Double?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeUIView(context: Context) -> Face { Face() }

    func updateUIView(_ view: Face, context: Context) {
        view.level = level.map { CGFloat($0) }
        if view.picture != picture { view.picture = picture; view.setNeedsDisplay() }
        view.moves = !reduceMotion
    }

    final class Face: UIView {
        var picture = VoicePicture.liquid
        var level: CGFloat?
        var moves = true { didSet { if moves != oldValue { run() } } }
        private var motion = VoiceMotion()
        private var link: CADisplayLink?
        private var last: CFTimeInterval?
        private let color = UIColor {
            $0.userInterfaceStyle == .dark
                ? UIColor(red: 0x8F / 255, green: 0xB0 / 255, blue: 0xD8 / 255, alpha: 1) : UIColor(red: 0x6C / 255, green: 0x8F / 255, blue: 0xBB / 255, alpha: 1)
        }

        override init(frame: CGRect) {
            super.init(frame: frame)
            isOpaque = false
            backgroundColor = .clear
            contentMode = .redraw
            isUserInteractionEnabled = false
            isAccessibilityElement = false
        }

        required init?(coder: NSCoder) { nil }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            run()
        }

        /// The link holds this view, so it ends as soon as the view leaves the screen.
        private func run() {
            link?.invalidate()
            link = nil
            last = nil
            setNeedsDisplay()
            guard moves, window != nil else { return }
            let next = CADisplayLink(target: self, selector: #selector(frame(_:)))
            next.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 60, preferred: 60)
            next.add(to: .main, forMode: .common)
            link = next
        }

        @objc private func frame(_ link: CADisplayLink) {
            motion.advance(by: CGFloat(link.timestamp - (last ?? link.timestamp)), loud: level ?? VoiceMotion.madeUpVoice(motion.time))
            last = link.timestamp
            setNeedsDisplay()
        }

        override func draw(_ rect: CGRect) {
            guard let context = UIGraphicsGetCurrentContext() else { return }
            color.set()
            (moves ? motion : .still).draw(picture, in: context, size: bounds.size)
        }
    }
}
