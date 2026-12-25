import ImageIO
import SwiftUI
import UIKit

/// The GIFs: what is popular now, or what was found. Off until the user says yes.
struct GifPanel: View {
    let model: KeyboardModel

    var body: some View {
        let row = model.metrics.board == .phone || model.metrics.board == .phoneWide ? model.metrics.row : 60
        VStack(spacing: 0) {
            Group {
                if !model.fullAccess { note("GIF search needs Full Access: \(KeyboardSetting.accessPath).").multilineTextAlignment(.center).padding(.horizontal, 16) }
                else if !model.gifsAllowed { offer } else if model.gifs.gifs.isEmpty, let problem = model.gifs.problem { trouble(problem) }
                else if model.gifs.gifs.isEmpty, !model.gifs.loading, !model.gifs.words.isEmpty { note("No GIFs Found") }
                else { grid }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay(alignment: .bottom) { if model.gifs.copied != nil { CopiedNote().padding(.bottom, 6) } }
            BottomRow(model: model).frame(height: row)
        }
        .task(id: model.gifsAllowed) { if model.gifsAllowed { model.gifs.show(model.gifs.words) } }
        .task { model.emoji.open() }
    }

    /// Two columns or more, filled in turn, so each GIF keeps its shape.
    private var grid: some View {
        GeometryReader { proxy in
            let count = max(3, Int(proxy.size.width / 150))
            let width = (proxy.size.width - 4 * CGFloat(count + 1)) / CGFloat(count)
            ScrollView {
                HStack(alignment: .top, spacing: 4) {
                    ForEach(0..<count, id: \.self) { column in
                        LazyVStack(spacing: 4) {
                            if model.gifs.gifs.isEmpty {
                                ForEach(0..<4, id: \.self) { Palette.field.frame(height: width / [1.3, 0.9, 1.6, 1.1][($0 + column) % 4]).clipShape(.rect(cornerRadius: 8)) }
                            }
                            ForEach(Array(model.gifs.gifs.enumerated()).filter { $0.offset % count == column }, id: \.element.id) { index, gif in
                                GifTile(model: model, gif: gif)
                                    .frame(width: width, height: width / gif.ratio)
                                    .onAppear { if index >= model.gifs.gifs.count - 8 { model.gifs.next() } }
                            }
                        }
                    }
                }
                .padding(4)
            }
            .scrollIndicators(.hidden)
            .scrollEdgeEffectHidden(true, for: .all)
            .scrollEdgeFade()
        }
    }

    private var offer: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                Text(KeyboardSetting.gifsNotice).font(.system(size: 14)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                Button { model.set(true, for: KeyboardSetting.gifsKey) } label: {
                    Text("Turn On GIF Search")
                        .font(.system(size: 17, weight: .semibold)).foregroundStyle(.white)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(Palette.action, in: Capsule())
                }
                .buttonStyle(TapStyle(onPress: model.keyFeedback))
                .accessibilityIdentifier("keyboard.gifs.allow")
            }
            .frame(maxWidth: 480)
            .padding(16)
            .frame(maxWidth: .infinity)
        }
        .scrollEdgeEffectHidden(true, for: .all)
    }

    private func note(_ text: String) -> some View { Text(text).font(.system(size: 15)).foregroundStyle(.secondary) }

    private func trouble(_ text: String) -> some View {
        VStack(spacing: 6) {
            note(text).multilineTextAlignment(.center)
            Button("Try Again", action: model.gifs.again).font(.system(size: 15, weight: .semibold)).frame(minHeight: 44)
        }
        .padding(.horizontal, 16)
    }
}

/// The same in one row over the letters, while the search is typed.
struct GifStrip: View {
    let model: KeyboardModel

    var body: some View {
        ZStack {
            if model.gifs.gifs.isEmpty, !model.gifs.loading {
                Text(model.fullAccess ? model.gifs.problem ?? "No GIFs Found" : "GIF search needs Full Access: \(KeyboardSetting.accessPath).").font(.system(size: 15)).foregroundStyle(.secondary).multilineTextAlignment(.center).padding(.horizontal, 16)
            } else {
                ScrollView(.horizontal) {
                    LazyHStack(spacing: 4) {
                        if model.gifs.gifs.isEmpty {
                            ForEach(0..<6, id: \.self) { _ in Palette.field.frame(width: 110).clipShape(.rect(cornerRadius: 8)) }
                        }
                        ForEach(model.gifs.gifs) { gif in
                            GifTile(model: model, gif: gif).aspectRatio(gif.ratio, contentMode: .fit)
                        }
                    }
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
                }
                .scrollIndicators(.hidden)
                .scrollEdgeEffectHidden(true, for: .all)
                .scrollEdgeFade()
            }
            if model.gifs.copied != nil { CopiedNote() }
        }
        .onChange(of: model.query) { _, words in if let words { model.gifs.show(words, after: .milliseconds(250)) } }
    }
}

private struct CopiedNote: View {
    var body: some View {
        Label("GIF copied. Hold the text field and tap Paste.", systemImage: "doc.on.clipboard")
            .font(.system(size: 14, weight: .medium))
            .padding(.horizontal, 14)
            .frame(minHeight: 36)
            .glassEffect(.regular, in: Capsule())
            .padding(.horizontal, 8)
            .accessibilityIdentifier("keyboard.gif.copied")
    }
}

private struct GifTile: View {
    let model: KeyboardModel
    let gif: Gif
    @State private var data: Data?

    var body: some View {
        Button { Task { await model.gifs.copy(gif) } } label: {
            Palette.field
                .overlay { if let data { MovingPicture(data: data) } }
                .clipShape(.rect(cornerRadius: 8))
                .overlay { if model.gifs.copied == gif.id { RoundedRectangle(cornerRadius: 8).strokeBorder(Palette.blue, lineWidth: 3) } }
        }
        .buttonStyle(TapStyle(onPress: model.keyFeedback))
        .task { if data == nil { data = await model.gifs.preview(gif) } }
        .onDisappear { data = nil }
        .accessibilityLabel(gif.title.isEmpty ? "GIF" : gif.title)
        .accessibilityHint("Copies the GIF")
    }
}

/// Plays a GIF or WebP one frame at a time, so a grid of them fits the little memory of a keyboard.
private struct MovingPicture: UIViewRepresentable {
    let data: Data

    func makeUIView(context: Context) -> Player { Player() }
    func updateUIView(_ view: Player, context: Context) { view.play(data) }
    static func dismantleUIView(_ view: Player, coordinator: ()) { view.stop() }

    final class Player: UIView {
        private var data: Data?
        private var run = 0

        func play(_ next: Data) {
            guard next != data else { return }
            data = next
            run += 1
            let mine = run
            layer.contentsGravity = .resizeAspectFill
            clipsToBounds = true
            let options = UIAccessibility.isReduceMotionEnabled ? [kCGImageAnimationLoopCount: 1] as CFDictionary : nil
            CGAnimateImageDataWithBlock(next as CFData, options) { [weak self] _, image, stop in
                MainActor.assumeIsolated {
                    guard let self, self.run == mine else { stop.pointee = true; return }
                    self.layer.contents = image
                }
            }
        }

        func stop() {
            run += 1
            data = nil
        }
    }
}
