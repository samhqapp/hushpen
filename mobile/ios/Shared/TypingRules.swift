import Foundation

/// Which letters a field wants as capitals. UIKit's `UITextAutocapitalizationType`, without UIKit.
enum AutoCapitals: Sendable { case none, words, sentences, all }

/// The shift key: one tap for the next letter, two quick taps for all of them.
struct ShiftKey: Equatable, Sendable {
    enum State: Sendable { case off, once, locked }

    static let doubleTap: TimeInterval = 0.3

    private(set) var state = State.off
    private var lastTap: TimeInterval = -1

    var isOn: Bool { state != .off }

    mutating func tap(at now: TimeInterval) {
        if state != .locked, now - lastTap < Self.doubleTap {
            state = .locked
        } else {
            state = isOn ? .off : .once
        }
        lastTap = now
    }

    /// The Caps Lock key of an iPad.
    mutating func toggleLock() { state = state == .locked ? .off : .locked }

    /// A letter is out. Only one was asked for, unless the lock is on.
    mutating func typed() { if state == .once { state = .off } }

    /// What the text before the cursor asks for. The lock belongs to the user.
    mutating func follow(capital: Bool) { if state != .locked { state = capital ? .once : .off } }
}

/// The small rules of Apple's keyboard, on plain text.
enum TypingRules {
    private static let closers = Set("\"'”’)]}»")
    private static let enders = Set(".!?…")

    static func capital(before text: String?, _ mode: AutoCapitals) -> Bool {
        let text = text ?? ""
        switch mode {
        case .none: return false
        case .all: return true
        case .words: return text.last?.isWhitespace ?? true
        case .sentences:
            guard let last = text.last else { return true }
            if last.isNewline { return true }
            guard last.isWhitespace else { return false }
            let line = text.reversed().prefix { !$0.isNewline }.drop { $0.isWhitespace }.drop { closers.contains($0) }
            return line.first.map(enders.contains) ?? true
        }
    }

    /// Two quick spaces after a word make a period.
    static func endsSentence(before text: String?) -> Bool {
        guard let text, text.last == " ", let last = text.dropLast().last else { return false }
        return last.isLetter || last.isNumber || closers.contains(last)
    }

    /// 123 goes back to the letters after a space that follows a sign, and after an apostrophe.
    static func returnsToLetters(typed text: String, signTyped: Bool) -> Bool { text == "'" || (text == " " && signTyped) }

    /// How much a held delete key takes at once: the word before the cursor with the space after it.
    static func wordLength(before text: String?) -> Int {
        let back = (text ?? "").reversed()
        let blank = back.prefix { $0.isWhitespace }.count
        let rest = back.dropFirst(blank)
        guard let first = rest.first else { return max(blank, 1) }
        let word = first.isLetter || first.isNumber
        return blank + rest.prefix { !$0.isWhitespace && ($0.isLetter || $0.isNumber || $0 == "'" || $0 == "’") == word }.count
    }

    /// Cursor steps in the units of iOS, which counts UTF-16: a family emoji is one step and eleven units. `text` is
    /// what stands on that side of the cursor. Past the known text a step is one unit.
    static func offset(_ steps: Int, through text: String?) -> Int {
        let text = text ?? "", count = abs(steps)
        let passed = steps < 0 ? String(text.suffix(count)) : String(text.prefix(count))
        return steps.signum() * (passed.utf16.count + count - passed.count)
    }

    /// The word that is being typed right before the cursor.
    static func word(before text: String?) -> String {
        let word = String((text ?? "").reversed().prefix { $0.isLetter || $0 == "'" || $0 == "’" }.reversed())
        return String(word.drop { !$0.isLetter })
    }

    /// Signs that stand right after a word: they take the place of the space that a suggestion left.
    static func hugsWord(_ text: String) -> Bool { [".", ",", "!", "?", ";", ":", ")"].contains(text) }

    /// Signs and spaces that end a word, so a typo in it can be put right.
    static func endsWord(_ text: String) -> Bool { [" ", "\n", ".", ",", "!", "?", ";", ":"].contains(text) }
}
