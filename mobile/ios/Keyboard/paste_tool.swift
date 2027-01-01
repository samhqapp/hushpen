import SwiftUI
import UIKit

/// Apple's own paste button, drawn as a tool of the bar. A plain icon that reads the clipboard would make iOS ask each time.
///
/// iOS pastes without a question only while the icon is plain to see: in full color, not scaled, and with nothing over it.
/// So its fill is the color of the bar instead of none, and its size comes from the text size, the only measure it follows.
struct PasteTool: UIViewRepresentable {
    let insert: @MainActor (String) -> Void
    @Environment(\.colorScheme) private var scheme

    func makeUIView(context: Context) -> Face { Face() }

    func updateUIView(_ view: Face, context: Context) {
        view.insert = insert
        view.show(dark: scheme == .dark)
    }

    final class Face: UIView {
        var insert: @MainActor (String) -> Void = { _ in }
        private var button: UIPasteControl?
        private var dark: Bool?

        override init(frame: CGRect) {
            super.init(frame: frame)
            pasteConfiguration = UIPasteConfiguration(forAccepting: NSString.self)
            // The icon is then as tall as the gear beside it, whatever text size the phone has.
            traitOverrides.preferredContentSizeCategory = .extraExtraLarge
        }

        required init?(coder: NSCoder) { nil }

        /// The button takes its colors only once, so the other appearance needs a new one.
        func show(dark next: Bool) {
            guard next != dark else { return }
            dark = next
            button?.removeFromSuperview()
            let look = UITraitCollection(userInterfaceStyle: next ? .dark : .light), configuration = UIPasteControl.Configuration()
            configuration.displayMode = .iconOnly
            configuration.cornerStyle = .capsule
            configuration.baseBackgroundColor = UIColor(Palette.ground).resolvedColor(with: look)
            configuration.baseForegroundColor = UIColor(Palette.pasteIcon).resolvedColor(with: look)
            let button = UIPasteControl(configuration: configuration)
            button.target = self
            button.accessibilityIdentifier = "keyboard.paste"
            addSubview(button)
            self.button = button
            setNeedsLayout()
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            button?.frame = bounds
        }

        override func paste(itemProviders: [NSItemProvider]) {
            guard let provider = itemProviders.first(where: { $0.canLoadObject(ofClass: NSString.self) }) else { return }
            _ = provider.loadObject(ofClass: String.self) { [weak self] text, _ in
                guard let text else { return }
                Task { @MainActor in self?.insert(text) }
            }
        }
    }
}
