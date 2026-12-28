import SwiftUI
import UIKit

@main
struct HushpenKeyboardTestHostApp: App {
    var body: some Scene {
        WindowGroup { PlaceholderEditor() }
    }
}

struct PlaceholderEditor: View {
    @State private var first = ""
    @State private var second = ""
    @State private var keyboard = ""
    @State private var searched = ""

    var body: some View {
        Form {
            TextField("First field", text: $first)
                .accessibilityIdentifier("editor.first")
            TextField("Second field", text: $second)
                .accessibilityIdentifier("editor.second")
            RefusingEditor()
                .frame(height: 32)
                .accessibilityIdentifier("editor.refusing")
            SilentSearch(text: $searched)
                .frame(height: 32)
            Text(searched).accessibilityIdentifier("editor.search.value")
            Text(first).accessibilityIdentifier("editor.first.value")
            Text(second).accessibilityIdentifier("editor.second.value")
            // The height of the keyboard with everything iOS puts around it, which only the app can tell.
            Text(keyboard).accessibilityIdentifier("editor.keyboard")
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidChangeFrameNotification)) { note in
            guard let frame = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
            keyboard = "\(frame.height)"
        }
    }
}

/// A search field with its own text engine, which never tells a keyboard what stands in it. Return starts the search.
private struct SilentSearch: UIViewRepresentable {
    @Binding var text: String

    func makeUIView(context: Context) -> Field {
        let field = Field()
        field.changed = { text = $0 }
        return field
    }

    func updateUIView(_ field: Field, context: Context) {}

    final class Field: UILabel, UIKeyInput {
        var changed: (String) -> Void = { _ in }
        var returnKeyType = UIReturnKeyType.search
        var enablesReturnKeyAutomatically = true
        var hasText: Bool { text?.isEmpty == false }
        override var canBecomeFirstResponder: Bool { true }

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = true
            isAccessibilityElement = true
            accessibilityIdentifier = "editor.search"
            addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(focus)))
        }

        required init?(coder: NSCoder) { nil }

        @objc private func focus() { _ = becomeFirstResponder() }

        func insertText(_ new: String) {
            if new == "\n" { changed("Searched \(text ?? "")") } else { text = (text ?? "") + new }
        }

        func deleteBackward() { text = String((text ?? "").dropLast()) }
    }
}

/// An editor that takes keyboard focus but turns every change down, like a field with its own
/// input rules.
private struct RefusingEditor: UIViewRepresentable {
    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.font = .preferredFont(forTextStyle: .body)
        view.backgroundColor = .clear
        view.isScrollEnabled = false
        view.delegate = context.coordinator
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {}

    func makeCoordinator() -> Refuser { Refuser() }

    final class Refuser: NSObject, UITextViewDelegate {
        func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool { false }
    }
}
