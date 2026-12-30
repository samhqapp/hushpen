import AVFoundation
import SwiftUI

/// The page the keyboard opens to record. The user then goes back to the app they were typing in.
struct DictationScreen: View {
    let model: DictationModel
    let close: () -> Void
    let showModels: () -> Void
    @State private var copied = false

    var body: some View {
        VStack(spacing: 0) {
            if model.state == "listening" {
                ListeningPage(model: model)
            } else {
                ScrollView {
                    VStack(spacing: 18) {
                        hero.padding(.top, 56)
                        Text(title)
                            .font(.title2.weight(.semibold))
                            .accessibilityIdentifier("dictation.state")
                        subtitle
                        // Above the text: a long one would push it off the screen.
                        if model.cleansSelection { notice }
                        if !model.result.isEmpty { result.padding(.top, 6) }
                        if !model.cleansSelection { notice }
                    }
                    .padding(.horizontal, 24)
                    .frame(maxWidth: 520)
                    .frame(maxWidth: .infinity)
                }
                .scrollBounceBehavior(.basedOnSize)
                .scrollEdgeFade()
            }
            // The listening page has its own way out; the keyboard's pill ends the take.
            if model.state != "listening" { controls.padding(.vertical, 20) }
        }
        .background(Color(.systemBackground))
    }

    @ViewBuilder private var notice: some View {
        if !model.notice.isEmpty {
            Text(model.notice)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .accessibilityIdentifier("dictation.notice")
        }
    }

    private var title: String {
        switch model.state {
        case _ where model.needsModel: model.cleansSelection ? "No Cleanup Model" : "No Speech Model"
        case "listening": "Listening"
        case "transcribing": "Transcribing"
        case "cleaning": "Cleaning up"
        case "done": "Done"
        case "cancelled": "Cancelled"
        case _ where model.cleansSelection: model.notice.isEmpty ? "Cancelled" : "Not cleaned up"
        default: "Not listening"
        }
    }

    @ViewBuilder private var hero: some View {
        switch model.state {
        case _ where model.needsModel:
            Image(systemName: "shippingbox").font(.system(size: 80)).foregroundStyle(.secondary).accessibilityHidden(true)
        case "transcribing", "cleaning": WaveGlyph(size: 96, style: .working).foregroundStyle(.tint)
        case "done":
            Image(systemName: "checkmark.circle.fill").font(.system(size: 80)).foregroundStyle(.green).accessibilityHidden(true)
        case "cancelled":
            Image(systemName: "xmark.circle").font(.system(size: 80)).foregroundStyle(.secondary).accessibilityHidden(true)
        default:
            Image(systemName: !model.notice.isEmpty ? "exclamationmark.triangle.fill" : model.cleansSelection ? "xmark.circle" : "waveform")
                .font(.system(size: 80))
                .foregroundStyle(model.notice.isEmpty ? Color.secondary : Color.orange)
                .accessibilityHidden(true)
        }
    }

    @ViewBuilder private var subtitle: some View {
        switch model.state {
        case _ where model.needsModel:
            Text(model.cleansSelection ? "Download one to clean up text on this \(deviceKind)." : "Download one to turn your speech into text on this \(deviceKind).").subtitleStyle()
        case "transcribing": Text("Turning your speech into text on this \(deviceKind).").subtitleStyle()
        case "cleaning": Text(model.cleansSelection ? "Cleaning up the text you selected." : "Cleaning up the text.").subtitleStyle()
        case "done": Text(model.cleansSelection && model.result.isEmpty ? "The text you selected is unchanged." : "Your text is ready.").subtitleStyle()
        case "cancelled": Text("Tap Recover to turn the cancelled recording into text.").subtitleStyle()
        case _ where model.cleansSelection: Text(model.notice.isEmpty ? "The text you selected is unchanged." : "Go back to your app and try again. A shorter text can help.").subtitleStyle()
        case _ where microphoneDenied: Text("After you allow the microphone, start again from the Hushpen keyboard.").subtitleStyle()
        default: Text("Start again from the Hushpen keyboard.").subtitleStyle()
        }
    }

    private var result: some View {
        Text(model.result)
            .font(.body)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
            .background(Color(.secondarySystemFill), in: RoundedRectangle(cornerRadius: 20, style: .continuous))
            .textSelection(.enabled)
            .accessibilityIdentifier("dictation.result")
    }

    @ViewBuilder private var controls: some View {
        HStack(alignment: .top, spacing: 44) {
            if model.busy {
                action("Cancel", symbol: "xmark", id: "dictation.cancel") { model.cancel() }
            } else if model.recoverable {
                action("Close", symbol: "xmark", id: "dictation.close", action: close)
                action("Recover", symbol: "arrow.uturn.backward", id: "dictation.recover", prominent: true) { model.recover() }
            } else if model.needsModel {
                action("Close", symbol: "xmark", id: "dictation.close", action: close)
                action("Models", symbol: "arrow.down", id: "dictation.models", prominent: true, action: showModels)
            } else if model.state == "done" {
                if !model.result.isEmpty { action(copied ? "Copied" : "Copy", symbol: copied ? "checkmark" : "doc.on.doc", id: "dictation.copy", action: copy) }
                action("Close", symbol: "xmark", id: "dictation.close", prominent: true, action: close)
            } else {
                action("Close", symbol: "xmark", id: "dictation.close", action: close)
                if microphoneDenied && !model.cleansSelection { action("Open Settings", symbol: "gear", id: "dictation.settings", prominent: true, action: openSystemSettings) }
            }
        }
    }

    private var microphoneDenied: Bool { AVAudioApplication.shared.recordPermission == .denied }

    private func copy() {
        UIPasteboard.general.string = model.result
        copied = true
        Task { try? await Task.sleep(for: .seconds(1.5)); copied = false }
    }

    private func action(_ title: String, symbol: String, id: String, prominent: Bool = false, action: @escaping () -> Void) -> some View {
        let label = Image(systemName: symbol)
            .font(.title.weight(.semibold))
            .frame(width: 64, height: 64)
        return VStack(spacing: 8) {
            Group {
                if prominent {
                    Button(action: action) { label }.buttonStyle(.glassProminent)
                } else {
                    Button(action: action) { label }.buttonStyle(.glass)
                }
            }
            .buttonBorderShape(.circle)
            .accessibilityLabel(title)
            .accessibilityIdentifier(id)
            Text(title).font(.footnote).foregroundStyle(.secondary).accessibilityHidden(true)
        }
    }
}

/// What the keyboard opens: the microphone is live, and how to go back. iOS gives an app no way to return to the one
/// before it, so the page asks for one swipe and shows it where it happens.
private struct ListeningPage: View {
    let model: DictationModel
    @State private var level = 0.0
    @State private var levels: FlowLevel.Observer?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Spacer()
                Button("Cancel", systemImage: "xmark") { model.cancel() }
                    .labelStyle(.iconOnly)
                    .font(.headline)
                    .buttonStyle(.glass)
                    .buttonBorderShape(.circle)
                    .controlSize(.large)
                    .accessibilityIdentifier("dictation.cancel")
            }
            .padding(.horizontal, 20)
            .padding(.top, 8)
            Spacer(minLength: 24)
            Waveform(level: level, bar: 5, gap: 5)
                .foregroundStyle(.tint)
                .frame(maxWidth: 300, maxHeight: 120)
                .padding(.horizontal, 32)
            VStack(spacing: 4) {
                Text("Listening")
                    .font(.largeTitle.bold())
                    .accessibilityIdentifier("dictation.state")
                Text(model.listeningSince, style: .timer)
                    .font(.title3.monospacedDigit())
                    .foregroundStyle(.secondary)
            }
            .padding(.top, 28)
            Spacer(minLength: 24)
            VStack(spacing: 6) {
                Text("Go back and keep talking").font(.title3.weight(.semibold))
                Text(model.notice.isEmpty ? "Swipe right along the bottom edge. Your text goes in at the cursor." : model.notice)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("dictation.notice")
            }
            .multilineTextAlignment(.center)
            .padding(.horizontal, 32)
            SwipeCue().padding(.top, 28).padding(.bottom, 12)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onAppear { levels = try? FlowLevel.Observer { value in MainActor.assumeIsolated { level = value } } }
    }
}

/// A finger that slides right over the home bar. With Reduce Motion an arrow stands there.
private struct SwipeCue: View {
    private struct Finger { var x = 0.0, opacity = 0.0 }
    private nonisolated static let length: CGFloat = 200, size: CGFloat = 34
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack(alignment: .leading) {
            Capsule().fill(.primary).frame(width: 140, height: 5).frame(width: Self.length)
            if reduceMotion {
                Image(systemName: "arrow.right").font(.title2.weight(.semibold)).foregroundStyle(.tint).frame(width: Self.length).offset(y: -20)
            } else {
                Color.clear.keyframeAnimator(initialValue: Finger(), repeating: true) { _, finger in
                    Circle().fill(.tint.opacity(0.45)).frame(width: Self.size, height: Self.size)
                        .offset(x: finger.x)
                        .opacity(finger.opacity)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } keyframes: { _ in
                    KeyframeTrack(\.x) {
                        LinearKeyframe(0, duration: 0.35)
                        CubicKeyframe(Self.length - Self.size, duration: 0.75)
                        LinearKeyframe(Self.length - Self.size, duration: 0.9)
                    }
                    KeyframeTrack(\.opacity) {
                        LinearKeyframe(1, duration: 0.25)
                        LinearKeyframe(1, duration: 0.85)
                        LinearKeyframe(0, duration: 0.3)
                        LinearKeyframe(0, duration: 0.6)
                    }
                }
            }
        }
        .frame(width: Self.length, height: Self.size)
        .accessibilityHidden(true)
    }
}

private extension Text {
    func subtitleStyle() -> some View {
        font(.body).foregroundStyle(.secondary).multilineTextAlignment(.center)
    }
}
