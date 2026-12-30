import Foundation

/// Puts a selected text together from what a keyboard can read.
///
/// `selectedText` is no safe source: iOS leaves the middle of a longer selection out and does not say so. Measured on
/// iOS 27.3: seven short lines arrive as the first and the last one with two spaces between them, and one line of 1050
/// characters arrives as 498. A keyboard that writes over such a selection deletes text it never saw. So the cursor
/// walks from the end of the selection to its start, and the text before the cursor is read piece by piece. What iOS
/// said about the selection only tells where it starts.
struct SelectedText {
    /// `selectedText`, perhaps without its middle.
    let excerpt: String
    /// The text up to the end of the selection that was read so far.
    private(set) var read: [Character] = []

    private let words: [Character]
    /// The text before the selection, as far as iOS shows it.
    private let lead: [Character]

    init(excerpt: String, before: String?) {
        self.excerpt = excerpt
        words = excerpt.filter { !$0.isWhitespace }
        lead = Array(before ?? "")
    }

    /// Whether `excerpt` is surely all of the selection: a part of one line, far below every length that iOS cuts.
    static func isWhole(_ excerpt: String) -> Bool {
        excerpt.count <= 250 && !excerpt.contains(where: \.isNewline) && !hasGap(excerpt)
    }

    /// Whether `excerpt` looks as if iOS left something out. Good enough to not offer an Undo, never to replace text.
    static func isCut(_ excerpt: String) -> Bool {
        excerpt.count >= 490 || !excerpt.contains(where: \.isNewline) && hasGap(excerpt)
    }

    private static func hasGap(_ text: String) -> Bool {
        zip(text, text.dropFirst()).contains { $0.isWhitespace && $1.isWhitespace }
    }

    /// Whether `context`, the text before the cursor, can be the end of the selection.
    func ends(_ context: String?) -> Bool {
        guard let mine = excerpt.last, let last = context?.last, Self.same(last, mine) else { return false }
        // Only the last line: what comes before it in the excerpt can be from somewhere else.
        let line = excerpt.split(whereSeparator: \.isNewline).last { !$0.allSatisfy(\.isWhitespace) } ?? ""
        let end = line.split(separator: "  ").last { !$0.allSatisfy(\.isWhitespace) } ?? ""
        let known = end.filter { !$0.isWhitespace }, tail = (context ?? "").filter { !$0.isWhitespace }
        let count = min(tail.count, 20, known.count)
        return tail.suffix(count).elementsEqual(known.suffix(count))
    }

    /// iOS shows a line break beside a gap as a space.
    private static func same(_ one: Character, _ other: Character) -> Bool {
        one == other || one.isWhitespace && other.isWhitespace
    }

    mutating func add(_ piece: String) { read.insert(contentsOf: piece, at: 0) }

    /// The whole selected text, once its start is in what was read. `atStart` says that the document begins there.
    /// Of several places that fit, the last one counts: less than the selection is safe, because only the text that
    /// was read is ever replaced.
    func whole(atStart: Bool) -> String? {
        // Without a text before the selection it starts where the document does.
        guard let first = excerpt.first, !words.isEmpty, atStart || !lead.isEmpty else { return nil }
        let bare = read.filter { !$0.isWhitespace }
        let tail = zip(bare.reversed(), words.reversed()).prefix { $0 == $1 }.count
        var size = 0
        for index in read.indices.reversed() {
            if !read[index].isWhitespace { size += 1 }
            guard Self.same(read[index], first), size >= words.count, atStart || index >= lead.count, precedes(index) else { continue }
            var head = 0
            for character in read[index...] where !character.isWhitespace {
                guard head < words.count, character == words[head] else { break }
                head += 1
            }
            if head + min(tail, size) >= words.count, index == 0 || !lead.isEmpty { return String(read[index...]) }
        }
        return nil
    }

    /// Whether `context`, the text before the cursor, is the one that iOS showed before the selection.
    func begins(after context: String?) -> Bool { Self.agree(context, String(lead)) }

    /// Whether the text before `index` is the one that iOS showed before the selection.
    private func precedes(_ index: Int) -> Bool {
        let prior = read[..<index].suffix(lead.count)
        return prior.elementsEqual(lead.suffix(prior.count))
    }

    /// How many characters of a deleted `text` still stand before the cursor, as far as `context` shows them. `before` is
    /// what stood before the text. Zero when it does not fit, so nothing else is ever deleted.
    static func left(of text: String, in context: String?, after before: String?) -> Int {
        let context = context ?? ""
        // What is left is a beginning of the text. It can end within a letter.
        for count in 0...context.count where agree(String(context.dropLast(count)), before) {
            if text.unicodeScalars.starts(with: context.suffix(count).unicodeScalars) { return count }
        }
        return text.range(of: context, options: .literal) == nil ? 0 : context.count
    }

    /// What stands before `text` in `shown`, the text before the cursor. Empty when `text` is all of it, as at the start
    /// of the field: that still tells `left` where to stop. Nil when `shown` does not end with `text`.
    static func before(_ text: String, in shown: String) -> String? {
        shown.hasSuffix(text) ? String(shown.dropLast(text.count)) : nil
    }

    /// Whether two readings of the text before the cursor can be from the same place. iOS shows more or less of it.
    static func agree(_ one: String?, _ other: String?) -> Bool {
        let one = one ?? "", other = other ?? ""
        return one.isEmpty == other.isEmpty && (one.hasSuffix(other) || other.hasSuffix(one))
    }
}
