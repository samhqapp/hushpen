@preconcurrency import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

@main
struct HushpenActivityBundle: WidgetBundle {
    var body: some Widget { PhoneLiveActivity() }
}

struct PhoneLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: PhoneActivityAttributes.self) { context in
            LockScreenView(kind: context.attributes.kind(in: context.state), state: context.state)
                .padding(16)
        } dynamicIsland: { context in
            let kind = context.attributes.kind(in: context.state), state = context.state
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    PhaseGlyph(kind: kind).font(.title2).padding(.leading, 6)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    PhaseClock(state: state)
                        .font(.title3.weight(.semibold))
                        .frame(width: 76, alignment: .trailing)
                        .padding(.trailing, 6)
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(PhaseText.title(kind, state.phase)).font(.headline)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    if PhaseText.controls(kind) {
                        Controls(kind: kind, state: state).padding(.top, 6)
                    } else {
                        Text(PhaseText.detail(kind, state))
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                            .padding(.top, 2)
                    }
                }
            } compactLeading: {
                PhaseGlyph(kind: kind)
            } compactTrailing: {
                PhaseClock(state: state)
                    .font(.footnote.weight(.semibold))
                    .frame(width: 44, alignment: .trailing)
            } minimal: {
                PhaseGlyph(kind: kind)
            }
            .keylineTint(PhaseText.blue)
        }
    }
}

private enum PhaseText {
    static let blue = Color(red: 0.039, green: 0.518, blue: 1)
    static let orange = Color(red: 1, green: 0.624, blue: 0.039)

    static func title(_ kind: PhoneActivityAttributes.Kind, _ phase: String) -> String {
        switch (kind, phase) {
        case (.ready, _): "Microphone ready"
        case (_, "paused"): "Paused"
        case (.note, _): "Voice note"
        case (.meeting, _): "Meeting"
        case (_, "transcribing"): "Transcribing"
        case (_, "cleaning"): "Cleaning up"
        default: "Listening"
        }
    }

    static func detail(_ kind: PhoneActivityAttributes.Kind, _ state: PhoneActivityAttributes.ContentState) -> String {
        switch (kind, state.phase) {
        case (.ready, _): "Tap the microphone in the keyboard to dictate."
        case (.note, _), (.meeting, _): state.phase == "paused" ? "Nothing is recorded now." : "Recording on this device."
        case (_, "transcribing"): "Hushpen is turning your speech into text."
        case (_, "cleaning"): "Hushpen is cleaning up your text."
        default: "Tap the check mark in the keyboard to insert."
        }
    }

    static func controls(_ kind: PhoneActivityAttributes.Kind) -> Bool { kind != .dictation }
}

private struct PhaseGlyph: View {
    let kind: PhoneActivityAttributes.Kind

    var body: some View {
        Image(systemName: symbol)
            .foregroundStyle(PhaseText.blue)
            .accessibilityHidden(true)
    }

    private var symbol: String {
        switch kind {
        case .dictation: "waveform"
        case .note: "mic.fill"
        case .meeting: "person.2.fill"
        case .ready: "mic.badge.plus"
        }
    }
}

/// The buttons under a recording, and the one that closes a waiting microphone.
private struct Controls: View {
    let kind: PhoneActivityAttributes.Kind
    let state: PhoneActivityAttributes.ContentState

    var body: some View {
        HStack(spacing: 12) {
            if kind != .ready {
                let paused = state.phase == "paused"
                Button(intent: ActivityButton(.pause)) {
                    Label(paused ? "Resume" : "Pause", systemImage: paused ? "record.circle" : "pause.fill").frame(maxWidth: .infinity)
                }
                .tint(.secondary)
            }
            Button(intent: ActivityButton(.stop)) {
                Label(kind == .ready ? "Turn off" : "Done", systemImage: kind == .ready ? "mic.slash.fill" : "checkmark").frame(maxWidth: .infinity)
            }
            .tint(PhaseText.blue)
        }
        .font(.subheadline.weight(.semibold))
        .buttonStyle(.bordered)
        .buttonBorderShape(.capsule)
    }
}

/// The elapsed time while the microphone listens. The system draws it, so the app never wakes to update it.
/// The range ends at a fixed time: an open end makes the text reserve room for many digits, and the
/// compact island then clips "0:04" to "0:0".
private struct PhaseClock: View {
    let state: PhoneActivityAttributes.ContentState

    var body: some View {
        // No cross-fade between them: the fade left half of the old time ("0:0") under the dots.
        Group {
            if let since = state.since {
                let hours = Date().timeIntervalSince(since) >= 3600
                Text(timerInterval: since...since.addingTimeInterval(hours ? 4 * 3600 : 59 * 60 + 59), pauseTime: nil, countsDown: false, showsHours: hours)
                    .monospacedDigit()
                    .foregroundStyle(PhaseText.orange)
                    .multilineTextAlignment(.trailing)
                    .transition(.identity)
            } else if let held = state.held {
                Text(Duration.seconds(held).formatted(.time(pattern: held >= 3600 ? .hourMinuteSecond : .minuteSecond)))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .transition(.identity)
            } else if let until = state.until {
                Text(timerInterval: Date()...max(until, Date()), countsDown: true, showsHours: false)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.trailing)
                    .transition(.identity)
            } else {
                Image(systemName: "ellipsis")
                    .foregroundStyle(.secondary)
                    .accessibilityLabel("Working")
                    .transition(.identity)
            }
        }
        .transaction { $0.animation = nil }
    }
}

private struct LockScreenView: View {
    let kind: PhoneActivityAttributes.Kind
    let state: PhoneActivityAttributes.ContentState

    var body: some View {
        VStack(spacing: 14) {
            HStack(spacing: 14) {
                PhaseGlyph(kind: kind)
                    .font(.title2)
                    .frame(width: 44, height: 44)
                    .background(PhaseText.blue.opacity(0.18), in: Circle())
                VStack(alignment: .leading, spacing: 2) {
                    Text(PhaseText.title(kind, state.phase)).font(.headline)
                    Text(PhaseText.detail(kind, state)).font(.subheadline).foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                // A timer text reserves room for many digits; a fixed slot keeps the wording from wrapping.
                PhaseClock(state: state)
                    .font(.title3.weight(.semibold))
                    .frame(width: 76, alignment: .trailing)
            }
            if PhaseText.controls(kind) { Controls(kind: kind, state: state) }
        }
    }
}
