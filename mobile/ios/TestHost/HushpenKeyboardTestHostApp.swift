import SwiftUI
import UIKit

@main
struct HushpenKeyboardTestHostApp: App {
    var body: some Scene {
        WindowGroup {
            if let look = ProcessInfo.processInfo.environment["PASTE_PAGE"] { PastePage(look: look).ignoresSafeArea() }
            else if let text = ProcessInfo.processInfo.environment["EDITOR_TEXT"] { SelectedTextPage(text: text) }
            else if ProcessInfo.processInfo.arguments.contains("selection") { SelectionPage() } else { PlaceholderEditor() }
        }
    }
}

/// A given text and a button that selects all of it, however long it is.
struct SelectedTextPage: UIViewControllerRepresentable {
    let text: String

    func makeUIViewController(context: Context) -> UIViewController {
        let page = UIViewController(), view = UITextView()
        view.font = .preferredFont(forTextStyle: .body)
        view.text = text
        view.accessibilityIdentifier = "editor.text"
        let select = UIButton(configuration: .plain(), primaryAction: UIAction(title: "Select everything") { _ in
            view.becomeFirstResponder()
            // Or only the given part of the text.
            let all = view.text as NSString
            view.selectedRange = ProcessInfo.processInfo.environment["EDITOR_SELECTION"].map { all.range(of: $0) } ?? NSRange(location: 0, length: all.length)
        })
        let stack = UIStackView(arrangedSubviews: [select, view])
        stack.axis = .vertical
        stack.translatesAutoresizingMaskIntoConstraints = false
        page.view.backgroundColor = .systemBackground
        page.view.addSubview(stack)
        let safe = page.view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: safe.topAnchor),
            stack.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -16),
            view.heightAnchor.constraint(equalToConstant: 260),
        ])
        return page
    }

    func updateUIViewController(_ page: UIViewController, context: Context) {}
}

/// Two texts to select words in: one that stays where it is when the keyboard opens, and one that has to move up for it.
struct SelectionPage: View {
    @State private var selection = ""

    var body: some View {
        VStack(alignment: .leading) {
            LongEditor(name: "editor.long", selection: $selection).frame(height: 120)
            Text(selection).font(.caption).lineLimit(1).accessibilityIdentifier("editor.selection")
            Button("Close keyboard") { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
            Spacer()
            LongEditor(name: "editor.low", selection: $selection).frame(height: 120)
        }
        .padding()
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

/// A text with words to select. It says what is selected now, and every change since the last cursor.
private struct LongEditor: UIViewRepresentable {
    let name: String
    @Binding var selection: String

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.font = .preferredFont(forTextStyle: .body)
        view.text = "Yesterday afternoon seven friendly neighbours planted several beautiful flowers beside the railway station. Another gardener brought plenty of water."
        view.accessibilityIdentifier = name
        view.delegate = context.coordinator
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {}

    func makeCoordinator() -> Reporter { Reporter { selection = $0 } }

    final class Reporter: NSObject, UITextViewDelegate {
        private let report: (String) -> Void
        private var changes: [String] = []
        init(report: @escaping (String) -> Void) { self.report = report }

        func textViewDidChangeSelection(_ view: UITextView) {
            let range = view.selectedRange
            let words = range.length == 0 ? "" : (view.text as NSString).substring(with: range)
            if range.length == 0, range.location >= (view.text as NSString).length - 3 { changes = [] }
            changes.append(range.length == 0 ? "\(range.location)" : words)
            report("[\(words)] " + changes.joined(separator: " > "))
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
