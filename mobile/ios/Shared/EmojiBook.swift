import CoreText
import Foundation

struct Emoji: Hashable, Sendable {
    let text: String
    /// The same emoji with `~` where a skin tone goes. Empty when it has none.
    var toned = ""
    /// Its name, then more words, each with a space in front for the search.
    fileprivate var name = ""
    fileprivate var words = ""

    static let tones = ["🏻", "🏼", "🏽", "🏾", "🏿"]
    /// The plain one, then the five skin tones.
    var variants: [String] { toned.isEmpty ? [] : [text] + Self.tones.map { toned.replacingOccurrences(of: "~", with: $0) } }

    var label: String { name.trimmingCharacters(in: .whitespaces) }

    fileprivate func rank(_ query: String, _ parts: [String]) -> Int? {
        let known = name + words
        guard parts.allSatisfy({ known.contains(" " + $0) }) else { return nil }
        if name.hasPrefix(" " + query) { return 0 }
        if parts.allSatisfy({ name.contains(" " + $0) }) { return 1 }
        return parts.allSatisfy { (known + " ").contains(" " + $0 + " ") } ? 2 : 3
    }
}

struct EmojiSection: Identifiable, Sendable {
    let title: String
    let emoji: [Emoji]
    var id: String { title }

    /// The icon of the category along the bottom of the panel.
    var icon: String {
        switch title {
        case "Frequently Used": "clock"
        case "Smileys & People": "face.smiling"
        case "Animals & Nature": "pawprint"
        case "Food & Drink": "fork.knife"
        case "Activity": "soccerball"
        case "Travel & Places": "car"
        case "Objects": "lightbulb"
        case "Symbols": "number"
        default: "flag"
        }
    }
}

/// The emoji of the Android keyboard's own list, made from Unicode's data by `mobile/android/emoji.py`.
enum EmojiBook {
    static let found = 48
    static let recentKey = "recentEmoji"
    static let recentCount = 32

    static func load(_ bundle: Bundle = .main) -> [EmojiSection] {
        guard let file = bundle.url(forResource: "emoji", withExtension: "txt"),
              let text = try? String(contentsOf: file, encoding: .utf8) else { return [] }
        return parse(text).map { EmojiSection(title: $0.title, emoji: $0.emoji.filter { draws($0.text) }) }
    }

    /// The list can be newer than iOS. A sign that iOS does not know is a box with a question mark, or falls apart into its pieces.
    static func draws(_ text: String) -> Bool {
        let font = CTFontCreateWithName("AppleColorEmoji" as CFString, 20, nil)
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.init(kCTFontAttributeName as String): font]))
        // Glyphs do not count: Apple draws a couple from two halves. One emoji is 23 pt wide at this size.
        guard CTLineGetTypographicBounds(line, nil, nil, nil) < 35 else { return false }
        return (CTLineGetGlyphRuns(line) as? [CTRun] ?? []).allSatisfy { run in
            let used = (CTRunGetAttributes(run) as NSDictionary)[kCTFontAttributeName]
            return used.map { (CTFontCopyPostScriptName($0 as! CTFont) as String).contains("Emoji") } ?? false
        }
    }

    static func parse(_ text: String) -> [EmojiSection] {
        var sections: [EmojiSection] = []
        var title = "", emoji: [Emoji] = []
        func close() { if !emoji.isEmpty { sections.append(EmojiSection(title: title, emoji: emoji)) } }
        for line in text.split(separator: "\n") {
            if line.hasPrefix("# ") {
                close()
                title = String(line.dropFirst(2))
                emoji = []
                continue
            }
            let parts = line.split(separator: "\t", omittingEmptySubsequences: false)
            guard parts.count == 3 else { continue }
            let said = parts[2].split(separator: "|", omittingEmptySubsequences: false)
            emoji.append(Emoji(
                text: String(parts[0]), toned: String(parts[1]), name: " " + (said.first ?? "").lowercased(),
                words: said.count > 1 ? " " + said[1].lowercased() : ""
            ))
        }
        close()
        return sections
    }

    static func search(_ sections: [EmojiSection], _ query: String) -> [Emoji] {
        let clean = query.lowercased().trimmingCharacters(in: .whitespaces)
        let parts = clean.split(separator: " ").map(String.init)
        guard !parts.isEmpty else { return [] }
        let hits = sections.flatMap(\.emoji).enumerated().compactMap { index, emoji in emoji.rank(clean, parts).map { ($0, index, emoji) } }
        return hits.sorted { ($0.0, $0.1) < ($1.0, $1.1) }.prefix(found).map(\.2)
    }

    /// The newest first, each once.
    static func adding(_ emoji: String, to recent: [String]) -> [String] {
        Array(([emoji] + recent.filter { $0 != emoji }).prefix(recentCount))
    }
}
