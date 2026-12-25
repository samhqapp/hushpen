import SwiftUI
import UIKit

/// The switches one changes often, as large tiles on one page.
struct QuickSettingsScreen: View {
    let settings: SettingsModel
    let onboarding: OnboardingModel
    let speechName: String?
    let showModels: () -> Void
    @AppStorage(KeyboardSetting.suggestionsKey, store: KeyboardSetting.defaults) private var suggestions = true
    @AppStorage(KeyboardSetting.correctionKey, store: KeyboardSetting.defaults) private var correction = true
    @AppStorage(KeyboardSetting.leftHandedKey, store: KeyboardSetting.defaults) private var leftHanded = false
    @AppStorage(NotesModel.findNotesKey) private var findNotes = true
    @Environment(\.dismiss) private var dismiss

    private static let columns = [GridItem(.adaptive(minimum: 150), spacing: 12)]

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Button(action: showModels) { CardRow(title: "Speech model", symbol: "waveform", value: speechName ?? "Download") }
                        .buttonStyle(CardPress())
                        .accessibilityIdentifier("quick.models")
                    LazyVGrid(columns: Self.columns, spacing: 12) {
                        Tile(title: "Text Cleanup", symbol: "sparkles", id: "cleanup", isOn: Binding(get: { settings.cleanupEnabled }, set: { on in Task { await settings.setCleanup(on) } }))
                            .disabled(settings.busy)
                        Tile(title: "Save Spoken Notes", symbol: "note.text", id: "findNotes", isOn: $findNotes)
                    }
                    if !settings.notice.isEmpty { NoticeRow(text: settings.notice) { settings.notice = "" }.card() }
                    ReadyPicker().card()
                    if !onboarding.fullAccess {
                        Button(action: onboarding.openSettings) {
                            CardRow(title: "Allow Full Access", symbol: "lock.open", detail: "The switches below work after you allow it for the Hushpen keyboard.")
                        }
                        .buttonStyle(CardPress())
                        .accessibilityIdentifier("quick.fullAccess")
                    }
                    // An iPad has no motor.
                    if UIDevice.current.userInterfaceIdiom == .phone { VibrationPicker().card() }
                    LazyVGrid(columns: Self.columns, spacing: 12) {
                        Tile(title: "Suggestions", symbol: "text.bubble", id: "suggestions", isOn: $suggestions)
                        Tile(title: "Auto-Correction", symbol: "textformat.abc.dottedunderline", id: "correction", isOn: $correction)
                        Tile(title: "Left-handed keyboard", symbol: "hand.point.left", id: "leftHanded", isOn: $leftHanded)
                    }
                }
                .padding(16)
            }
            .scrollEdgeFade()
            .background(Color(.systemGroupedBackground))
            .navigationTitle("Quick Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done", systemImage: "checkmark") { dismiss() }.accessibilityIdentifier("quick.done") }
            }
        }
        .presentationDetents([.large])
    }
}

/// A switch the size of a card. On is filled, as in Control Center.
private struct Tile: View {
    let title: String
    let symbol: String
    let id: String
    @Binding var isOn: Bool

    var body: some View {
        Button { isOn.toggle() } label: {
            VStack(alignment: .leading, spacing: 14) {
                Image(systemName: symbol)
                    .font(.headline)
                    .foregroundStyle(isOn ? Color.white : Color.secondary)
                    .frame(width: 40, height: 40)
                    .background(isOn ? AnyShapeStyle(.tint) : AnyShapeStyle(Color(.tertiarySystemFill)), in: Circle())
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.headline).foregroundStyle(Color.primary)
                    Text(isOn ? "On" : "Off").font(.subheadline).foregroundStyle(Color.secondary)
                }
            }
            // As tall as its neighbor when only one of the titles takes two lines.
            .card(fill: true)
            .contentShape(Rectangle())
        }
        .buttonStyle(CardPress())
        .animation(.snappy(duration: 0.2), value: isOn)
        .sensoryFeedback(.selection, trigger: isOn)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(isOn ? "On" : "Off")
        .accessibilityAddTraits(.isToggle)
        .accessibilityAction { isOn.toggle() }
        .accessibilityIdentifier("quick.\(id)")
    }
}

/// How hard the keys of the keyboard tap.
struct VibrationPicker: View {
    @AppStorage(KeyboardSetting.hapticsKey, store: KeyboardSetting.defaults) private var strength = KeyboardSetting.haptics

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            RowTitle(title: "Vibration", symbol: "iphone.radiowaves.left.and.right")
            Picker("Vibration", selection: $strength) {
                ForEach(HapticStrength.allCases, id: \.self) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .accessibilityIdentifier("settings.haptics")
        }
    }
}

/// How long the microphone stays ready after its last use.
struct ReadyPicker: View {
    @AppStorage(KeyboardSetting.readyMinutesKey, store: KeyboardSetting.defaults) private var minutes = KeyboardSetting.readyDefault

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            RowTitle(title: "Keep microphone ready", symbol: "mic.badge.plus")
            Picker("Keep microphone ready", selection: $minutes) {
                ForEach(KeyboardSetting.readyChoices, id: \.self) { Text($0 == 0 ? "Off" : $0 == 60 ? "1 hour" : "\($0) min").tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .accessibilityIdentifier("settings.ready")
            Text("After a dictation, the next one starts from the keyboard without opening Hushpen. Typing with the Hushpen keyboard or dictating starts the time again. The orange dot stays on until the time is over. Nothing is recorded while it waits. Choose Off to turn the waiting microphone off now.")
                .font(.footnote).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }
}
