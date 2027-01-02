import SwiftUI
import UIKit

/// Apple's keyboard with a bar of our own over it: words and tools on one side, the microphone on the other. The microphone
/// never leaves, so nothing moves when the bar changes.
struct KeyboardView: View {
    let model: KeyboardModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            Bar(model: model).padding(.top, model.metrics.barTop).padding(.bottom, model.metrics.barFoot).frame(height: model.metrics.bar)
                .background { BehindBar(model: model) }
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
        case .cleaning: "cleaning"
        case .inserted: "inserted"
        case let .pasteFailed(copied): "pasteFailed.\(copied)"
        case let .notice(text): "notice.\(text)"
        }
    }

    var label: String {
        switch self {
        case .idle: "Keyboard tools"
        case .starting: "Starting"
        case .listening: "Listening"
        case .transcribing: "Transcribing"
        case .cleaning: "Cleaning up"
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
        HStack(spacing: 0) {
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

    private var voice: some View { VoiceButton(model: model) }
}

/// The chosen picture of the voice. It reads the level alone, so nothing else in the bar is made again with it.
private struct VoiceFace: View {
    let model: KeyboardModel

    var body: some View { VoiceCanvas(picture: model.voicePicture, level: model.level) }
}

/// The picture that lies behind the whole bar while the microphone listens.
private struct BehindBar: View {
    let model: KeyboardModel

    var body: some View {
        let shown = model.pill == .listening && model.voicePicture.behind
        // The middle is where the cross and the check mark stand.
        let over = model.voicePicture == .middle ? model.metrics.barTop - model.metrics.barFoot : 0
        ZStack { if shown { VoiceFace(model: model).padding(.top, over).transition(.opacity) } }
            .animation(.easeOut(duration: 0.2), value: shown)
            .accessibilityHidden(true)
    }
}

/// What stands beside the microphone for one state.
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
                Part(order: 0) { tool("xmark", label: "Cancel dictation", id: "keyboard.cancel", action: model.cancel) }
                Part(order: 1) {
                    GeometryReader { room in
                        let high = model.metrics.bar * VoicePicture.height
                        HStack(spacing: 12) {
                            Elapsed(since: model.listeningSince).fixedSize()
                            if !model.voicePicture.behind {
                                VoiceFace(model: model)
                                    .frame(maxWidth: min(room.size.width * VoicePicture.width, high * model.voicePicture.widest))
                                    .frame(height: high)
                                    .accessibilityHidden(true)
                            }
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            }
        case .transcribing, .cleaning:
            HStack(spacing: 0) {
                Part(order: 0) { tool("xmark", label: pill == .cleaning ? "Cancel cleanup" : "Cancel dictation", id: "keyboard.cancel", action: model.cancel) }
                Spacer(minLength: 0)
                Part(order: 1) { text(pill.label) }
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
            // The microphone stands at the other end, so every tool has the same gap before or after it.
            HStack(spacing: 0) {
                even { tool("gearshape", label: "Keyboard settings", id: "keyboard.settings") { model.open(.settings) } }
                if model.fullAccess && !model.hasSelection {
                    // The plain copy icon: as tall as the gear, with the same line. The clipboard with a sheet is too heavy here.
                    even { tool("square.on.square", label: "Paste", id: "keyboard.paste", enabled: model.clipboard.hasText) { model.controller?.paste() } }
                }
                even { tool("arrow.uturn.backward", label: "Undo typing", id: "keyboard.edit.undo", enabled: model.canUndoEdit, action: model.undoEdit) }
                even { tool("arrow.uturn.forward", label: "Redo typing", id: "keyboard.edit.redo", enabled: model.canRedoEdit, action: model.redoEdit) }
                if model.fullAccess && model.hasSelection {
                    even { tool("wand.and.sparkles", label: "Clean up", id: "keyboard.edit.cleanup") { model.cleanSelection { openURL($0) } } }
                    even { tool("waveform.and.mic", label: "Edit by voice", id: "keyboard.edit.voice") { model.editByVoice { openURL($0) } } }
                }
            }
        }
    }

    /// A tool with its share of the free room on the side of the microphone.
    private func even(@ViewBuilder _ tool: () -> some View) -> some View {
        HStack(spacing: 0) {
            if model.leftHanded { Spacer(minLength: 0) }
            tool()
            if !model.leftHanded { Spacer(minLength: 0) }
        }
    }

    /// A 44 pt tool without a shape around it. Dimmed when there is nothing to do.
    private func tool(_ symbol: String, label: String, id: String, enabled: Bool = true, on: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 19))
                .foregroundStyle(!enabled ? Palette.dimInk : on ? Palette.blue : Palette.icon)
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
}

/// Three words with hairlines between them, as over Apple's keys. The one that goes in with the next space is bold.
/// Nothing in the bar has a shape behind it.
private struct WordsRow: View {
    let model: KeyboardModel

    var body: some View {
        let words = model.words
        HStack(spacing: 0) {
            ForEach(Array(words.options.enumerated()), id: \.element) { index, word in
                if index > 0 { Palette.separator.frame(width: 1, height: 22) }
                Button { model.pick(word) } label: {
                    Text(word == words.typed && words.correction != nil ? "\u{201C}\(word)\u{201D}" : word)
                        .font(.system(size: 17, weight: word == words.correction ? .bold : .regular))
                        .foregroundStyle(Palette.label)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                        .padding(.horizontal, 6)
                        .frame(maxWidth: .infinity, minHeight: 34)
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

/// The microphone at the end of the bar, an icon like the others. It is empty until the speech model is loaded, then filled.
struct VoiceButton: View {
    let model: KeyboardModel

    var body: some View {
        let look = VoicePillLook.resting(access: model.fullAccess, linked: model.url != nil || model.pill == .listening, speech: model.speech)
        Group {
            switch model.pill {
            case .listening:
                Button(action: model.stop) { face(look) }
                    .accessibilityLabel("Finish dictation")
                    .accessibilityValue(look.label)
                    .accessibilityIdentifier("keyboard.finish")
            case .starting, .transcribing, .cleaning:
                face(.waiting).accessibilityLabel(model.pill.label).accessibilityIdentifier("keyboard.busy")
            default:
                DictateLink(model: model) { face(look) }.accessibilityValue(look.label)
            }
        }
        .buttonStyle(TapStyle(onPress: model.keyFeedback))
    }

    private func face(_ look: VoicePillLook) -> some View {
        let ready = look == .ready
        return ZStack {
            switch model.pill {
            case .starting, .transcribing, .cleaning: ProgressView()
            case .listening: Image(systemName: "checkmark").foregroundStyle(Palette.icon)
            default:
                // The filled one comes over the empty one, which leaves only then, so the icon is never thinner in between.
                Image(systemName: "mic").foregroundStyle(Palette.waiting)
                    // Without Full Access nothing will load.
                    .overlay { if !ready && model.fullAccess { Shine().mask { Image(systemName: "mic") } } }
                    .opacity(ready ? 0 : 1)
                    .animation(ready ? .linear(duration: 0.01).delay(0.22) : nil, value: ready)
                Image(systemName: "mic.fill").foregroundStyle(Palette.icon)
                    .opacity(ready ? 1 : 0)
                    .animation(.easeOut(duration: 0.22), value: ready)
            }
        }
        .font(.system(size: 19))
        .frame(width: 44, height: model.metrics.tool)
        // A finger has as much room as the pill of before: the margin of the bar on one side, and some of the gap on the other.
        .contentShape(Reach(leading: model.leftHanded ? 8 : 18, trailing: model.leftHanded ? 18 : 8))
    }
}

/// The frame of a control and some room on its left and its right.
private struct Reach: Shape {
    let leading: CGFloat
    let trailing: CGFloat

    func path(in rect: CGRect) -> Path { Path(CGRect(x: rect.minX - leading, y: rect.minY, width: rect.width + leading + trailing, height: rect.height)) }
}

/// Starts a dictation: in place while the app holds the microphone, else through the app, which iOS asks for.
struct DictateLink<Label: View>: View {
    let model: KeyboardModel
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
        .accessibilityIdentifier("keyboard.mic")
    }
}

/// One faint light that crosses the microphone slowly and then rests. Nothing around it is drawn again.
private struct Shine: View {
    @State private var over = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { proxy in
            LinearGradient(colors: [.clear, .white.opacity(0.8), .clear], startPoint: .leading, endPoint: .trailing)
                .frame(width: proxy.size.width * 1.3)
                .offset(x: proxy.size.width * (over ? 1 : -1.3))
                .animation(.linear(duration: 2.4).delay(1.6).repeatForever(autoreverses: false), value: over)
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
    @AppStorage(KeyboardSetting.presetKey, store: KeyboardSetting.defaults) private var preset = ""
    @AppStorage(KeyboardSetting.readyMinutesKey, store: KeyboardSetting.defaults) private var ready = KeyboardSetting.readyDefault
    @State private var snippets: [KeyboardSnippet] = []
    @State private var presets: [[String: String]] = []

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
                Group {
                    toggle("Text Cleanup", "wand.and.sparkles", on: model.cleanup, key: KeyboardSetting.cleanupKey)
                    if UIDevice.current.userInterfaceIdiom == .phone { vibration }
                    toggle("Suggestions", "text.word.spacing", on: model.suggests, key: KeyboardSetting.suggestionsKey)
                    toggle("Auto-Correction", "textformat.abc.dottedunderline", on: model.corrects, key: KeyboardSetting.correctionKey)
                    toggle("Left-handed keyboard", "hand.point.left", on: model.leftHanded, key: KeyboardSetting.leftHandedKey)
                }
                .disabled(!model.fullAccess)
                choice("Spelling", "globe", shows: Self.name(of: model.language), id: "language") {
                    Picker("Spelling", selection: Binding(get: { model.language }, set: { model.language = $0 })) {
                        ForEach(KeyboardModel.languages, id: \.self) { Text(Self.name(of: $0)).tag($0) }
                    }
                }
                if model.fullAccess {
                    if !presets.isEmpty {
                        choice("Cleanup Preset", "text.quote", shows: presets.first { $0["id"] == preset }?["name"] ?? "App default", id: "preset") {
                            Picker("Cleanup Preset", selection: $preset) {
                                Text("App default").tag("")
                                ForEach(presets, id: \.self) { item in
                                    if let id = item["id"], let name = item["name"] { Text(name).tag(id) }
                                }
                            }
                        }
                        .disabled(!model.cleanup)
                        .overlay(alignment: .top) { Divider().padding(.leading, 38) }
                    }
                    ForEach(snippets) { snippet in
                        Button { model.controller?.insertVerbatim(snippet.text) } label: {
                            HStack(spacing: 12) {
                                icon("text.insert")
                                Text(snippet.name).foregroundStyle(Palette.label)
                                Spacer()
                            }
                            .frame(minHeight: Self.row)
                            .contentShape(Rectangle())
                        }
                        .accessibilityLabel("Insert snippet \(snippet.name)")
                        .accessibilityIdentifier("keyboard.snippet.\(snippet.id)")
                    }
                    choice("Keep microphone ready", "mic.badge.plus", shows: KeyboardSetting.readyName(ready), id: "ready") {
                        Picker("Keep microphone ready", selection: $ready) {
                            ForEach(KeyboardSetting.readyChoices, id: \.self) { Text(KeyboardSetting.readyName($0)).tag($0) }
                        }
                    }
                    .overlay(alignment: .top) { Divider().padding(.leading, 38) }
                    // The app holds the microphone: Off closes it now, and another time starts from now.
                    .onChange(of: ready) { FlowTouch.post() }
                }
                allSettings
            }
            .modifier(SettingsCard())
        }
        .scrollIndicators(.hidden)
        .scrollEdgeEffectHidden(true, for: .all)
        .scrollEdgeFade()
        .onAppear {
            guard model.fullAccess else { return }
            snippets = KeyboardSnippet.read(root: KeyboardStatus.groupRoot)
            presets = KeyboardSetting.defaults?.array(forKey: KeyboardSetting.presetsKey) as? [[String: String]] ?? []
            if !presets.contains(where: { $0["id"] == preset }) { preset = "" }
        }
    }

    private static let row: CGFloat = 50

    private func icon(_ name: String) -> some View {
        Image(systemName: name).font(.system(size: 17)).foregroundStyle(Palette.blue).frame(width: 26).accessibilityHidden(true)
    }

    private var allSettings: some View {
        Link(destination: KeyboardSetting.page) {
            HStack(spacing: 12) {
                icon("gearshape")
                Text("Open all settings").foregroundStyle(Palette.label)
                Spacer()
                Image(systemName: "arrow.up.forward").font(.system(size: 14, weight: .semibold)).foregroundStyle(.tertiary)
            }
            .frame(height: Self.row)
            .contentShape(Rectangle())
        }
        .buttonStyle(TapStyle(onPress: model.keyFeedback))
        .overlay(alignment: .top) { Divider().padding(.leading, 38) }
        .accessibilityIdentifier("keyboard.settings.all")
    }

    private static func name(of language: String) -> String { Locale.current.localizedString(forIdentifier: language) ?? language }

    /// A row that opens a menu. What is chosen takes all the room beside the title and stays on one line, which the
    /// label of a plain picker does not.
    private func choice(_ title: String, _ symbol: String, shows value: String, id: String, @ViewBuilder menu: () -> some View) -> some View {
        HStack(spacing: 12) {
            icon(symbol)
            Text(title).foregroundStyle(Palette.label).lineLimit(1).fixedSize()
            Menu { menu() } label: { ChoiceValue(text: value) }
                .accessibilityLabel(title)
                .accessibilityValue(value)
                .accessibilityIdentifier("keyboard.settings.\(id)")
        }
        .frame(height: Self.row)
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

/// The chosen value at the end of a row, on one line, with three dots when the rest of the row is too short for it.
private struct ChoiceValue: View {
    let text: String
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        HStack(spacing: 4) {
            Text(text).font(.system(size: 17)).lineLimit(1).truncationMode(.tail)
            Image(systemName: "chevron.up.chevron.down").font(.system(size: 13))
        }
        .foregroundStyle(enabled ? Palette.blue : Palette.dimInk)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
        .contentShape(Rectangle())
    }
}

/// The card of the keyboard's settings, as wide as a phone also on a tablet.
private struct SettingsCard: ViewModifier {
    func body(content: Content) -> some View {
        content
            .font(.system(size: 17))
            .padding(.horizontal, 16)
            .background(Palette.group, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
            .frame(maxWidth: 560)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity)
    }
}
