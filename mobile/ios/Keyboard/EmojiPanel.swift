import SwiftUI
import UIKit

/// Apple's emoji panel: the sections side by side under their titles, and the categories along the bottom.
struct EmojiPanel: View {
    let model: KeyboardModel
    @State private var section: String?
    @State private var toning: Emoji?

    var body: some View {
        let pad = model.metrics.isPad
        let row = model.metrics.board == .padFull || model.metrics.board == .padWide ? 60 : model.metrics.row
        VStack(spacing: 0) {
            GeometryReader { proxy in
                let title: CGFloat = pad ? 28 : 21
                let rows = max(2, Int(((proxy.size.height - title) / (pad ? 58 : 39)).rounded()))
                let cell = (proxy.size.height - title) / CGFloat(rows)
                grid(rows: rows, cell: cell, title: title, width: pad ? cell * 1.05 : cell * 1.17)
            }
            .overlay { if let toning { tones(toning) } }
            BottomRow(model: model, section: section, jump: { section = $0 }).frame(height: row)
        }
    }

    private func grid(rows: Int, cell: CGFloat, title: CGFloat, width: CGFloat) -> some View {
        ScrollView(.horizontal) {
            LazyHStack(alignment: .top, spacing: model.metrics.isPad ? 28 : 14) {
                ForEach(model.emoji.sections) { part in
                    // The title counts for the width, so the next one never lands on it when a section holds few emoji.
                    VStack(alignment: .leading, spacing: 0) {
                        Text(part.title.uppercased())
                            .font(.system(size: model.metrics.isPad ? 15 : 12, weight: .semibold))
                            .foregroundStyle(Palette.title)
                            .fixedSize()
                            .padding(.leading, 6)
                            .padding(.top, 3)
                            .frame(height: title, alignment: .topLeading)
                            .accessibilityAddTraits(.isHeader)
                        LazyHGrid(rows: Array(repeating: GridItem(.fixed(cell), spacing: 0), count: rows), spacing: 0) {
                            ForEach(part.emoji, id: \.text) { emoji in
                                EmojiCell(text: model.emoji.shown(emoji), size: cell * 0.78, width: width, height: cell, tap: { pick(model.emoji.shown(emoji)) }, hold: {
                                    guard !emoji.toned.isEmpty else { return }
                                    model.controller?.tick()
                                    toning = emoji
                                })
                            }
                        }
                    }
                    .id(part.id)
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, 6)
        }
        .scrollPosition(id: $section, anchor: .leading)
        .scrollIndicators(.hidden)
        .scrollEdgeEffectHidden(true, for: .all)
        .scrollEdgeFade()
    }

    private func pick(_ text: String) {
        model.keyFeedback()
        model.controller?.type(text)
        model.emoji.use(text)
    }

    /// The skin tones of a held emoji. The one that is picked stays its look.
    private func tones(_ emoji: Emoji) -> some View {
        ZStack {
            Color.black.opacity(0.001).contentShape(Rectangle()).onTapGesture { toning = nil }.accessibilityHidden(true)
            HStack(spacing: 0) {
                ForEach(emoji.variants, id: \.self) { text in
                    EmojiCell(text: text, size: 32, width: 50, height: 54, tap: {
                        model.emoji.setTone(text, of: emoji)
                        pick(text)
                        toning = nil
                    })
                }
            }
            .padding(.horizontal, 8)
            .background(Palette.popup, in: RoundedRectangle(cornerRadius: 21, style: .continuous))
            .shadow(color: Palette.popupShadow, radius: 9, y: 4)
        }
        .transition(.opacity)
    }
}

struct EmojiCell: View {
    let text: String
    let size: CGFloat
    let width: CGFloat
    let height: CGFloat
    let tap: () -> Void
    var hold: () -> Void = {}

    var body: some View {
        Text(text)
            .font(.system(size: size))
            .frame(width: width, height: height)
            .contentShape(Rectangle())
            .onTapGesture(perform: tap)
            .onLongPressGesture(minimumDuration: 0.4, perform: hold)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { tap() }
            .accessibilityIdentifier("keyboard.emoji.\(text)")
    }
}

/// ABC, the categories, and delete. The GIFs stand first, once this build can search them.
struct BottomRow: View {
    let model: KeyboardModel
    var section: String?
    var jump: (String) -> Void = { _ in }

    var body: some View {
        HStack(spacing: 0) {
            Button { model.open(.keys) } label: {
                Text("ABC").font(.system(size: 16)).foregroundStyle(Palette.label).frame(width: 52).frame(maxHeight: .infinity).contentShape(Rectangle())
            }
            .accessibilityIdentifier("keyboard.letters")
            HStack(spacing: 0) {
                if model.gifs.search != nil {
                    tab(on: model.panel == .gifs, label: "GIFs", id: "keyboard.gifs", action: { model.open(.gifs) }) {
                        Text("GIF").font(.system(size: 11, weight: .bold))
                    }
                }
                ForEach(model.emoji.sections) { part in
                    tab(on: model.panel == .emoji && (section ?? model.emoji.sections.first?.id) == part.id, label: part.title, id: "keyboard.section.\(part.title)", action: {
                        if model.panel != .emoji { model.open(.emoji) }
                        jump(part.id)
                    }) { Image(systemName: part.icon).font(.system(size: model.metrics.isPad ? 20 : 16)) }
                }
            }
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity)
            RepeatingDelete(model: model)
        }
        .buttonStyle(TapStyle(onPress: model.keyFeedback))
        .padding(.horizontal, model.metrics.side)
    }

    private func tab<Icon: View>(on: Bool, label: String, id: String, action: @escaping () -> Void, @ViewBuilder icon: () -> Icon) -> some View {
        Button(action: action) {
            icon()
                .foregroundStyle(on ? Palette.label : Palette.otherTab)
                .frame(width: 30, height: 30)
                .background(on ? Palette.tab : .clear, in: Circle())
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(label)
        .accessibilityIdentifier(id)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// Delete under the emoji. It repeats while it is held, as the key does.
private struct RepeatingDelete: View {
    let model: KeyboardModel
    @State private var held = false

    var body: some View {
        Image(systemName: held ? "delete.left.fill" : "delete.left")
            .font(.system(size: 19))
            .foregroundStyle(Palette.label)
            .frame(width: 52)
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { _ in held = true }.onEnded { _ in held = false })
            .task(id: held) {
                guard held else { return }
                delete()
                try? await Task.sleep(for: .seconds(BackspaceRepeat.startDelay))
                while !Task.isCancelled {
                    delete()
                    try? await Task.sleep(for: .seconds(BackspaceRepeat.interval(afterRepeats: 0)))
                }
            }
            .accessibilityLabel("Delete")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { delete() }
            .accessibilityIdentifier("keyboard.backspace")
    }

    private func delete() {
        model.keyFeedback()
        model.controller?.backspace()
    }
}

/// One row over the letters while a search is typed: the emoji that were found, or the GIFs.
struct SearchResults: View {
    let model: KeyboardModel

    var body: some View {
        Group {
            if model.panel == .gifs {
                GifStrip(model: model)
            } else {
                let found = model.emoji.find(model.query ?? "")
                if found.isEmpty, model.query?.isEmpty == false {
                    Text("No Emoji Found").font(.system(size: 15)).foregroundStyle(.secondary)
                } else {
                    ScrollView(.horizontal) {
                        LazyHStack(spacing: 0) {
                            ForEach(found, id: \.text) { emoji in
                                EmojiCell(text: model.emoji.shown(emoji), size: 33, width: 47, height: 46, tap: {
                                    model.keyFeedback()
                                    model.controller?.type(model.emoji.shown(emoji))
                                    model.emoji.use(model.emoji.shown(emoji))
                                })
                            }
                        }
                        .padding(.horizontal, 6)
                    }
                    .scrollIndicators(.hidden)
                    .scrollEdgeEffectHidden(true, for: .all)
                    .scrollEdgeFade()
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
