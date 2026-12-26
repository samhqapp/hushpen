import SwiftUI
import UIKit

/// Apple's keyboard with a bar of our own over it: words and tools on one side, the voice pill on the other. The pill
/// never leaves, so nothing moves when the bar changes.
struct KeyboardView: View {
    let model: KeyboardModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            Bar(model: model).padding(.top, model.metrics.barTop).padding(.bottom, model.metrics.barFoot).frame(height: model.metrics.bar)
            if model.query != nil {
                SearchResults(model: model).frame(height: model.resultsHeight)
            }
            ZStack(alignment: .top) {
                // The callout of a top-row key rises into the bar, so the keys draw above it.
                if model.panel == .keys || model.query != nil {
                    KeysView(model: model)
                } else {
                    // As one group, or the categories stand still while the rest slides in.
                    panel.geometryGroup().frame(height: model.metrics.keysHeight + min(0, model.metrics.bottom))
                        .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
                }
            }
            .frame(height: model.metrics.keysHeight + model.metrics.bottom, alignment: .top)
            .animation(.snappy(duration: 0.26), value: model.panel)
            .zIndex(1)
        }
        // iOS can give the keyboard more height than it asked for. The tools stay at the top edge.
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        // iOS gives a keyboard no touch where it painted nothing: the middle of an icon, or the gap between two keys.
        .background(Color.black.opacity(0.001))
        .focusEffectDisabled()
    }

    @ViewBuilder private var panel: some View {
        switch model.panel {
        case .emoji: EmojiPanel(model: model)
        case .gifs: GifPanel(model: model)
        case .settings: QuickSettings(model: model)
        case .keys: EmptyView()
        }
    }
}

// MARK: - Bar

private extension KeyboardPill {
    /// What identifies a look, so a new text of the same notice swaps the strip too.
    var key: String {
        switch self {
        case .idle: "idle"
        case .starting: "starting"
        case .listening: "listening"
        case .transcribing: "transcribing"
        case .inserted: "inserted"
        case let .pasteFailed(copied): "pasteFailed.\(copied)"
        case let .notice(text): "notice.\(text)"
        }
    }

    var label: String {
        switch self {
        case .idle: "Ready"
        case .starting: "Starting"
        case .listening: "Listening"
        case .transcribing: "Transcribing"
        case .inserted: "Inserted"
        case .pasteFailed(copied: true): "Paste failed. Copied to clipboard."
        case .pasteFailed(copied: false): "Paste failed."
        case let .notice(text): text
        }
    }
}

private struct Bar: View {
    let model: KeyboardModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let pill = model.pill
        HStack(spacing: 6) {
            if model.leftHanded { voice }
            ZStack {
                Strip(pill: pill, model: model)
                    .id(pill.key)
                    .transition(reduceMotion ? .identity : .asymmetric(insertion: .identity, removal: .opacity.animation(.easeOut(duration: 0.15))))
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .animation(reduceMotion ? nil : .easeOut(duration: 0.15), value: pill.key)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(pill.label)
            .accessibilityIdentifier("keyboard.status")
            if !model.leftHanded { voice }
        }
        .padding(.horizontal, 8)
        .padding(.leading, model.insets.left)
        .padding(.trailing, model.insets.right)
    }

    private var voice: some View { VoicePill(model: model) }
}

/// What stands beside the pill for one state.
private struct Strip: View {
    let pill: KeyboardPill
    let model: KeyboardModel
    @Environment(\.openURL) private var openURL

    var body: some View {
        switch pill {
        case .idle: idle
        case .starting: Part(order: 0) { text("Starting") }
        case .listening:
            HStack(spacing: 0) {
                Part(order: 0) { round("xmark", label: "Cancel dictation", id: "keyboard.cancel", action: model.cancel) }
                Part(order: 1) {
                    HStack(spacing: 10) {
                        Waveform(level: model.level).foregroundStyle(Palette.blue).frame(height: 24)
                        Elapsed(since: model.listeningSince)
                    }
                    .padding(.horizontal, 14)
                    .frame(height: VoicePill.size.height)
                    .background(Palette.wave, in: Capsule())
                }
                .padding(.leading, 8)
            }
        case .transcribing:
            HStack(spacing: 0) {
                Part(order: 0) { round("xmark", label: "Cancel dictation", id: "keyboard.cancel", action: model.cancel) }
                Spacer(minLength: 0)
                Part(order: 1) { text("Transcribing") }
                Spacer(minLength: 0)
            }
        case .inserted:
            HStack(spacing: 10) {
                Part(order: 0) {
                    HStack(spacing: 6) {
                        Image(systemName: "checkmark.circle.fill").font(.system(size: 17)).foregroundStyle(Palette.blue).accessibilityHidden(true)
                        text("Inserted")
                    }
                }
                Part(order: 1) { word("Undo", id: "keyboard.undo", action: model.undo) }
            }
        case let .pasteFailed(copied):
            HStack(spacing: 10) {
                Part(order: 0) { text("Paste failed", sub: copied ? "Copied to clipboard" : nil) }
                Part(order: 1) {
                    if copied { word("Dismiss", id: "keyboard.dismiss", action: model.dismiss) }
                    else { word("Copy", id: "keyboard.copy", action: model.copy) }
                }
            }
        case let .notice(message): Part(order: 0) { text(message) }
        }
    }

    @ViewBuilder private var idle: some View {
        if model.query != nil || model.panel == .emoji || model.panel == .gifs {
            SearchField(model: model)
        } else if model.panel == .settings {
            HStack(spacing: 6) {
                tool("keyboard", label: "Back to the keys", id: "keyboard.settings", on: true) { model.open(.keys) }
                Text("Keyboard Settings").font(.system(size: 17, weight: .semibold)).foregroundStyle(Palette.label).lineLimit(1)
                Spacer(minLength: 0)
            }
        } else if model.words != .none && !model.hasSelection {
            WordsRow(model: model)
        } else {
            HStack(spacing: model.metrics.isPad ? 10 : 4) {
                if model.leftHanded { Spacer(minLength: 0) }
                tool("gearshape", label: "Keyboard settings", id: "keyboard.settings") { model.open(.settings) }
                tool("arrow.uturn.backward", label: "Undo typing", id: "keyboard.edit.undo", enabled: model.canUndoEdit, action: model.undoEdit)
                tool("arrow.uturn.forward", label: "Redo typing", id: "keyboard.edit.redo", enabled: model.canRedoEdit, action: model.redoEdit)
                if model.hasSelection && model.fullAccess {
                    tool("wand.and.stars", label: "Edit by voice", id: "keyboard.edit.voice") { model.editByVoice { openURL($0) } }
                }
                if !model.leftHanded { Spacer(minLength: 0) }
            }
        }
    }

    /// A 44 pt tool without a shape around it. Dimmed when there is nothing to do.
    private func tool(_ symbol: String, label: String, id: String, enabled: Bool = true, on: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 19))
                .foregroundStyle(!enabled ? Palette.dimInk : on ? Palette.blue : Palette.label.opacity(0.75))
                .frame(width: 44, height: model.metrics.tool)
                .contentShape(Rectangle())
        }
        .buttonStyle(TapStyle(onPress: model.keyFeedback))
        .disabled(!enabled)
        .accessibilityLabel(label)
        .accessibilityIdentifier(id)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func text(_ value: String, sub: String? = nil) -> some View {
        VStack(spacing: 0) {
            Text(value).font(.system(size: 15))
            if let sub { Text(sub).font(.system(size: 12)) }
        }
        .foregroundStyle(.secondary)
        .multilineTextAlignment(.center)
        .lineLimit(2)
        .minimumScaleFactor(0.8)
        .frame(maxHeight: .infinity)
    }

    private func word(_ title: String, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(Palette.blue)
                .padding(.horizontal, 8)
                .frame(minWidth: 44, minHeight: model.metrics.tool)
                .contentShape(Rectangle())
        }
        .buttonStyle(TapStyle(onPress: model.keyFeedback))
        .accessibilityIdentifier(id)
    }

    private func round(_ symbol: String, label: String, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 14, weight: .bold))
                .foregroundStyle(Palette.label)
                .frame(width: 34, height: 34)
                .glassEffect(.regular.tint(Palette.buttonTint).interactive(), in: Circle())
                .contentShape(Circle().inset(by: (34 - model.metrics.tool) / 2))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityIdentifier(id)
    }
}

/// Three words with hairlines between them, as over Apple's keys. The one that goes in with the next space is marked.
private struct WordsRow: View {
    let model: KeyboardModel

    var body: some View {
        let words = model.words
        HStack(spacing: 0) {
            ForEach(Array(words.options.enumerated()), id: \.element) { index, word in
                if index > 0 { Palette.separator.frame(width: 1, height: 22) }
                Button { model.pick(word) } label: {
                    Text(word == words.typed && words.correction != nil ? "\u{201C}\(word)\u{201D}" : word)
                        .font(.system(size: 17))
                        .foregroundStyle(Palette.label)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                        .padding(.horizontal, 6)
                        .frame(maxWidth: .infinity, minHeight: 34)
                        .background(word == words.correction ? Palette.key.opacity(0.75) : .clear, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                        .frame(maxHeight: .infinity)
                        .contentShape(Rectangle())
                }
                .buttonStyle(TapStyle(onPress: {}))
                .accessibilityIdentifier("keyboard.word.\(index)")
            }
        }
        .transaction { $0.animation = nil }
    }
}

/// The search of the emoji and of the GIFs. It cannot be a text field: a keyboard types into the app, not into itself.
private struct SearchField: View {
    let model: KeyboardModel

    var body: some View {
        let typing = model.query != nil
        let words = model.query ?? (model.panel == .gifs ? model.gifs.words : "")
        HStack(spacing: 4) {
            Button { if !typing { model.startSearch() } } label: {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass").font(.system(size: 15)).foregroundStyle(.secondary)
                    HStack(spacing: 1) {
                        if words.isEmpty, typing { caret }
                        // KLIPY requires these two words (docs.klipy.com/attribution).
                        Text(words.isEmpty ? (model.panel == .gifs ? "Search KLIPY" : "Search Emoji") : words)
                            .foregroundStyle(words.isEmpty ? Color.secondary : Palette.label)
                            .lineLimit(1)
                            .truncationMode(.head)
                        if !words.isEmpty, typing { caret }
                    }
                    Spacer(minLength: 0)
                }
                .font(.system(size: 17))
                .padding(.horizontal, 10)
                .frame(height: 36)
                .background(Palette.field, in: Capsule())
                .contentShape(Capsule())
                // A button lets go with an animation of its own. The field would slide in after the keyboard has grown.
                .transaction { $0.animation = nil }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(model.panel == .gifs ? "Search KLIPY" : "Search Emoji")
            .accessibilityValue(words)
            .accessibilityIdentifier("keyboard.search")
            if typing {
                Button(action: model.finishSearch) {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 18))
                        .foregroundStyle(.secondary)
                        .frame(width: 36, height: model.metrics.tool)
                        .contentShape(Rectangle())
                }
                .buttonStyle(TapStyle(onPress: model.keyFeedback))
                .accessibilityLabel("Close search")
                .accessibilityIdentifier("keyboard.search.close")
            }
        }
    }

    private var caret: some View { Capsule().fill(Palette.blue).frame(width: 2, height: 20) }
}

/// One part of a strip: it fades in and rises 4 pt over 0.18 s, ease-out, 0.05 s after the part before it.
/// With Reduce Motion it shows at once and stays still.
private struct Part<Content: View>: View {
    let order: Int
    @ViewBuilder let content: Content
    @State private var shown = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        content
            // Views that come into the part while it moves rise with the others.
            .geometryGroup()
            .opacity(shown ? 1 : 0)
            .offset(y: shown ? 0 : 4)
            .onAppear {
                if reduceMotion {
                    shown = true
                } else {
                    withAnimation(.easeOut(duration: 0.18).delay(0.05 * Double(order))) { shown = true }
                }
            }
    }
}

/// The time of the take, as 0:12, in digits of one width so the strip does not shift.
private struct Elapsed: View {
    let since: Date

    var body: some View {
        TimelineView(.periodic(from: since, by: 1)) { context in
            let seconds = max(0, Int(context.date.timeIntervalSince(since)))
            Text(String(format: "%d:%02d", seconds / 60, seconds % 60))
                .font(.system(size: 13).monospacedDigit())
                .foregroundStyle(.secondary)
        }
    }
}

// MARK: - Voice

/// Always at the end of the bar. Blue with a microphone when a dictation can start, gray with a light that crosses it
/// while the speech model loads, blue with a check while it listens.
struct VoicePill: View {
    let model: KeyboardModel

    static let size = CGSize(width: 62, height: 34)

    var body: some View {
        Group {
            switch model.pill {
            case .listening:
                Button(action: model.stop) { face(.finish) }
                    .accessibilityLabel("Finish dictation")
                    .accessibilityIdentifier("keyboard.finish")
            case .starting, .transcribing:
                face(.busy).accessibilityLabel(model.pill == .starting ? "Starting" : "Transcribing").accessibilityIdentifier("keyboard.busy")
            default:
                DictateLink(model: model) { face(.resting(access: model.fullAccess, linked: model.url != nil, speech: model.speech)) }
            }
        }
        .buttonStyle(TapStyle(onPress: model.keyFeedback))
    }

    private func face(_ look: VoicePillLook) -> some View {
        let gray = look == .waiting || look == .loading
        return Capsule()
            .fill(gray ? Palette.waiting : Palette.action)
            .overlay {
                if look == .busy {
                    ProgressView().tint(.white)
                } else {
                    Image(systemName: look == .finish ? "checkmark" : "mic.fill")
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(.white)
                }
            }
            .overlay { if look == .loading { Shimmer().clipShape(Capsule()) } }
            .frame(width: Self.size.width, height: Self.size.height)
            .animation(.easeOut(duration: 0.2), value: gray)
            .frame(height: model.metrics.tool)
            .contentShape(Rectangle())
    }
}

/// Starts a dictation: in place while the app holds the microphone, else through the app, which iOS asks for.
struct DictateLink<Label: View>: View {
    let model: KeyboardModel
    var id = "keyboard.mic"
    @ViewBuilder let label: Label
    @Environment(\.openURL) private var openURL

    var body: some View {
        Group {
            if !model.fullAccess {
                Button(action: model.explainAccess) { label }.accessibilityLabel("Dictation needs Full Access")
            } else if model.speech?.startsInPlace() == true, model.url != nil {
                Button { model.startInPlace { openURL($0) } } label: { label }.accessibilityLabel("Dictate")
            } else if let url = model.url {
                Link(destination: url) { label }.accessibilityLabel("Dictate")
            } else {
                Button(action: model.retry) { label }.accessibilityLabel("Dictate")
            }
        }
        .accessibilityIdentifier(id)
        .accessibilityValue(model.speech?.loads() == true ? "Loading the speech model" : "")
    }
}

/// The microphone key of an iPad's bottom row. It does what the pill does.
struct VoiceKey: View {
    let model: KeyboardModel

    var body: some View {
        Group {
            if model.pill == .listening {
                Button(action: model.stop) { area }.accessibilityLabel("Finish dictation")
            } else {
                DictateLink(model: model, id: "keyboard.mic.key") { area }
            }
        }
        .buttonStyle(TapStyle(onPress: model.keyFeedback))
    }

    private var area: some View { Color.black.opacity(0.001).contentShape(Rectangle()) }
}

/// A light that keeps crossing the pill.
private struct Shimmer: View {
    @State private var over = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { proxy in
            LinearGradient(colors: [.clear, .white.opacity(0.7), .clear], startPoint: .leading, endPoint: .trailing)
                .frame(width: proxy.size.width * 0.6)
                .offset(x: proxy.size.width * (over ? 1 : -0.6))
                .animation(.linear(duration: 1.2).repeatForever(autoreverses: false), value: over)
        }
        .opacity(reduceMotion ? 0 : 1)
        .allowsHitTesting(false)
        .onAppear { over = true }
    }
}

// MARK: - Settings

/// The keyboard's own settings, in place of the keys. A change works at once; the last row opens the app's Settings.
private struct QuickSettings: View {
    let model: KeyboardModel

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                if !model.fullAccess {
                    Text("These switches need Full Access: \(KeyboardSetting.accessPath).")
                        .font(.system(size: 14)).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.vertical, 12)
                }
                toggle("Text Cleanup", "wand.and.sparkles", on: model.cleanup, key: KeyboardSetting.cleanupKey)
                // An iPad has no motor.
                if UIDevice.current.userInterfaceIdiom == .phone { vibration }
                toggle("Suggestions", "text.word.spacing", on: model.suggests, key: KeyboardSetting.suggestionsKey)
                toggle("Auto-Correction", "textformat.abc.dottedunderline", on: model.corrects, key: KeyboardSetting.correctionKey)
                toggle("Left-handed keyboard", "hand.point.left", on: model.leftHanded, key: KeyboardSetting.leftHandedKey)
                Link(destination: KeyboardSetting.page) {
                    HStack(spacing: 12) {
                        icon("gearshape")
                        Text("All Settings").foregroundStyle(Palette.label)
                        Spacer()
                        Image(systemName: "arrow.up.forward").font(.system(size: 14, weight: .semibold)).foregroundStyle(.tertiary)
                    }
                    .frame(height: Self.row)
                    .contentShape(Rectangle())
                }
                .buttonStyle(TapStyle(onPress: model.keyFeedback))
                .accessibilityIdentifier("keyboard.settings.all")
            }
            .font(.system(size: 17))
            .padding(.horizontal, 16)
            .background(Palette.group, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
            .frame(maxWidth: 560)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity)
        }
        .scrollIndicators(.hidden)
        .scrollEdgeEffectHidden(true, for: .all)
        .scrollEdgeFade()
    }

    private static let row: CGFloat = 50

    private func icon(_ name: String) -> some View {
        Image(systemName: name).font(.system(size: 17)).foregroundStyle(Palette.blue).frame(width: 26).accessibilityHidden(true)
    }

    private var vibration: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                icon("iphone.radiowaves.left.and.right")
                Text("Vibration").foregroundStyle(Palette.label)
            }
            Picker("Vibration", selection: Binding(get: { model.haptics }, set: { model.setHaptics($0) })) {
                ForEach(HapticStrength.allCases, id: \.self) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .accessibilityIdentifier("keyboard.settings.\(KeyboardSetting.hapticsKey)")
        }
        .padding(.vertical, 10)
        .overlay(alignment: .bottom) { Divider().padding(.leading, 38) }
    }

    private func toggle(_ title: String, _ symbol: String, on: Bool, key: String) -> some View {
        Toggle(isOn: Binding(get: { on }, set: { model.set($0, for: key) })) {
            HStack(spacing: 12) {
                icon(symbol)
                Text(title).foregroundStyle(Palette.label)
            }
        }
        .frame(height: Self.row)
        .overlay(alignment: .bottom) { Divider().padding(.leading, 38) }
        .accessibilityIdentifier("keyboard.settings.\(key)")
    }
}
