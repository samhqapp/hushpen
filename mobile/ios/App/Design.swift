import SwiftUI
import UIKit

/// "iPhone" or "iPad": what the app runs on, for text that says "this iPhone".
@MainActor var deviceKind: String { UIDevice.current.model }

extension ShapeStyle where Self == Color {
    /// The coral red of samhq, for a button that stops something.
    static var coral: Color {
        Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? UIColor(red: 0.933, green: 0.357, blue: 0.314, alpha: 1) : UIColor(red: 0.878, green: 0.286, blue: 0.243, alpha: 1) })
    }
}

/// A list title with an accent symbol, like a row in the system Settings app, and a line of detail under it.
struct RowTitle: View {
    let title: String
    let symbol: String
    var detail: String?

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                if let detail { Text(detail).font(.subheadline).foregroundStyle(.secondary) }
            }
        } icon: {
            Image(systemName: symbol).foregroundStyle(.tint)
        }
    }
}

/// A title and a quiet reading on the right, for rows that only state a fact.
struct Reading: View {
    let title: String
    let symbol: String?
    let value: String

    var body: some View {
        LabeledContent {
            Text(value).foregroundStyle(.secondary)
        } label: {
            if let symbol { RowTitle(title: title, symbol: symbol) } else { Text(title) }
        }
    }
}

struct ReadyMark: View {
    var label = "Ready"

    var body: some View {
        Image(systemName: "checkmark.circle.fill")
            .foregroundStyle(.green)
            .accessibilityLabel(label)
    }
}

/// A message with this text gets a button that opens the switch it is about.
let microphoneOffNotice = "Allow the microphone in Settings."

/// The page of Hushpen in the Settings app.
@MainActor func openSystemSettings() {
    guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
    UIApplication.shared.open(url)
}

/// One line of help or trouble at the top of a list.
struct NoticeRow: View {
    let text: String
    /// Takes the message away. Nil where it goes by itself.
    var close: (() -> Void)?

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            VStack(alignment: .leading, spacing: 0) {
                Label {
                    Text(text).font(.subheadline)
                } icon: {
                    Image(systemName: "exclamationmark.circle.fill").foregroundStyle(.orange)
                }
                if text == microphoneOffNotice {
                    Button(action: openSystemSettings) { Text("Open Settings").font(.subheadline.weight(.semibold)).frame(minHeight: 44).contentShape(Rectangle()) }
                        .buttonStyle(.borderless)
                }
            }
            if let close {
                Spacer(minLength: 0)
                GlyphButton(symbol: "xmark", label: "Close message", size: 15, color: .secondary, action: close)
                    .padding(.vertical, -12).padding(.trailing, -14)
            }
        }
    }
}

/// The label of a button or link that opens a page: a card with a title, a quiet reading and a chevron.
struct CardRow: View {
    let title: String
    let symbol: String
    var detail: String?
    var value = ""

    var body: some View {
        HStack {
            RowTitle(title: title, symbol: symbol, detail: detail)
            Spacer(minLength: 8)
            Text(value).foregroundStyle(.secondary)
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Color(.tertiaryLabel)).accessibilityHidden(true)
        }
        .card()
        .contentShape(Rectangle())
    }
}

/// For a page without dictations: how to make the first one.
@MainActor var howToDictate: String {
    "To dictate, tap a text field in any app, hold the globe key and choose Hushpen. Then tap the blue microphone button above the keys. Your dictations stay on this \(deviceKind)."
}

/// The same as a card, with the button that opens a text field in Hushpen once everything is set up.
struct FirstDictation: View {
    let practice: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(howToDictate).font(.subheadline).foregroundStyle(.secondary)
            if let practice { Button("Try Dictation", action: practice).buttonStyle(.glassProminent) }
        }
        .card()
    }
}

/// The speech wave. It moves only while `active`, and never with Reduce Motion.
struct WaveGlyph: View {
    enum Style { case listening, working, still }

    let style: Style
    @ScaledMetric private var size: CGFloat
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(size: CGFloat, style: Style) {
        _size = ScaledMetric(wrappedValue: size)
        self.style = style
    }

    var body: some View {
        Image(systemName: "waveform")
            .font(.system(size: size, weight: .medium))
            .symbolEffect(.variableColor.iterative.dimInactiveLayers.nonReversing, options: .repeating, isActive: style == .listening && !reduceMotion)
            .symbolEffect(.pulse, options: .repeating, isActive: style == .working && !reduceMotion)
            .accessibilityHidden(true)
    }
}

func sizeLabel(_ bytes: UInt64) -> String {
    let value = Double(bytes)
    return value >= 1e9 ? String(format: "%.1f GB", value / 1e9) : "\(Int((value / 1e6).rounded())) MB"
}

func speechPurpose(_ model: Model) -> String {
    switch model.name.lowercased() {
    case let name where name.hasPrefix("parakeet"): "English and 24 European languages"
    case let name where name.hasPrefix("whisper"): "Other languages and slower devices"
    default: "Speech to text"
    }
}

/// A white card on the grouped background, the way the phone screens group content.
struct CardBackground: ViewModifier {
    var padding: CGFloat = 16
    /// Grows to the height of the card beside it.
    var fill = false

    func body(content: Content) -> some View {
        content
            .padding(padding)
            .frame(maxWidth: .infinity, maxHeight: fill ? .infinity : nil, alignment: .topLeading)
            .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 24, style: .continuous))
    }
}

extension View {
    func card(padding: CGFloat = 16, fill: Bool = false) -> some View { modifier(CardBackground(padding: padding, fill: fill)) }
}

/// A faint line between two parts of a card that fades at its ends.
struct FadedDivider: View {
    @Environment(\.displayScale) private var scale

    var body: some View {
        let line = Color(.separator)
        LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: line, location: 0.06), .init(color: line, location: 0.94), .init(color: .clear, location: 1)], startPoint: .leading, endPoint: .trailing)
            .frame(height: 1 / scale)
            .padding(.horizontal, 12)
            .accessibilityHidden(true)
    }
}

/// A card title: an accent symbol and a name, with an optional quiet reading at the end.
struct CardHeader: View {
    let symbol: String
    let title: String
    var trailing: String?

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: symbol).imageScale(.small).accessibilityHidden(true)
            Text(title).fontWeight(.medium)
            Spacer(minLength: 8)
            if let trailing {
                // Plain colors: `.secondary` alone would be a pale tint here.
                Text(trailing).font(.subheadline).foregroundStyle(Color.secondary)
                Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Color(.tertiaryLabel)).accessibilityHidden(true)
            }
        }
        .font(.headline)
        .foregroundStyle(.tint)
    }
}

/// The big number of a stat card with its small unit, such as `20` `min`.
struct BigNumber: View {
    let value: String
    var unit: String?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 5) {
            Text(value).font(.system(.largeTitle, weight: .bold)).monospacedDigit()
            if let unit { Text(unit).font(.title3).foregroundStyle(.secondary) }
        }
        .accessibilityElement(children: .combine)
    }
}

/// A button with a 28 pt glyph and a 44 pt touch area, for the trailing end of a card line.
struct GlyphButton: View {
    let symbol: String
    let label: String
    var size: CGFloat = 28
    var color: Color = .accentColor
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: size, weight: .regular)).foregroundStyle(color)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

func wordCount(_ words: UInt32) -> String { words == 1 ? "1 word" : "\(words.formatted()) words" }

/// "7 s" up to a minute, then whole minutes, so a history line never grows.
func spokenLabel(_ ms: UInt64) -> String {
    let seconds = Int((Double(ms) / 1000).rounded())
    return seconds < 60 ? "\(seconds) s" : "\(Int((Double(seconds) / 60).rounded())) min"
}

func tookLabel(_ ms: UInt64) -> String { String(format: "%.1f s", Double(ms) / 1000) }

/// A model id from the history as a person reads it, or the id itself when the catalog lacks it.
func languageName(_ code: String) -> String {
    code.isEmpty ? "Unknown" : (Locale.current.localizedString(forLanguageCode: code) ?? code).capitalized
}
