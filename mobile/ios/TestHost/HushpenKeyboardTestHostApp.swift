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
            SearchField(searched: $searched)
                .accessibilityIdentifier("editor.search")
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

/// A search that wants text before it can start. Return starts it and empties the field.
private struct SearchField: UIViewRepresentable {
    @Binding var searched: String

    func makeUIView(context: Context) -> UITextField {
        let field = UITextField()
        field.placeholder = "Search"
        field.returnKeyType = .search
        field.enablesReturnKeyAutomatically = true
        field.delegate = context.coordinator
        return field
    }

    func updateUIView(_ field: UITextField, context: Context) {}

    func makeCoordinator() -> Searcher { Searcher { searched = $0 } }

    final class Searcher: NSObject, UITextFieldDelegate {
        private let found: (String) -> Void
        init(found: @escaping (String) -> Void) { self.found = found }

        func textFieldShouldReturn(_ field: UITextField) -> Bool {
            found("Searched \(field.text ?? "")")
            field.text = ""
            return false
        }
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
