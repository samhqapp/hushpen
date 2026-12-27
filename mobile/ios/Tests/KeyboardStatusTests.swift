import Foundation
import XCTest
@testable import Hushpen

final class KeyboardStatusTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_000_000)

    func testAKeyboardThatIsSwitchedOnCountsBeforeItEverRan() {
        XCTAssertTrue(status(keyboards: ["en_US@sw=QWERTY;hw=Automatic", KeyboardStatus.bundleIdentifier]).added)
        XCTAssertFalse(status(keyboards: [KeyboardStatus.bundleIdentifier]).fullAccess)
        XCTAssertTrue(status(keyboards: [KeyboardStatus.bundleIdentifier], access: true).fullAccess)
        XCTAssertTrue(status(keyboards: ["en_CA@sw=QWERTY"], access: true).added)
        XCTAssertTrue(status(access: true).added)
        XCTAssertFalse(status(keyboards: ["en_US@sw=QWERTY;hw=Automatic", "\(KeyboardStatus.bundleIdentifier).other"]).added)
    }

    func testAKeyboardThatWasSwitchedOffNoLongerCounts() {
        let recent = KeyboardHeartbeat(seenAt: now.addingTimeInterval(-60), hasFullAccess: true)
        XCTAssertFalse(status(keyboards: ["en_US@sw=QWERTY;hw=Automatic"], heartbeat: recent).added)
    }

    func testWithoutAListAKeyboardThatRanInTheLastDayCounts() {
        let recent = KeyboardHeartbeat(seenAt: now.addingTimeInterval(-86_399), hasFullAccess: true)
        XCTAssertTrue(status(heartbeat: recent).added)
        XCTAssertTrue(status(heartbeat: recent).fullAccess)
        for seenAt in [now.addingTimeInterval(-86_400), now.addingTimeInterval(1)] {
            let other = KeyboardHeartbeat(seenAt: seenAt, hasFullAccess: true)
            XCTAssertFalse(status(heartbeat: other).added)
            XCTAssertFalse(status(heartbeat: other).fullAccess)
        }
        XCTAssertFalse(status(heartbeat: KeyboardHeartbeat(seenAt: now, hasFullAccess: false)).fullAccess)
        XCTAssertFalse(status().added)
    }

    func testAHeartbeatIsReadBackAndADamagedOneIsNot() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        for access in [true, false] {
            let value = KeyboardHeartbeat(seenAt: now, hasFullAccess: access)
            try value.write(root: root)
            XCTAssertEqual(KeyboardHeartbeat.read(root: root, now: now), value)
        }
        try KeyboardHeartbeat(seenAt: now.addingTimeInterval(1), hasFullAccess: true).write(root: root)
        XCTAssertNil(KeyboardHeartbeat.read(root: root, now: now))
        try Data("damaged".utf8).write(to: root.appendingPathComponent("keyboard-status.json"))
        XCTAssertNil(KeyboardHeartbeat.read(root: root, now: now))
        try Data(repeating: 32, count: 4097).write(to: root.appendingPathComponent("keyboard-status.json"))
        XCTAssertNil(KeyboardHeartbeat.read(root: root, now: now))
        XCTAssertNil(KeyboardHeartbeat.read(root: nil, now: now))
    }

    private func status(keyboards: [String]? = nil, access: Bool = false, heartbeat: KeyboardHeartbeat? = nil) -> KeyboardStatus {
        KeyboardStatus(keyboards: keyboards, access: access, heartbeat: heartbeat, now: now)
    }
}
