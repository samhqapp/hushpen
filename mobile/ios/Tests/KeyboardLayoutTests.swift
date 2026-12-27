import CoreGraphics
import XCTest
@testable import Hushpen

/// The boards against the numbers read from Apple's iOS 27 keyboards.
final class KeyboardLayoutTests: XCTestCase {
    private struct Screen { let name: String, width: CGFloat, landscape: Bool, pad: Bool, board: KeyMetrics.Board }

    private let screens = [
        Screen(name: "iPhone SE", width: 375, landscape: false, pad: false, board: .phone),
        Screen(name: "iPhone 13 Pro", width: 390, landscape: false, pad: false, board: .phone),
        Screen(name: "iPhone 17", width: 402, landscape: false, pad: false, board: .phone),
        Screen(name: "iPhone Pro Max", width: 440, landscape: false, pad: false, board: .phone),
        Screen(name: "iPhone on its side", width: 844, landscape: true, pad: false, board: .phoneWide),
        Screen(name: "iPad, floating", width: 320, landscape: false, pad: true, board: .phone),
        Screen(name: "iPad mini", width: 744, landscape: false, pad: true, board: .pad),
        Screen(name: "iPad 11", width: 834, landscape: false, pad: true, board: .pad),
        Screen(name: "iPad 11 on its side", width: 1194, landscape: true, pad: true, board: .padWide),
        Screen(name: "iPad 13", width: 1032, landscape: false, pad: true, board: .pad),
        Screen(name: "iPad 13 on its side", width: 1376, landscape: true, pad: true, board: .padWide),
    ]

    private func metrics(_ screen: Screen) -> KeyMetrics { .of(width: screen.width, landscape: screen.landscape, pad: screen.pad) }

    func testEveryBoardFillsItsRowsWithoutHolesOrOverlaps() {
        for screen in screens {
            let m = metrics(screen)
            XCTAssertEqual(m.board, screen.board, screen.name)
            for page in [KeyPage.letters, .numbers, .more] {
                for field in [KeyField.text, .email, .url, .web] {
                    for globe in [false, true] {
                        let caps = KeyboardLayout.caps(m, width: screen.width, page: page, field: field, globe: globe)
                        let label = "\(screen.name) \(page) \(field) globe \(globe)"
                        XCTAssertEqual(Set(caps.map(\.id)).count, caps.count, "\(label): two keys share an id")
                        // The core has a Dictionary too.
                        let rows = Swift.Dictionary(grouping: caps) { $0.cell.minY }
                        XCTAssertEqual(rows.count, m.rows, label)
                        for row in rows.values {
                            let cells = row.map(\.cell).sorted { $0.minX < $1.minX }
                            XCTAssertEqual(cells.first!.minX, m.side, accuracy: 0.01, label)
                            XCTAssertEqual(cells.last!.maxX, screen.width - m.side, accuracy: 0.01, label)
                            for (left, right) in zip(cells, cells.dropFirst()) { XCTAssertEqual(left.maxX, right.minX, accuracy: 0.01, label) }
                        }
                        for cap in caps {
                            XCTAssertTrue(cap.cell.insetBy(dx: -0.01, dy: -0.01).contains(cap.face), "\(label): \(cap.id)")
                            XCTAssertGreaterThanOrEqual(cap.face.width, 22, "\(label): \(cap.id) is too narrow")
                        }
                    }
                }
            }
        }
    }

    func testTheIPhoneBoardHasApplesMeasures() throws {
        let m = KeyMetrics.of(width: 402, landscape: false, pad: false)
        let caps = KeyboardLayout.caps(m, width: 402)
        func face(_ id: String) throws -> CGRect { try XCTUnwrap(caps.first { $0.id == id }).face }
        let q = try face("keyboard.key.q"), w = try face("keyboard.key.w"), a = try face("keyboard.key.a"), z = try face("keyboard.key.z")
        XCTAssertEqual(q.width, 33.1, accuracy: 0.2)
        XCTAssertEqual(q.height, 43, accuracy: 0.01)
        XCTAssertEqual(w.minX - q.maxX, 6.3, accuracy: 0.01)
        XCTAssertEqual(a.minY - q.maxY, 11, accuracy: 0.01)
        XCTAssertEqual(a.midX, (q.midX + w.midX) / 2, accuracy: 0.01, "the middle row stands half a key in")
        XCTAssertEqual(a.width, q.width, accuracy: 0.01)
        XCTAssertEqual(z.minX - (try face("keyboard.shift")).maxX, 6.3 + 0.1875 * 39.43, accuracy: 0.1)
        XCTAssertEqual(try face("keyboard.shift").width, try face("keyboard.backspace").width, accuracy: 0.01)
        XCTAssertEqual(m.keysHeight, 216)
    }

    /// An iPhone shows nothing over the keyboard, so its tools keep off the top edge. The voice pill is 34 pt high.
    func testTheToolsKeepOffTheTopEdge() {
        for screen in screens {
            let m = metrics(screen)
            let over = m.barTop + (m.tool - 34) / 2, under = m.barFoot + (m.tool - 34) / 2 + m.rowGap / 2
            XCTAssertEqual(m.tool, m.bar - m.barTop - m.barFoot, screen.name)
            XCTAssertGreaterThanOrEqual(m.tool, 40, screen.name)
            XCTAssertGreaterThanOrEqual(over, 7, "\(screen.name): the pill sticks to the top edge")
            XCTAssertLessThanOrEqual(over, 12, "\(screen.name): a dead gap over the tools")
            if !m.isPad { XCTAssertEqual(over, under, accuracy: 1.5, "\(screen.name): the pill is off balance") }
        }
        let phone = KeyMetrics.of(width: 390, landscape: false, pad: false)
        XCTAssertEqual(phone.barTop, 9)
        XCTAssertEqual(phone.bar, 53)
    }

    /// iOS can put 17 points over the keyboard, which it cannot take away. The voice pill then has as much under it.
    func testTheToolsStandInTheMiddleUnderTheStrip() {
        for width in [390.0, 402, 440] {
            var m = KeyMetrics.of(width: width, landscape: false, pad: false)
            m.underStrip = true
            XCTAssertGreaterThanOrEqual(m.tool, 34, "the voice pill fits")
            let over = KeyMetrics.strip + m.barTop + (m.tool - 34) / 2, under = m.barFoot + (m.tool - 34) / 2 + m.rowGap / 2
            XCTAssertEqual(over, under, accuracy: 0.01, "\(width)")
        }
    }

    /// iOS never tells about the strip, but the height a keyboard opens with does.
    func testTheOpeningHeightTellsOfTheStrip() {
        for width in [390.0, 402, 440] {
            let plain = KeyMetrics.of(width: width, landscape: false, pad: false)
            var low = plain
            low.underStrip = true
            XCTAssertFalse(plain.hasStrip(openedAt: plain.keysHeight), "an app that has shown no keyboard yet")
            XCTAssertFalse(plain.hasStrip(openedAt: plain.keysHeight + 17), "the same, with Apple's keyboard loaded")
            XCTAssertTrue(plain.hasStrip(openedAt: plain.keysHeight + 10), "an app that has shown Apple's keyboard")
            for metrics in [plain, low] {
                XCTAssertFalse(metrics.hasStrip(openedAt: plain.height + 0.17), "opened again, on whole pixels")
                XCTAssertTrue(metrics.hasStrip(openedAt: plain.height + 0.17, loaded: true), "back from another app or keyboard")
                XCTAssertTrue(metrics.hasStrip(openedAt: low.height))
            }
            for old in [263.67, 247.67] where width == 390 { XCTAssertTrue(plain.hasStrip(openedAt: old), "left by version 2.5.0 (8)") }
            // An app that has just started has no strip, whatever happened elsewhere.
            XCTAssertFalse(plain.hasStrip(openedAt: plain.keysHeight, loaded: true))
        }
        // The strip shows only upright, but a keyboard that opened sideways can be turned.
        let wide = KeyMetrics.of(width: 694, landscape: true, pad: false)
        XCTAssertFalse(wide.hasStrip(openedAt: 160))
        XCTAssertTrue(wide.hasStrip(openedAt: 177))
        XCTAssertFalse(wide.hasStrip(openedAt: wide.height))
        XCTAssertFalse(KeyMetrics.of(width: 834, landscape: false, pad: true).hasStrip(openedAt: 300, loaded: true))
    }

    /// iOS leaves about 31 points between an iPhone's last keys and its globe, so the keys add none of their own. The
    /// shadow under a key is one point high.
    func testTheLastKeysEndAtTheLowerEdgeOfAnIPhone() {
        for screen in screens {
            let m = metrics(screen), end = m.keysHeight + m.bottom
            for field in [KeyField.text, .email, .url, .web] {
                let low = KeyboardLayout.caps(m, width: screen.width, field: field).map(\.face.maxY).max()!
                XCTAssertGreaterThanOrEqual(end - low, 1, "\(screen.name): the edge cuts the keys")
                if m.board == .phone { XCTAssertEqual(end - low, 1, accuracy: 0.01, "\(screen.name): a dead gap under the keys") }
            }
        }
    }

    /// Apple's bottom row on an iPhone: 123, emoji, space, return. No period and no microphone between the keys.
    func testTheIPhoneBottomRow() {
        let m = KeyMetrics.of(width: 390, landscape: false, pad: false)
        func bottom(_ field: KeyField, globe: Bool = false) -> [KeyID] {
            KeyboardLayout.caps(m, width: 390, field: field, globe: globe).filter { $0.cell.minY == 162 }.map(\.key)
        }
        XCTAssertEqual(bottom(.text), [.symbols, .emoji, .space, .enter])
        XCTAssertEqual(bottom(.text, globe: true), [.symbols, .globe, .emoji, .space, .enter])
        XCTAssertEqual(bottom(.email), [.symbols, .emoji, .space, .character("@"), .character("."), .enter])
        XCTAssertEqual(bottom(.url), [.symbols, .emoji, .character("."), .character("/"), .character(".com"), .enter])
    }

    func testTheIPadKeepsPullDownSigns() {
        let caps = KeyboardLayout.caps(.of(width: 834, landscape: false, pad: true), width: 834)
        XCTAssertEqual(caps.compactMap(\.sign).count, 26)
        for (letter, sign) in ["q": "1", "p": "0", "a": "@", "l": "\"", "z": "%"] {
            XCTAssertEqual(caps.first { $0.key == .character(letter) }?.sign, sign)
        }
        XCTAssertFalse(KeyMetrics.of(width: 834, landscape: false, pad: true).showsCallouts)
    }

    func testEveryIPadMatchesTheFourPhoneRows() {
        let phone = KeyMetrics.of(width: 402, landscape: false, pad: false)
        for screen in screens where screen.pad {
            for page in [KeyPage.letters, .numbers, .more] {
                for field in [KeyField.text, .email, .url, .web] {
                    for globe in [false, true] {
                        func rows(_ m: KeyMetrics, _ width: CGFloat) -> [[KeyID]] {
                            let caps = KeyboardLayout.caps(m, width: width, page: page, field: field, globe: globe)
                            return (0..<m.rows).map { row in caps.filter { $0.cell.minY == CGFloat(row) * m.row }.map(\.key) }
                        }
                        XCTAssertEqual(rows(metrics(screen), screen.width), rows(phone, 402), screen.name)
                    }
                }
            }
        }
    }

    func testTheNotchMovesTheKeysOfAnIPhoneOnItsSide() {
        let m = KeyMetrics.of(width: 844, landscape: true, pad: false)
        let caps = KeyboardLayout.caps(m, width: 844, insets: (47, 47))
        XCTAssertEqual(caps.map(\.cell.minX).min()!, 47 + m.side, accuracy: 0.01)
        XCTAssertEqual(caps.map(\.cell.maxX).max()!, 844 - 47 - m.side, accuracy: 0.01)
    }

    // MARK: Accents

    func testAccentsHoldTheirOwnLetterAndFollowShift() {
        for letter in "abcdefghijklmnopqrstuvwxyz".map(String.init) {
            let row = KeyboardLayout.choices(for: letter, upper: false)
            guard !row.isEmpty else { continue }
            XCTAssertTrue(row.contains(letter), letter)
            XCTAssertEqual(Set(row).count, row.count, letter)
        }
        XCTAssertTrue(KeyboardLayout.choices(for: "e", upper: true).contains("É"))
        XCTAssertTrue(KeyboardLayout.choices(for: "s", upper: true).contains("ẞ"))
        XCTAssertEqual(KeyboardLayout.choices(for: "x", upper: false), [])
        XCTAssertEqual(KeyboardLayout.shown(".com", upper: true), ".com")
        XCTAssertTrue(KeyboardLayout.choices(for: ".com", upper: false).contains(".org"))
        XCTAssertTrue(KeyboardLayout.choices(for: "?", upper: false).contains("¿"))
    }

    func testTheAccentsStayInsideTheKeyboardAndOverTheirKey() throws {
        for width: CGFloat in [320, 375, 402, 440] {
            let m = KeyMetrics.of(width: width, landscape: false, pad: false)
            let board = CGRect(x: 2, y: 2 - m.bar, width: width - 4, height: m.keysHeight + m.bar)
            for cap in KeyboardLayout.caps(m, width: width) {
                guard let letter = cap.key.character else { continue }
                let items = KeyboardLayout.choices(for: letter, upper: false)
                guard let start = items.firstIndex(of: letter), let popup = AccentPopup(items: items, start: start, key: cap.face, board: board) else { continue }
                XCTAssertTrue(board.insetBy(dx: -0.01, dy: -0.01).contains(popup.frame), "\(letter) at \(width): \(popup.frame)")
                XCTAssertLessThanOrEqual(popup.frame.maxY, cap.face.minY)
                for index in items.indices {
                    let center = popup.center(of: index)
                    XCTAssertTrue(popup.frame.contains(center))
                    XCTAssertEqual(popup.index(at: center) % popup.columns, index % popup.columns, "\(letter) \(index)")
                }
                // The finger that has not moved keeps the letter, wherever the popup had room.
                if popup.frame.minX > board.minX, popup.frame.maxX < board.maxX {
                    XCTAssertEqual(popup.index(at: CGPoint(x: cap.face.midX, y: cap.face.midY)), start, letter)
                }
            }
        }
    }
}
