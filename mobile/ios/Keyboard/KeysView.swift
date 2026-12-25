import SwiftUI
import UIKit

// MARK: - Keys
// Keys press and release at once: no fade, scale, or animation. The keys tests scan this section.

struct KeysView: View {
    let model: KeyboardModel

    var body: some View {
        GeometryReader { proxy in
            let caps = KeyboardLayout.caps(
                model.metrics, width: proxy.size.width, insets: (model.insets.left, model.insets.right),
                page: model.page, field: model.field, globe: model.needsGlobe
            )
            let pressed = model.keys.pressed
            ZStack(alignment: .topLeading) {
                ForEach(caps) { cap in
                    key(cap, pressed: pressed.contains(cap.id))
                }
                KeyTouchLayer(tracker: model.keys, caps: caps, bar: model.metrics.bar + model.resultsHeight).accessibilityHidden(true)
                // These two need the touch events of iOS itself, so they lie over the touch layer.
                ForEach(caps.filter { $0.key == .globe || $0.key == .dictate }) { cap in
                    Group {
                        if cap.key == .globe { GlobeTouch(controller: model.controller) } else { VoiceKey(model: model) }
                    }
                    .frame(width: cap.cell.width, height: cap.cell.height)
                    .offset(x: cap.cell.minX, y: cap.cell.minY)
                }
                Popups(model: model, width: proxy.size.width)
            }
        }
        .frame(height: model.metrics.keysHeight)
        .transaction { $0.animation = nil }
    }

    /// One key: its look, and its accessibility element. A VoiceOver activation types the key the same way.
    private func key(_ cap: KeyCap, pressed: Bool) -> some View {
        let press = model.keys.presses.values.first { $0.current.id == cap.id && !$0.spent }
        return KeyView(
            cap: cap, metrics: model.metrics, text: model.text(of: cap), pressed: pressed, pull: press?.pull ?? 0,
            ghost: model.keys.trackpad != nil, shift: cap.key == .shift || cap.key == .capsLock ? model.shift.state : .off,
            page: model.page, enter: cap.key == .enter ? (model.query == nil ? model.returnKey : ReturnKey(.search)) : nil
        )
        .equatable()
        .frame(width: cap.face.width, height: cap.face.height)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(name(of: cap))
        .accessibilityIdentifier(cap.id)
        .accessibilityAddTraits([.isButton, .isKeyboardKey])
        .accessibilityAction {
            model.keyFeedback(for: cap.key)
            model.press(cap.key)
        }
        .accessibilityHidden(cap.key == .globe || cap.key == .dictate)
        .offset(x: cap.face.minX, y: cap.face.minY)
    }

    private func name(of cap: KeyCap) -> String {
        switch cap.key {
        case .character: model.text(of: cap)
        case .space: "space"
        case .enter: model.returnKey.label
        case .backspace: "Delete"
        case .shift: model.shift.state == .locked ? "Caps Lock on" : "Shift"
        case .capsLock: "Caps Lock"
        case .symbols: model.page == .letters ? "Numbers" : "Letters"
        case .more: model.page == .more ? "Numbers" : "Symbols"
        case .emoji: "Emoji"
        case .globe: "Next keyboard"
        case .dictate: "Dictate"
        case .tab: "Tab"
        case .undo: "Undo"
        case .redo: "Redo"
        case .dismiss: "Hide keyboard"
        }
    }
}

/// The look of one key. Equal values skip the drawing, so a press redraws one key and not the board.
private struct KeyView: View, Equatable {
    let cap: KeyCap
    let metrics: KeyMetrics
    let text: String
    let pressed: Bool
    let pull: CGFloat
    let ghost: Bool
    let shift: ShiftKey.State
    let page: KeyPage
    let enter: ReturnKey?

    var body: some View {
        RoundedRectangle(cornerRadius: metrics.radius, style: .continuous)
            .fill(fill)
            .shadow(color: Palette.keyShadow, radius: 0, y: 1)
            .overlay { GhostFade(hidden: ghost) { face.foregroundStyle(ink) } }
    }

    @ViewBuilder private var face: some View {
        if cap.key.character != nil {
            if let sign = cap.sign { signed(sign) } else {
                Text(text).font(.system(size: size(of: text)))
            }
        } else if let corner = cap.corner {
            symbol
                .padding(.horizontal, metrics.corner.width)
                .padding(.vertical, metrics.corner.height)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: corner == .left ? .bottomLeading : .bottomTrailing)
        } else {
            symbol
        }
    }

    /// An iPad key with a second sign. Pulled down, the sign grows and takes the place of the letter.
    private func signed(_ sign: String) -> some View {
        let up = metrics.board == .padWide ? metrics.row * 0.17 : metrics.row * 0.16
        let equal = !(cap.key.character?.first?.isLetter ?? true)
        return ZStack {
            Text(sign)
                .font(.system(size: metrics.hint + (metrics.letter - metrics.hint) * pull))
                .foregroundStyle(pull > 0.5 || (equal && metrics.board != .padFull) ? Palette.label : Palette.sign)
                .offset(y: -up * (1 - pull))
            if pull < 0.5 {
                Text(cap.shifts ? cap.key.character ?? "" : text)
                    .font(.system(size: size(of: text) * (1 - pull * 0.6)))
                    .offset(y: up * (0.75 + pull))
            }
        }
    }

    private func size(of text: String) -> CGFloat {
        if text.count > 1 { return metrics.word }
        if cap.shifts { return metrics.symbol }
        return text.first?.isLetter == true ? metrics.letter : metrics.symbol
    }

    @ViewBuilder private var symbol: some View {
        switch cap.key {
        case .enter: icon(enter?.symbol ?? "return")
        case .backspace: icon(pressed ? "delete.left.fill" : "delete.left")
        case .shift: icon(shift == .locked ? "capslock.fill" : shift == .once ? "shift.fill" : "shift")
        case .capsLock: icon(shift == .locked ? "capslock.fill" : "capslock")
        case .symbols: word(page == .letters ? (metrics.isPad ? ".?123" : "123") : "ABC")
        case .more: word(page == .more ? "123" : "#+=")
        case .emoji: icon("face.smiling")
        case .globe: icon("globe")
        case .dictate: icon("mic")
        case .tab: icon("arrow.right.to.line")
        case .undo: icon("arrow.uturn.backward")
        case .redo: icon("arrow.uturn.forward")
        case .dismiss: icon("keyboard.chevron.compact.down")
        // Apple's iPad leaves its space bar empty.
        case .space: if !metrics.isPad { word("space") }
        case .character: EmptyView()
        }
    }

    private func icon(_ name: String) -> some View { Image(systemName: name).font(.system(size: metrics.icon * 0.9)) }
    private func word(_ text: String) -> some View { Text(text).font(.system(size: metrics.word)).lineLimit(1).fixedSize() }

    private var acts: Bool { enter?.acts == true && enter?.enabled == true }

    private var ink: Color {
        if let enter, !enter.enabled { return Palette.dimInk }
        return acts && !pressed ? .white : Palette.label
    }

    private var fill: Color {
        if ghost { return Palette.ghost }
        // Apple's blue key turns plain under the finger.
        if acts { return pressed ? Palette.key : Palette.action }
        guard pressed else { return Palette.key }
        return cap.key.character == nil ? Palette.functionPressed : metrics.isPad ? Palette.padPressed : Palette.keyPressed
    }
}

/// Clear UIKit view over the keys. It sees every finger at touch-down and touch-up, which a SwiftUI button reports
/// late, and it follows several fingers at once.
private struct KeyTouchLayer: UIViewRepresentable {
    let tracker: KeyTracker
    let caps: [KeyCap]
    /// The height over the keys that an accent popup may cover.
    let bar: CGFloat

    func makeUIView(context: Context) -> KeyTouchView { KeyTouchView(tracker: tracker) }

    func updateUIView(_ view: KeyTouchView, context: Context) {
        tracker.caps = caps
        view.bar = bar
        view.setNeedsLayout()
    }
}

private final class KeyTouchView: UIView {
    private let tracker: KeyTracker
    var bar: CGFloat = 0

    init(tracker: KeyTracker) {
        self.tracker = tracker
        super.init(frame: .zero)
        isMultipleTouchEnabled = true
        backgroundColor = .clear
        isAccessibilityElement = false
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func layoutSubviews() {
        super.layoutSubviews()
        tracker.board = CGRect(x: 2, y: 2 - bar, width: bounds.width - 4, height: bounds.height + bar)
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        // iOS can report two fingers at once in any order. The one that landed first types first.
        for touch in touches.sorted(by: { $0.timestamp < $1.timestamp }) { tracker.down(token(touch), at: touch.location(in: self)) }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        for touch in touches { tracker.move(token(touch), to: touch.location(in: self)) }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        for touch in touches { tracker.up(token(touch), at: touch.location(in: self)) }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        for touch in touches { tracker.cancel(token(touch)) }
    }

    private func token(_ touch: UITouch) -> Int { ObjectIdentifier(touch).hashValue }
}

/// A clear UIKit button over the globe key: iOS needs the touch events to switch on a tap and list the keyboards on a hold.
private struct GlobeTouch: UIViewRepresentable {
    /// Weak, because the controller owns this view: neither would ever leave memory.
    weak var controller: KeyboardController?

    func makeUIView(context: Context) -> UIButton {
        let button = UIButton(type: .custom)
        button.accessibilityLabel = "Next keyboard"
        button.accessibilityIdentifier = "keyboard.next"
        if let controller {
            button.addTarget(controller, action: #selector(UIInputViewController.handleInputModeList(from:with:)), for: .allTouchEvents)
            button.addAction(UIAction { [weak controller] _ in controller?.keyFeedback(strong: true) }, for: .touchDown)
        }
        return button
    }

    func updateUIView(_ view: UIButton, context: Context) {}
}

/// The big letter over a finger, or the accents of a held key.
private struct Popups: View {
    let model: KeyboardModel
    let width: CGFloat

    var body: some View {
        ZStack(alignment: .topLeading) {
            ForEach(Array(model.keys.presses).filter { !$0.value.spent }, id: \.key) { _, press in
                if let popup = press.popup {
                    AccentRow(popup: popup, choice: press.choice)
                } else if model.metrics.showsCallouts, press.current.key.character != nil {
                    Callout(text: model.text(of: press.current), face: press.current.face, width: width, room: model.metrics.bar + model.resultsHeight)
                }
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Apple's callout: a rounded letter that floats a little over its key. A keyboard cannot draw over the app, so over the
/// top row it is as tall as the bar allows.
private struct Callout: View {
    static let size = CGSize(width: 58, height: 67)
    static let gap: CGFloat = 3

    let text: String
    let face: CGRect
    let width: CGFloat
    let room: CGFloat

    var body: some View {
        let bubble = CGSize(width: text.count > 1 ? 72 : Self.size.width, height: min(Self.size.height, face.minY + room - Self.gap - 2))
        let left = min(max(face.midX - bubble.width / 2, 2), width - bubble.width - 2)
        RoundedRectangle(cornerRadius: 16, style: .continuous)
            .fill(Palette.popup)
            .shadow(color: Palette.popupShadow, radius: 9, y: 4)
            .overlay { Text(text).font(.system(size: text.count > 1 ? 24 : 36)).foregroundStyle(Palette.label) }
            .frame(width: bubble.width, height: bubble.height)
            .offset(x: left, y: face.minY - Self.gap - bubble.height)
    }
}

private struct AccentRow: View {
    let popup: AccentPopup
    let choice: Int

    var body: some View {
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 21, style: .continuous)
                .fill(Palette.popup)
                .shadow(color: Palette.popupShadow, radius: 9, y: 4)
                .frame(width: popup.frame.width, height: popup.frame.height)
                .offset(x: popup.frame.minX, y: popup.frame.minY)
            ForEach(popup.items.indices, id: \.self) { index in
                Text(popup.items[index])
                    .font(.system(size: 23))
                    .foregroundStyle(index == choice ? Color.white : Palette.label)
                    .frame(width: popup.cell, height: min(popup.rowHeight - 8, 46))
                    .background(index == choice ? Palette.picked : .clear, in: RoundedRectangle(cornerRadius: 11, style: .continuous))
                    .position(popup.center(of: index))
            }
        }
    }
}

// MARK: - Trackpad

/// The letters leave the keys while the space bar moves the cursor, and come back after it.
private struct GhostFade<Content: View>: View {
    let hidden: Bool
    @ViewBuilder let content: Content

    var body: some View {
        content
            .opacity(hidden ? 0 : 1)
            .animation(.easeOut(duration: 0.16), value: hidden)
    }
}
