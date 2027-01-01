import UIKit

/// iOS's own spelling checker, and the user's text replacements.
@MainActor
final class SystemWords: WordSource {
    private let checker = UITextChecker()
    var language = "en_US"
    var usesEnglish: Bool { language.hasPrefix("en") }
    private var replacements: [String: String] = [:]
    /// Names from Contacts are right as they are.
    private var names: Set<String> = []

    /// The await matters: iOS answers a completion closure on a queue of its own, and one written here would trap there.
    func readReplacements(from controller: UIInputViewController) {
        Task {
            let lexicon = PhoneTrace.points.beginInterval("Supplementary lexicon")
            defer { PhoneTrace.points.endInterval("Supplementary lexicon", lexicon) }
            for entry in await controller.requestSupplementaryLexicon().entries {
                let input = entry.userInput.lowercased()
                if input == entry.documentText.lowercased() { names.insert(input) } else { replacements[input] = entry.documentText }
            }
        }
    }

    func isWord(_ word: String) -> Bool {
        names.contains(word.lowercased())
            || checker.rangeOfMisspelledWord(in: word, range: range(word), startingAt: 0, wrap: false, language: language).location == NSNotFound
    }

    func guesses(for word: String) -> [String] { checker.guesses(forWordRange: range(word), in: word, language: language) ?? [] }

    func completions(of word: String) -> [String] { checker.completions(forPartialWordRange: range(word), in: word, language: language) ?? [] }

    func replacement(for word: String) -> String? { replacements[word.lowercased()] }

    private func range(_ word: String) -> NSRange { NSRange(location: 0, length: word.utf16.count) }
}
