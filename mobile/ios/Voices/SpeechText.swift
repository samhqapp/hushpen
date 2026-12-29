import Foundation

/// The words and the speed in the SSML that iOS hands a voice.
struct SpeechText: Equatable {
    /// The core takes at most 20,000 bytes at once.
    static let limit = 15_000

    let text: String
    let speed: Double

    init(ssml: String) {
        let reader = Reader()
        let parser = XMLParser(data: Data(ssml.utf8))
        parser.delegate = reader
        // Text that is no SSML is read as it is.
        text = (parser.parse() ? reader.text : ssml).trimmingCharacters(in: .whitespacesAndNewlines)
        speed = min(max(reader.speed, 0.5), 2)
    }

    /// The text in parts that the core takes, cut between words.
    var parts: [String] {
        var parts: [String] = []
        var part = ""
        for word in text.split(whereSeparator: \.isWhitespace) {
            if part.utf8.count + word.utf8.count >= Self.limit, !part.isEmpty {
                parts.append(part)
                part = ""
            }
            part += part.isEmpty ? String(word) : " \(word)"
        }
        return part.isEmpty ? parts : parts + [part]
    }

    /// `150%`, `1.5` and `fast` are all in use.
    static func speed(_ rate: String) -> Double? {
        let named = ["x-slow": 0.5, "slow": 0.75, "medium": 1, "default": 1, "fast": 1.5, "x-fast": 2]
        if let speed = named[rate] { return speed }
        guard rate.hasSuffix("%") else { return Double(rate) }
        guard let value = Double(rate.dropLast()) else { return nil }
        // A sign makes it a change to the normal speed.
        return rate.hasPrefix("+") || rate.hasPrefix("-") ? 1 + value / 100 : value / 100
    }

    private final class Reader: NSObject, XMLParserDelegate {
        var text = ""
        var speed = 1.0
        private var spoken = 0

        func parser(_ parser: XMLParser, didStartElement name: String, namespaceURI: String?, qualifiedName: String?, attributes: [String: String]) {
            switch name {
            case "prosody": if let rate = attributes["rate"].flatMap(SpeechText.speed) { speed *= rate }
            case "sub":
                // The alias is said in place of what is written.
                text += attributes["alias"] ?? ""
                spoken += 1
            case "break", "p", "s": text += "\n"
            default: break
            }
        }

        func parser(_ parser: XMLParser, didEndElement name: String, namespaceURI: String?, qualifiedName: String?) {
            if name == "sub" { spoken -= 1 }
            if name == "p" || name == "s" { text += "\n" }
        }

        func parser(_ parser: XMLParser, foundCharacters string: String) { if spoken == 0 { text += string } }
    }
}
