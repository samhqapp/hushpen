import Foundation

/// The spelling the phone knows. The keyboard uses iOS's own checker, and the tests a small list.
@MainActor
protocol WordSource {
    var usesEnglish: Bool { get }
    func isWord(_ word: String) -> Bool
    func guesses(for word: String) -> [String]
    func completions(of word: String) -> [String]
    /// The user's own text replacements from iOS Settings, such as "omw".
    func replacement(for word: String) -> String?
}

/// Up to three words for the bar. `typed` is what stands there now.
struct WordSuggestions: Equatable, Sendable {
    var typed = ""
    var options: [String] = []
    /// Goes in by itself with the next space. Always one of `options`.
    var correction: String?
    /// How likely each letter comes next, for `KeyTargets`.
    var next: [String: Double] = [:]

    static let none = WordSuggestions()
    static let count = 3

    @MainActor
    static func make(for typed: String, corrects: Bool, from source: any WordSource) -> WordSuggestions {
        guard !typed.isEmpty, typed.count <= 24 else { return .none }
        let lower = typed.lowercased()
        let common = source.usesEnglish ? commonWords : []
        let known = common.lazy.filter { $0.hasPrefix(lower) && $0.count > lower.count }.prefix(count)
        var correction: String?
        if corrects {
            if let own = source.replacement(for: typed) {
                correction = own
            } else if source.usesEnglish, let fixed = contractions[lower] {
                correction = cased(fixed, like: typed)
            } else if typed.count >= 3, isPlain(typed), !source.isWord(typed) {
                // Only a slip of one finger. A bigger change is a guess, so the user picks it in the bar.
                // The start of an everyday word can only become that word: "hel" is "help" and not "hey".
                let guesses = known.isEmpty ? source.guesses(for: lower) : Array(known.prefix(1))
                correction = guesses.first { slip(from: lower, to: $0.lowercased()) }.map { cased($0, like: typed) }
            }
            if correction == typed { correction = nil }
        }
        let completions = source.completions(of: lower)
        let more = completions.filter { $0.allSatisfy { $0.isLetter || $0 == "'" } }.sorted { $0.count < $1.count }
        let guesses = source.isWord(typed) ? [] : source.guesses(for: lower)
        var options = [correction ?? typed]
        // The word as it was typed stays one tap away, next to the one that replaces it.
        if correction != nil { options.append(typed) }
        for word in Array(known) + Array(guesses.prefix(1)) + more where options.count < count {
            let word = cased(word, like: typed)
            if !options.contains(word) { options.append(word) }
        }
        return WordSuggestions(
            typed: typed, options: options, correction: correction,
            next: KeyTargets.next(after: lower, common: common, known: completions)
        )
    }

    /// Letters only, with no capital inside: names such as iPhone and NASA stay as they are.
    private static func isPlain(_ word: String) -> Bool {
        word.allSatisfy { $0.isLetter || $0 == "'" || $0 == "’" } && !word.dropFirst().contains(where: \.isUppercase)
    }

    static func cased(_ word: String, like typed: String) -> String {
        guard let first = typed.first, first.isUppercase, let own = word.first else { return word }
        if typed.count > 1, typed == typed.uppercased() { return word.uppercased() }
        return own.uppercased() + word.dropFirst()
    }

    /// Whether one wrong, missing, extra or swapped letter makes the difference.
    static func slip(from: String, to: String) -> Bool {
        let a = Array(from), b = Array(to)
        guard a != b, abs(a.count - b.count) <= 1 else { return false }
        let start = zip(a, b).prefix { $0 == $1 }.count
        let x = Array(a[start...]), y = Array(b[start...])
        if x.count == y.count {
            return x.dropFirst() == y.dropFirst()
                || (x.count >= 2 && x[0] == y[1] && x[1] == y[0] && x.dropFirst(2) == y.dropFirst(2))
        }
        return x.count > y.count ? Array(x.dropFirst()) == y : x == Array(y.dropFirst())
    }

    /// Words that are never right without their sign. "Well", "were" and "id" can be, so they are not here.
    private static let contractions: [String: String] = [
        "i": "I", "im": "I'm", "ive": "I've", "dont": "don't", "doesnt": "doesn't", "didnt": "didn't", "isnt": "isn't",
        "arent": "aren't", "wasnt": "wasn't", "werent": "weren't", "wouldnt": "wouldn't", "couldnt": "couldn't",
        "shouldnt": "shouldn't", "hasnt": "hasn't", "havent": "haven't", "hadnt": "hadn't", "youre": "you're",
        "theyre": "they're", "youve": "you've", "theyve": "they've", "weve": "we've", "thats": "that's", "whats": "what's",
        "theres": "there's", "youll": "you'll", "theyll": "they'll", "i'm": "I'm", "i've": "I've", "i'll": "I'll", "i'd": "I'd",
    ]

    /// Everyday English, the most used first. iOS lists its completions by the alphabet, so "th" would offer "thalami".
    private static let commonWords = """
    the to and of in is you that it for on with this have be are not we can my will your was at if but me just so do what all \
    from they about would there up out when time like know get an or one no good think how see now go want here more need some \
    them their our been has had were who did its let make back going today really then also could work over should thanks thank \
    people right way please sorry yes well still tomorrow because which much very too even where after again any other first \
    before being than these those into only new day look come take something nothing everything anything someone everyone little \
    great love home night morning week month year last next long sure maybe already though through around always never actually \
    probably definitely while until since between without another same different both each every under off down why call called \
    talk tell told said say says saying ask asked help send sent message email phone meeting meet later soon early late tonight \
    yesterday weekend monday tuesday wednesday thursday friday saturday sunday january february april june july august september \
    october november december hello hey happy birthday dinner lunch breakfast coffee food water house place school office family \
    friend friends mother father brother sister baby children kids man men woman women guys money pay paid buy bought \
    price free check change changed start started stop stopped finish finished done keep kept leave left made making give given \
    giving put read reading write writing written wrote play playing watch watching listen listening hear heard feel feeling \
    felt hope hoping wait waiting try trying tried use used using find found show showed open close closed move moving run \
    running walk walking drive driving car train flight travel trip hotel room door table book books movie music song game games \
    team project plan plans idea ideas question questions answer problem problems issue issues point part side end top bottom \
    number numbers name names word words thing things stuff kind type list line page picture photo photos video link file \
    important interesting possible available ready able better best bad big small large high low old young nice beautiful \
    amazing awesome perfect wonderful excited tired sick busy easy hard fast slow hot cold hour hours minute minutes second \
    seconds moment believe understand understood remember forget forgot agree wonder guess mean means meant seems looks sounds \
    working worked doing getting taking coming looking thinking talking calling sending having seeing being trying using \
    together almost enough quite pretty especially usually sometimes often once twice against during along across behind \
    above below outside inside near far away anyway however instead whatever whenever whether either neither unless although \
    company business customer customers account order orders service support report update updated version schedule \
    information address city country world life health doctor hospital weather rain snow summer winter spring appreciate \
    congratulations absolutely completely exactly finally quickly recently seriously immediately unfortunately basically
    """.split(whereSeparator: \.isWhitespace).map(String.init)
}
