import CoreGraphics

/// What a key does. A character key carries the lower-case sign it stands for.
enum KeyID: Hashable, Sendable {
    case character(String), space, enter, backspace, shift, symbols, more, emoji, globe

    var character: String? {
        if case let .character(text) = self { text } else { nil }
    }

    /// Shift, 123 and #+= act the moment they are touched, and the same finger can slide on to a letter.
    var actsAtOnce: Bool {
        switch self {
        case .shift, .symbols, .more, .backspace: true
        default: false
        }
    }
}

enum KeyPage: Sendable { case letters, numbers, more }

/// Apple changes the bottom row for some fields.
enum KeyField: Sendable { case text, email, url, web }

/// One key: what a finger may touch, what is painted, and the second sign of an iPad key.
struct KeyCap: Identifiable, Equatable, Sendable {
    /// Also the accessibility identifier.
    let id: String
    let key: KeyID
    var sign: String?
    var cell: CGRect
    var face: CGRect
}

/// Sizes read from Apple's iOS 27 keyboards: an iPhone 402 pt wide, and an iPad 834 pt wide in both directions.
struct KeyMetrics: Equatable, Sendable {
    enum Board: Sendable { case phone, phoneWide, pad, padWide }

    let board: Board
    let row: CGFloat
    /// The space between two keys, sideways and up.
    let gap: CGFloat
    let rowGap: CGFloat
    let side: CGFloat
    let radius: CGFloat
    let letter: CGFloat
    let symbol: CGFloat
    let word: CGFloat
    let icon: CGFloat
    /// The gray sign over an iPad letter.
    let hint: CGFloat
    /// iOS has put its empty strip over the keyboard, so the bar is lower by about as much.
    var underStrip = false

    static let strip: CGFloat = 17

    var isPad: Bool { ![.phone, .phoneWide].contains(board) }
    /// Letters grow over a finger on an iPhone only.
    var showsCallouts: Bool { !isPad }
    let rows = 4
    var keysHeight: CGFloat { row * CGFloat(rows) }
    var height: CGFloat { bar + keysHeight + bottom }

    /// Whether iOS has its strip over a keyboard that opens at this height. iOS opens a keyboard at the height that one had
    /// before in the same app. An app that has shown none yet uses four plain rows. With Apple's keyboard loaded it adds the
    /// strip's height to them, but upright the strip itself is not there yet. Any other height than our own means the strip:
    /// Apple's keyboard, our lower bar, or an older version of this keyboard. At our own height only `loaded` tells: the
    /// app is known to have loaded Apple's keyboard since.
    func hasStrip(openedAt height: CGFloat, loaded: Bool = false) -> Bool {
        guard !isPad, abs(height - keysHeight) > 2.5 else { return false }
        if abs(height - keysHeight - Self.strip) < 2.5 { return board == .phoneWide }
        if loaded { return true }
        var plain = self
        plain.underStrip = false
        return board == .phone && abs(height - plain.height) > 0.5
    }

    /// The room between the top edge and the tools of an iPhone, which shows nothing of its own up there. An iPad's
    /// taller bar already leaves it. iOS adds an empty strip of 17 points over the keyboard, once the app that is typed in
    /// has loaded Apple's own keyboard: after that keyboard was open there, or after a trip to another app. The strip is a
    /// view of that app, so no keyboard can remove it or draw in it (FB21449121). The bar makes up for it instead.
    var barTop: CGFloat {
        switch board {
        case .phone: underStrip ? 0 : 9
        case .phoneWide: 4
        default: 0
        }
    }
    /// The space under the tools.
    var barFoot: CGFloat {
        guard board == .phone else { return 0 }
        return underStrip ? Self.strip - rowGap / 2 : 4
    }
    /// The height of a tool. One that reaches over the top edge gets a wrong place on the screen, so VoiceOver misses it.
    var tool: CGFloat { bar - barTop - barFoot }
    /// The bar over the keys: the suggestions and the voice pill.
    var bar: CGFloat {
        switch board {
        case .phone: underStrip ? 34 + barFoot : 53
        case .phoneWide: 44
        default: 52
        }
    }
    /// The space under the last row. iOS leaves its own space over the globe of an iPhone, so the last keys end one point,
    /// their shadow, over the edge of the keyboard. That is as close to the globe as a keyboard can get, because iOS cuts
    /// off what lies outside. On its side an iPhone has the globe beside the keys, and they end where Apple's do.
    var bottom: CGFloat {
        switch board {
        case .phone: 1 - rowGap / 2
        case .phoneWide: -1
        default: 2
        }
    }

    /// iPadOS gives the small floating keyboard the width of an iPhone, so the width decides, not the device.
    static func of(width: CGFloat, landscape: Bool, pad: Bool) -> KeyMetrics {
        guard pad, width >= 600 else {
            let low = landscape && !pad
            // The rows have a fixed height for each class of screen. The large iPhones have slightly taller ones.
            return KeyMetrics(
                board: low ? .phoneWide : .phone, row: low ? 40 : width >= 414 ? 56 : 54, gap: 6.3, rowGap: low ? 7 : 11, side: 3.85, radius: 9,
                letter: low ? 22 : 25, symbol: low ? 20 : 22, word: low ? 16 : 18, icon: low ? 20 : 22, hint: 10
            )
        }
        if landscape {
            return KeyMetrics(
                board: .padWide, row: 86, gap: 14, rowGap: 12, side: 8, radius: 12,
                letter: 26, symbol: 30, word: 19, icon: 25, hint: 15
            )
        }
        return KeyMetrics(
            board: .pad, row: 64, gap: 10, rowGap: 9, side: 4, radius: 10,
            letter: 24, symbol: 22, word: 18, icon: 22, hint: 13
        )
    }
}

/// Where every key stands. Pure numbers, so the tests can hold them against Apple's own keyboard.
enum KeyboardLayout {
    /// The keys for this much room. `insets` keeps them clear of the notch when an iPhone lies on its side.
    static func caps(
        _ metrics: KeyMetrics, width: CGFloat, insets: (left: CGFloat, right: CGFloat) = (0, 0),
        page: KeyPage = .letters, field: KeyField = .text, globe: Bool = false
    ) -> [KeyCap] {
        let rows = phoneRows(page, field: field, globe: globe)
        let left = insets.left + metrics.side
        let room = width - left - insets.right - metrics.side
        return rows.enumerated().flatMap { index, slots -> [KeyCap] in
            let unit = room / slots.reduce(0) { $0 + $1.weight }
            var x = left
            return slots.map { slot in
                let cell = CGRect(x: x, y: CGFloat(index) * metrics.row, width: slot.weight * unit, height: metrics.row)
                x += cell.width
                let from = cell.minX + slot.lead * unit + metrics.gap / 2
                let to = cell.maxX - slot.trail * unit - metrics.gap / 2
                return KeyCap(
                    id: slot.id, key: slot.key, sign: metrics.isPad ? slot.key.character.flatMap { padSigns[$0] } : nil, cell: cell,
                    face: CGRect(x: from, y: cell.minY + metrics.rowGap / 2, width: to - from, height: metrics.row - metrics.rowGap)
                )
            }
        }
    }

    // MARK: Rows

    /// A key and its width in letters. `lead` and `trail` are empty board that still belongs to the finger.
    private struct Slot {
        let key: KeyID
        var weight: CGFloat = 1
        var lead: CGFloat = 0
        var trail: CGFloat = 0

        var id: String {
            let name = switch key {
            case let .character(text): "key.\(text)"
            case .space: "space"
            case .enter: "return"
            case .backspace: "backspace"
            case .shift: "shift"
            case .symbols: "symbols"
            case .more: "more"
            case .emoji: "emoji"
            case .globe: "next"
            }
            return "keyboard.\(name)"
        }
    }

    private static let letters = ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
    private static let numbers = ["1234567890", "-/:;()$&@\"", ".,?!'"]
    private static let more = ["[]{}#%^*+=", "_\\|~<>€£¥•", ".,?!'"]

    /// Shift and delete are a little narrower than their cell, as Apple's are.
    private static let sideSpace: CGFloat = 0.1875

    private static func signs(_ text: String, _ weight: CGFloat = 1) -> [Slot] {
        text.map { Slot(key: .character(String($0)), weight: weight) }
    }

    private static func phoneRows(_ page: KeyPage, field: KeyField, globe: Bool) -> [[Slot]] {
        var bottom = [Slot(key: .symbols, weight: 1.25)]
        if globe { bottom.append(Slot(key: .globe, weight: 1.25)) }
        bottom.append(Slot(key: .emoji, weight: 1.25))
        let middle: CGFloat = globe ? 3.75 : 5
        // The signs of these fields stand on the number pages already.
        switch page == .letters ? field : .text {
        case .text: bottom.append(Slot(key: .space, weight: middle))
        case .email: bottom += [Slot(key: .space, weight: middle - 2)] + signs("@.")
        case .web: bottom += [Slot(key: .space, weight: middle - 1)] + signs(".")
        case .url: bottom += [".", "/", ".com"].map { Slot(key: .character($0), weight: middle / 3) }
        }
        bottom.append(Slot(key: .enter, weight: 2.5))

        let delete = Slot(key: .backspace, weight: 1.5, lead: sideSpace)
        guard page == .letters else {
            let rows = page == .numbers ? numbers : more
            return [signs(rows[0]), signs(rows[1]), [Slot(key: .more, weight: 1.5, trail: sideSpace)] + signs(rows[2], 1.4) + [delete], bottom]
        }
        // The outer letters of the middle row also take the half key of empty board beside them.
        var home = signs(letters[1])
        home[0] = Slot(key: home[0].key, weight: 1.5, lead: 0.5)
        home[8] = Slot(key: home[8].key, weight: 1.5, trail: 0.5)
        return [signs(letters[0]), home, [Slot(key: .shift, weight: 1.5, trail: sideSpace)] + signs(letters[2]) + [delete], bottom]
    }

    private static let padSigns = Swift.Dictionary(uniqueKeysWithValues:
        zip(letters.joined(), "1234567890@#$&*()'\"%-+=/;:").map { (String($0), String($1)) }
    )

    // MARK: Accents

    /// Read off Apple's iOS 27 keyboard, left to right, with the letter itself in its place.
    private static let accents: [String: String] = [
        "a": "aàáâäǎæãåāăą", "c": "cçćčċ", "d": "dďð", "e": "ëéeèêěẽēėę", "g": "gğġ", "h": "hħ", "i": "įıīĩïíìiîǐ",
        "k": "ķk", "l": "ľļłl", "n": "ňņńñn", "o": "őōõøœǒöóòoô", "r": "rř", "s": "sßşșśš", "t": "tțťþ",
        "u": "ųůűũüúùuûǔū", "w": "wŵ", "y": "ÿŷýy", "z": "zźžż",
        "0": "°0", "-": "-–—•", "/": "/\\", "$": "₹₽¥€$¢£₩", "&": "&§", "\"": "«»„“”\"", ".": ".…", "?": "?¿", "!": "!¡",
        "'": "`‘’'", "%": "%‰",
    ]

    /// What a held key offers, or nothing.
    static func choices(for key: String, upper: Bool) -> [String] {
        if key == ".com" { return [".org", ".net", ".com", ".edu", ".co"] }
        guard let row = accents[key] else { return [] }
        return row.map { shown(String($0), upper: upper) }
    }

    /// The sign a key types with or without shift. `ß` has its own capital, not `SS`.
    static func shown(_ key: String, upper: Bool) -> String {
        guard upper, key.count == 1 else { return key }
        return switch key {
        case "ß": "ẞ"
        case "ı": "İ"
        default: key.uppercased()
        }
    }
}

/// The accents of a held key: the key's own letter stands right over it, and all of them stay inside the keyboard.
struct AccentPopup: Equatable, Sendable {
    static let cell: CGFloat = 37.5
    static let pad: CGFloat = 10
    static let height: CGFloat = 67
    static let gap: CGFloat = 3

    let items: [String]
    /// The choice when the finger does not move: the letter itself.
    let start: Int
    let columns: Int
    let cell: CGFloat
    let rowHeight: CGFloat
    let frame: CGRect
    private let keyTop: CGFloat

    /// `board` is where the popup may go. The room over the top row of keys is small, so the popup can get lower there.
    init?(items: [String], start: Int, key: CGRect, board: CGRect) {
        guard items.count > 1, items.indices.contains(start) else { return nil }
        self.items = items
        self.start = start
        columns = items.count > 11 ? (items.count + 1) / 2 : items.count
        let rows = CGFloat((items.count + columns - 1) / columns)
        cell = min(Self.cell, (board.width - Self.pad * 2) / CGFloat(columns))
        let bottom = key.minY - Self.gap
        rowHeight = min(Self.height, max((bottom - board.minY) / rows, 30))
        let size = CGSize(width: cell * CGFloat(columns) + Self.pad * 2, height: rowHeight * rows)
        let left = key.midX - Self.pad - cell * (CGFloat(start % columns) + 0.5)
        frame = CGRect(origin: CGPoint(x: min(max(left, board.minX), board.maxX - size.width), y: bottom - size.height), size: size)
        keyTop = key.minY
    }

    /// The choice for a finger. It reaches the upper row a little before it covers it.
    func index(at point: CGPoint) -> Int {
        let column = min(max(Int(((point.x - frame.minX - Self.pad) / cell).rounded(.down)), 0), columns - 1)
        let up = Int(((keyTop - point.y) / (rowHeight * 0.8)).rounded(.down))
        let rows = (items.count + columns - 1) / columns
        return min(min(max(up, 0), rows - 1) * columns + column, items.count - 1)
    }

    /// The middle of a choice.
    func center(of index: Int) -> CGPoint {
        CGPoint(
            x: frame.minX + Self.pad + cell * (CGFloat(index % columns) + 0.5),
            y: frame.maxY - rowHeight * (CGFloat(index / columns) + 0.5)
        )
    }
}
