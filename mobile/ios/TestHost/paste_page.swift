import SwiftUI
import UIKit

/// A field that opens the Hushpen keyboard by itself, over a white, black or colorful app, with a known clipboard.
struct PastePage: UIViewControllerRepresentable {
    /// "white", "black" or "color", and "dark" for a keyboard in Dark.
    let look: String

    func makeUIViewController(context: Context) -> UIViewController {
        let page = UIViewController(), field = HushpenField(), dark = look.contains("dark")
        page.overrideUserInterfaceStyle = dark ? .dark : .light
        page.view.backgroundColor = look.contains("black") ? .black : .white
        if look.contains("color") {
            let colors = CAGradientLayer()
            colors.frame = UIScreen.main.bounds
            (colors.startPoint, colors.endPoint) = (.zero, CGPoint(x: 1, y: 0))
            colors.colors = [UIColor.systemRed, .systemYellow, .systemGreen, .systemBlue, .systemPurple].map(\.cgColor)
            page.view.layer.addSublayer(colors)
        }
        field.keyboardAppearance = dark ? .dark : .light
        field.backgroundColor = .clear
        field.textColor = .gray
        field.font = .systemFont(ofSize: 22)
        field.accessibilityIdentifier = "editor.paste"
        field.frame = CGRect(x: 20, y: 100, width: 300, height: 120)
        page.view.addSubview(field)
        // Only on this phone, and gone after five minutes.
        let item: [String: Any] = look.contains("empty") ? ["com.mandalsuraj.hushpen.test": Data([1])] : ["public.utf8-plain-text": "Pasted by the test"]
        UIPasteboard.general.setItems([item], options: [.localOnly: true, .expirationDate: Date().addingTimeInterval(300)])
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { field.becomeFirstResponder() }
        return page
    }

    func updateUIViewController(_ page: UIViewController, context: Context) {}
}

private final class HushpenField: UITextView {
    override var textInputMode: UITextInputMode? {
        UITextInputMode.activeInputModes.first { ($0.value(forKey: "identifier") as? String)?.contains("hushpen") == true } ?? super.textInputMode
    }
}
