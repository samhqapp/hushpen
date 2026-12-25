import CoreGraphics
import Foundation

/// The keys never move, but a finger that lands near the edge of a letter that cannot follow gets the letter beside it.
/// After "testin", the left edge of F types G. The middle of a key always wins, so unusual words still type.
/// shortcut: in Swift, because the keyboard links no Rust; move it to the shared core when Android uses it too.
enum KeyTargets {
    /// The share of the letter pitch and of the row around the middle of a key that nothing overrules.
    static let middle = CGSize(width: 0.36, height: 0.32)
    /// A letter that is at least this likely is never replaced.
    static let plausible = 0.03
    private static let spread = CGSize(width: 0.4, height: 0.38)

    /// How likely each letter comes next. `common` has the most used word first; `known` has no order.
    static func next(after prefix: String, common: [String], known: [String]) -> [String: Double] {
        let prefix = prefix.lowercased()
        guard !prefix.isEmpty else { return [:] }
        func shares(_ words: [String], weight: (Int) -> Double) -> [String: Double] {
            var shares: [String: Double] = [:]
            for (index, word) in words.enumerated() {
                let word = word.lowercased()
                guard word.hasPrefix(prefix), let letter = word.dropFirst(prefix.count).first, letter.isLetter else { continue }
                shares[String(letter), default: 0] += weight(index)
            }
            let sum = shares.values.reduce(0, +)
            return sum > 0 ? shares.mapValues { $0 / sum } : [:]
        }
        let often = shares(common) { 1 / Double($0 + 20) }, all = shares(known) { _ in 1 }
        if often.isEmpty || all.isEmpty { return often.isEmpty ? all : often }
        return often.merging(all) { $0 + $1 }.mapValues { $0 / 2 }
    }

    /// The key a touch means. `hit` is the one under the finger.
    static func resolve(_ point: CGPoint, hit: KeyCap, caps: [KeyCap], next: [String: Double]) -> KeyCap {
        guard !next.isEmpty, let letter = letter(hit) else { return hit }
        let pitch = hit.face.width, row = hit.cell.height
        if abs(point.x - hit.face.midX) < middle.width * pitch, abs(point.y - hit.face.midY) < middle.height * row { return hit }
        guard next[letter, default: 0] < plausible else { return hit }
        func score(_ cap: KeyCap, _ letter: String) -> Double {
            let dx = (point.x - cap.face.midX) / (spread.width * pitch), dy = (point.y - cap.face.midY) / (spread.height * row)
            return -0.5 * (dx * dx + dy * dy) + log(0.8 * next[letter, default: 0] + 0.2 / 26)
        }
        // The next row only counts in the gap between two rows.
        let between = point.y < hit.face.minY || point.y > hit.face.maxY
        var best = (cap: hit, score: score(hit, letter))
        for cap in caps where cap.id != hit.id && (between || cap.cell.minY == hit.cell.minY) {
            guard let other = self.letter(cap), abs(cap.face.midX - point.x) < 1.5 * pitch, abs(cap.face.midY - point.y) < row else { continue }
            let own = score(cap, other)
            if own > best.score { best = (cap, own) }
        }
        return best.cap
    }

    private static func letter(_ cap: KeyCap) -> String? {
        cap.key.character.flatMap { $0.count == 1 && $0.first?.isLetter == true ? $0 : nil }
    }
}
