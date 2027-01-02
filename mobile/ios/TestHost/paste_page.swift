import SwiftUI
import UIKit

/// A field that opens the Hushpen keyboard by itself, over white, black and colorful pages, with a known clipboard.
/// The text that was on the clipboard before stays in a file of this app, so it survives a restart. "Put back" returns it
/// and deletes the file.
struct PastePage: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> PasteController { PasteController() }
    func updateUIViewController(_ page: PasteController, context: Context) {}
}

final class PasteController: UIViewController {
    private static let looks = ["white", "black", "color", "white dark", "black dark", "color dark", "white empty"]
    private let field = HushpenField(), state = UILabel(), colors = CAGradientLayer()
    private static let ours = "Pasted by the test"
    private let kept = URL.applicationSupportDirectory.appending(path: "clipboard_before.txt")
    private var before: String?
    private var look = -1

    override func viewDidLoad() {
        super.viewDidLoad()
        colors.frame = UIScreen.main.bounds
        (colors.startPoint, colors.endPoint) = (.zero, CGPoint(x: 1, y: 0))
        colors.colors = [UIColor.systemRed, .systemYellow, .systemGreen, .systemBlue, .systemPurple].map(\.cgColor)
        view.layer.addSublayer(colors)
        field.backgroundColor = .clear
        field.textColor = .gray
        field.font = .systemFont(ofSize: 22)
        field.accessibilityIdentifier = "editor.paste"
        state.accessibilityIdentifier = "editor.paste.state"
        state.textColor = .gray
        let next = UIButton(configuration: .plain(), primaryAction: UIAction(title: "Next page") { [weak self] _ in self.map { $0.show($0.look + 1) } })
        let back = UIButton(configuration: .plain(), primaryAction: UIAction(title: "Put back") { [weak self] _ in self?.putBack() })
        for (view, frame) in [(next, CGRect(x: 20, y: 70, width: 130, height: 44)), (back, CGRect(x: 160, y: 70, width: 130, height: 44)),
                              (state, CGRect(x: 20, y: 120, width: 300, height: 30)), (field, CGRect(x: 20, y: 160, width: 300, height: 120))] {
            view.frame = frame
            self.view.addSubview(view)
        }
        state.text = "saving"
        Task {
            before = try? String(contentsOf: kept, encoding: .utf8)
            if before != nil { return show(0) }
            let had = UIPasteboard.general.hasStrings
            before = await text()
            // Left by an earlier run.
            if before == Self.ours { return show(0) }
            if let before {
                try? FileManager.default.createDirectory(at: .applicationSupportDirectory, withIntermediateDirectories: true)
                guard (try? Data(before.utf8).write(to: kept, options: [.atomic, .completeFileProtection])) != nil else { return state.text = "not saved" }
            }
            // Without the text there is nothing to put back, so the clipboard stays as it is.
            if had, before == nil { state.text = "not saved" } else { show(0) }
        }
    }

    /// iOS asks here when the text comes from another app.
    private func text() async -> String? {
        guard let item = UIPasteboard.general.itemProviders.first(where: { $0.canLoadObject(ofClass: NSString.self) }) else { return nil }
        return await withCheckedContinuation { done in _ = item.loadObject(ofClass: String.self) { text, _ in done.resume(returning: text) } }
    }

    private func show(_ index: Int) {
        guard Self.looks.indices.contains(index) else { return }
        look = index
        let name = Self.looks[index], dark = name.contains("dark")
        field.resignFirstResponder()
        // With text in the field the bar shows words in place of the icons.
        field.text = ""
        overrideUserInterfaceStyle = dark ? .dark : .light
        view.backgroundColor = name.contains("black") ? .black : .white
        colors.isHidden = !name.contains("color")
        field.keyboardAppearance = dark ? .dark : .light
        // Only on this phone, and gone after five minutes.
        let item: [String: Any] = name.contains("empty") ? ["com.mandalsuraj.hushpen.test": Data([1])] : ["public.utf8-plain-text": Self.ours]
        UIPasteboard.general.setItems([item], options: [.localOnly: true, .expirationDate: Date().addingTimeInterval(300)])
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) { [self] in
            field.becomeFirstResponder()
            state.text = name
        }
    }

    private func putBack() {
        guard look >= 0 else { return state.text = "put back" }
        if before == Self.ours { before = nil }
        UIPasteboard.general.setItems(before.map { [["public.utf8-plain-text": $0]] } ?? [], options: [.localOnly: true])
        try? FileManager.default.removeItem(at: kept)
        before = nil
        state.text = "put back"
    }
}

private final class HushpenField: UITextView {
    override var textInputMode: UITextInputMode? {
        UITextInputMode.activeInputModes.first { ($0.value(forKey: "identifier") as? String)?.contains("hushpen") == true } ?? super.textInputMode
    }
}
