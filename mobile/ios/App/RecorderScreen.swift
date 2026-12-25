import SwiftUI

/// The page while a voice note or a meeting is recorded. It goes on when the phone locks or another app is in front.
struct RecorderScreen: View {
    let notes: NotesModel
    /// Gets the finished note, or nil when it was thrown away.
    let close: (UUID?) -> Void
    @State private var title = ""
    @State private var discarding = false
    @FocusState private var naming: Bool

    private var meeting: Bool { notes.current?.kind == .meeting }
    private var paused: Bool { notes.recorder?.paused ?? false }

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 6) {
                TextField(meeting ? "Meeting" : "Voice Note", text: $title)
                    .font(.title2.weight(.semibold))
                    .multilineTextAlignment(.center)
                    .submitLabel(.done)
                    .focused($naming)
                    .onChange(of: title) { _, title in notes.setTitle(title.trimmingCharacters(in: .whitespacesAndNewlines)) }
                    .accessibilityLabel("Title")
                    .accessibilityIdentifier("recorder.title")
                Text(meeting ? "Tell everyone that you are recording." : "It becomes text on this \(deviceKind).")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
            .padding(.top, 40)
            Spacer(minLength: 24)
            if let recorder = notes.recorder {
                VStack(spacing: 28) {
                    Clock(recorder: recorder)
                    LevelBars(recorder: recorder)
                }
            }
            Spacer(minLength: 24)
            controls
        }
        .padding(.horizontal, 24)
        .padding(.bottom, 20)
        .frame(maxWidth: 560)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(.systemBackground).onTapGesture { naming = false })
        .sensoryFeedback(.impact, trigger: paused)
        .interactiveDismissDisabled()
    }

    private var controls: some View {
        HStack(alignment: .top, spacing: 36) {
            RoundAction(title: "Delete", symbol: "trash", id: "recorder.discard") {
                // Nothing worth asking about yet.
                if (notes.recorder?.seconds ?? 0) < 3 { throwAway() } else { discarding = true }
            }
            .confirmationDialog("Delete this recording?", isPresented: $discarding, titleVisibility: .visible) {
                Button("Delete", role: .destructive, action: throwAway)
            } message: { Text("What was said is not kept.") }
            RoundAction(title: "Done", symbol: "checkmark", id: "recorder.done", size: 76, prominent: true) { close(notes.finish()) }
            RoundAction(title: paused ? "Resume" : "Pause", symbol: paused ? "record.circle" : "pause.fill", id: "recorder.pause") { notes.togglePause() }
        }
    }

    private func throwAway() {
        notes.discard()
        close(nil)
    }
}

/// A glass button with its name under it.
struct RoundAction: View {
    let title: String
    let symbol: String
    let id: String
    var size: CGFloat = 60
    var prominent = false
    let action: () -> Void

    var body: some View {
        let label = Image(systemName: symbol)
            .font(.system(size: size * 0.36, weight: .semibold))
            .contentTransition(.symbolEffect(.replace))
            .frame(width: size, height: size)
        VStack(spacing: 8) {
            Group {
                if prominent { Button(action: action) { label }.buttonStyle(.glassProminent) } else { Button(action: action) { label }.buttonStyle(.glass) }
            }
            .buttonBorderShape(.circle)
            .accessibilityLabel(title)
            .accessibilityIdentifier(id)
            Text(title).font(.footnote).foregroundStyle(.secondary).accessibilityHidden(true)
        }
        .frame(minWidth: 76)
        // The small ones stand on the middle line of the large one.
        .padding(.top, prominent ? 0 : 8)
    }
}

/// Reads the time by itself, so only this text is drawn again.
private struct Clock: View {
    let recorder: VoiceRecorder

    var body: some View {
        VStack(spacing: 6) {
            Text(clock(recorder.seconds))
                .font(.system(size: 64, weight: .light))
                .monospacedDigit()
                .foregroundStyle(recorder.paused ? Color.secondary : Color.primary)
                .accessibilityIdentifier("recorder.time")
            Text(recorder.paused ? "Paused" : "Recording")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(recorder.paused ? Color.secondary : Color.red)
        }
        .accessibilityElement(children: .combine)
    }
}

/// The last few seconds of sound, the newest at the right edge.
private struct LevelBars: View {
    let recorder: VoiceRecorder

    var body: some View {
        Canvas { context, size in
            let levels = recorder.levels, step = size.width / CGFloat(levels.count), width = min(step * 0.55, 4)
            for (index, level) in levels.enumerated() {
                let height = max(width, CGFloat(level) * size.height)
                let bar = CGRect(x: CGFloat(index) * step + (step - width) / 2, y: (size.height - height) / 2, width: width, height: height)
                context.opacity = recorder.paused ? 0.3 : 0.35 + 0.65 * Double(index) / Double(levels.count)
                context.fill(Path(roundedRect: bar, cornerRadius: width / 2), with: .color(.accentColor))
            }
        }
        .frame(height: 96)
        .accessibilityHidden(true)
    }
}
