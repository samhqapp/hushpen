// Keep token timing and text joining on the same language rule, even in Detect.
enum WordTimes {
    static func joinChunks(_ texts: [String], _ language: String) -> String {
        let joined = texts.joined()
        if isTimedByToken(joined, language: language) { return joined }
        return texts.filter { !$0.isEmpty }.joined(separator: " ")
    }

    static func isTimedByToken(_ text: String, language: String) -> Bool {
        guard language == "auto" else { return language == "zh" || language == "ja" }
        var letters = 0, unspaced = 0
        for s in text.unicodeScalars {
            switch s.properties.generalCategory {
            case .uppercaseLetter, .lowercaseLetter, .titlecaseLetter, .modifierLetter, .otherLetter: letters += 1
            default: continue
            }
            switch s.value {
            case 0x4E00...0x9FFF, 0x3400...0x4DBF, 0x20000...0x2A6DF, 0x2A700...0x2CEAF, 0xF900...0xFAFF, 0x2F800...0x2FA1F,  // Chinese characters
                 0x3040...0x30FF, 0x31F0...0x31FF, 0xFF66...0xFF9F: unspaced += 1  // kana
            default: break
            }
        }
        return 2 * unspaced > letters
    }
}
