import SwiftUI

/// Every voice picture at work on a small piece of the keyboard, with a made-up voice.
struct VoicePicturePicker: View {
    @AppStorage(KeyboardSetting.voicePictureKey, store: KeyboardSetting.defaults) private var chosen = VoicePicture.liquid

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            RowTitle(title: "Voice Picture", symbol: "waveform", detail: "Moves in the keyboard while you speak")
            Grid(horizontalSpacing: 12, verticalSpacing: 14) {
                GridRow { tile(.row); tile(.liquid) }
                GridRow { tile(.pulse); tile(.bars) }
            }
        }
    }

    private func tile(_ picture: VoicePicture) -> some View {
        let on = picture == chosen, shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        return Button { chosen = picture } label: {
            VStack(spacing: 7) {
                VoiceCanvas(picture: picture)
                    .frame(height: picture == .row ? 56 : 30)
                    .padding(.horizontal, picture == .row ? 0 : 14)
                    .frame(maxWidth: .infinity, minHeight: 56, maxHeight: 56)
                    .background(Color(.systemGray5))
                    .clipShape(shape)
                    .overlay { shape.strokeBorder(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.separator), lineWidth: on ? 2 : 1) }
                HStack(spacing: 5) {
                    if on { Image(systemName: "checkmark").font(.footnote.weight(.semibold)) }
                    Text(picture.title).font(.subheadline)
                }
                .foregroundStyle(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
            }
            .contentShape(Rectangle())
        }
        // A row with plain buttons lets each of them take its own tap.
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(picture.title)
        .accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
        .accessibilityIdentifier("settings.voicePicture.\(picture.rawValue)")
    }
}
