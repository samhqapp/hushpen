import Foundation
import XCTest
@testable import Hushpen

final class FlowSessionTests: XCTestCase {
    private var root: URL!
    private var store: FlowSessionStore!
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        store = try FlowSessionStore(root: root)
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: root)
    }

    func testTimeoutCannotEraseAResultOrReplaceAnotherSession() throws {
        let app = try FlowSessionStore(root: root)
        let first = try store.begin(now: now)
        let recording = try app.request(for: first.url, now: now)
        XCTAssertNil(try store.begin(replacing: first, now: now))
        try app.complete(id: recording.id, text: "Saved", now: now)
        XCTAssertNil(try store.expireRecording(id: recording.id, now: now))
        XCTAssertThrowsError(try store.cancel(id: recording.id, now: now))
        XCTAssertEqual(try store.consume(id: recording.id, now: now), "Saved")
        XCTAssertNil(try app.consume(id: recording.id, now: now))
        XCTAssertNil(try store.expireRecording(id: recording.id, now: now))
        let consumed = try store.current(now: now)
        let second = try app.begin(now: now)
        _ = try app.request(for: second.url, now: now)
        XCTAssertNil(try store.begin(replacing: consumed, now: now))
        XCTAssertNil(try store.begin(replacing: nil, now: now))
        XCTAssertNil(try store.expireRecording(id: first.id, now: now))
        XCTAssertTrue(try app.mayRecord(id: second.id, now: now))
        let next = try XCTUnwrap(store.expireRecording(id: second.id, now: now))
        XCTAssertEqual(next.state, .pending)
        XCTAssertEqual(try app.current(now: now), next)
    }

    @MainActor
    func testCancellingASleepingWatchCannotWriteOrClearItsSuccessor() async throws {
        let watch = RecordingWatch()
        let local = try XCTUnwrap(store)
        let first = try local.begin()
        _ = try local.request(for: first.url)
        watch.start(first.id) { _ = try? local.expireRecording(id: first.id) }
        let old = try XCTUnwrap(watch.task)
        await Task.yield()
        let second = UUID()
        watch.start(second) {}
        defer { watch.cancel() }
        await old.value
        XCTAssertEqual(watch.id, second)
        XCTAssertTrue(try local.mayRecord(id: first.id))
    }

    func testPulseRetriesMissedCommandsAndIgnoresLateSignals() throws {
        let app = try FlowSessionStore(root: root)
        for cancel in [false, true] {
            let request = try store.begin(now: now)
            _ = try app.request(for: request.url, now: now)
            if cancel { try store.cancel(id: request.id, now: now) }
            else { try store.stop(id: request.id, now: now) }
            XCTAssertThrowsError(try DictationModel.signal(for: request.id, state: "listening") {
                throw CocoaError(.fileReadNoPermission)
            })
            func pulse(_ state: String) throws -> DictationModel.Signal? {
                try DictationModel.signal(for: request.id, state: state) { try app.current(now: now) }
            }
            XCTAssertEqual(try pulse("listening"), cancel ? .cancel : .finish)
            XCTAssertNil(try pulse(cancel ? "cancelled" : "transcribing"))
            let next = try store.begin(now: now)
            XCTAssertEqual(try pulse("listening"), .superseded)
            XCTAssertEqual(try app.current(now: now), next)
        }
    }

    func testResultIsHandedOverOnceWhereverTheCursorIsNow() throws {
        let request = try store.begin(now: now)
        let claimed = try store.request(for: request.url, now: now)
        XCTAssertEqual(claimed.id, request.id)
        try store.complete(id: request.id, text: "Hello world.", now: now)
        let reopened = try FlowSessionStore(root: root)
        XCTAssertEqual(try reopened.consume(id: request.id, now: now), "Hello world.")
        XCTAssertNil(try store.consume(id: request.id, now: now))
        XCTAssertNil(try store.current(now: now)?.text)
        XCTAssertEqual(try store.current(now: now)?.state, .consumed)
    }

    func testOnlyFinishedTextOfTheLiveSessionCanBeConsumed() throws {
        let session = try store.begin(now: now)
        XCTAssertNil(try store.consume(id: session.id, now: now))
        _ = try store.request(for: session.url, now: now)
        XCTAssertNil(try store.consume(id: session.id, now: now))
        try store.complete(id: session.id, text: "Ready", now: now)
        XCTAssertNil(try store.consume(id: UUID(), now: now))
        XCTAssertNil(try store.consume(id: session.id, now: now.addingTimeInterval(600)))
        XCTAssertEqual(try store.current(now: now)?.state, .completed)

        let cancelled = try store.begin(now: now)
        _ = try store.request(for: cancelled.url, now: now)
        try store.cancel(id: cancelled.id, now: now)
        XCTAssertNil(try store.consume(id: cancelled.id, now: now))
    }

    func testCancelledAndReplacedRequestsCannotFinish() throws {
        let first = try store.begin(now: now)
        _ = try store.request(for: first.url, now: now)
        try store.cancel(id: first.id, now: now)
        XCTAssertThrowsError(try store.complete(id: first.id, text: "late", now: now))
        let second = try store.begin(now: now)
        XCTAssertThrowsError(try store.request(for: first.url, now: now))
        XCTAssertEqual(try store.current(now: now)?.id, second.id)
    }

    func testKeyboardCommandsPersistOnlyForTheirLiveSession() throws {
        let session = try store.begin(now: now)
        XCTAssertEqual(try store.current(now: now)?.command, .start)
        XCTAssertFalse(try store.mayRecord(id: session.id, now: now))
        XCTAssertThrowsError(try store.stop(id: session.id, now: now))
        _ = try store.request(for: session.url, now: now)
        XCTAssertNil(try store.current(now: now)?.command)
        XCTAssertTrue(try store.mayRecord(id: session.id, now: now))
        XCTAssertFalse(try store.mayRecord(id: UUID(), now: now))
        XCTAssertThrowsError(try store.stop(id: UUID(), now: now))
        XCTAssertThrowsError(try store.stop(id: session.id, now: now.addingTimeInterval(600)))
        try store.stop(id: session.id, now: now)
        let reopened = try FlowSessionStore(root: root)
        XCTAssertEqual(try reopened.current(now: now)?.command, .stop)
        XCTAssertEqual(try reopened.current(now: now)?.state, .recording)
        XCTAssertFalse(try reopened.mayRecord(id: session.id, now: now))
        try store.complete(id: session.id, text: "Finished", now: now)
        XCTAssertNil(try store.current(now: now)?.command)
        XCTAssertFalse(try store.mayRecord(id: session.id, now: now))
        XCTAssertThrowsError(try store.stop(id: session.id, now: now))

        let next = try store.begin(now: now)
        _ = try store.request(for: next.url, now: now)
        try store.cancel(id: next.id, now: now)
        XCTAssertEqual(try reopened.current(now: now)?.command, .cancel)
        XCTAssertFalse(try reopened.mayRecord(id: next.id, now: now))
        XCTAssertThrowsError(try store.stop(id: next.id, now: now))

        try store.resume(id: next.id, now: now)
        XCTAssertNil(try reopened.current(now: now)?.command)
        XCTAssertTrue(try reopened.mayRecord(id: next.id, now: now))
        _ = try store.begin(now: now)
        XCTAssertFalse(try reopened.mayRecord(id: next.id, now: now))
        XCTAssertThrowsError(try store.stop(id: next.id, now: now))
    }

    func testExpiredRequestCannotRecordAfterPermissionReturns() throws {
        let session = try store.begin(now: now)
        _ = try store.request(for: session.url, now: now)
        XCTAssertFalse(try store.mayRecord(id: session.id, now: now.addingTimeInterval(600)))
    }

    func testSessionChangeNotifiesWithoutARefreshTimer() async throws {
        let changed = expectation(description: "A session change reaches the other process observer")
        let observation = try FlowSessionObservation { changed.fulfill() }
        defer { withExtendedLifetime(observation) {} }
        _ = try store.begin(now: now)
        await fulfillment(of: [changed], timeout: 2)
    }

    func testFutureAndUsedRequestsCannotStart() throws {
        let session = try store.begin(now: now)
        XCTAssertThrowsError(try store.request(for: session.url, now: now.addingTimeInterval(-1)))
        _ = try store.request(for: session.url, now: now)
        XCTAssertThrowsError(try store.request(for: session.url, now: now))
        XCTAssertThrowsError(try store.request(for: session.url, now: now.addingTimeInterval(600)))
        XCTAssertNil(try store.current(now: now.addingTimeInterval(600)))
    }

    /// The microphone of a keyboard that stayed open for longer than a request lives.
    func testAnOldRequestStillStartsOnceWithItsFullTime() throws {
        let session = try store.begin(now: now), late = now.addingTimeInterval(3_600)
        let started = try store.request(for: session.url, now: late)
        XCTAssertEqual(started.state, .recording)
        XCTAssertEqual(started.expiresAt, late.addingTimeInterval(600))
        XCTAssertThrowsError(try store.request(for: session.url, now: late))
    }

    func testAnEditKeepsTheSelectionUntilTheTextIsHandedOver() throws {
        let session = try store.begin(now: now)
        XCTAssertThrowsError(try store.edit(id: session.id, selection: "  ", now: now))
        XCTAssertThrowsError(try store.edit(id: session.id, selection: String(repeating: "a", count: FlowSessionStore.selectionLimit + 1), now: now))
        try store.edit(id: session.id, selection: "old words", now: now)
        XCTAssertEqual(try store.request(for: session.url, now: now).selection, "old words")
        XCTAssertThrowsError(try store.edit(id: session.id, selection: "late", now: now))
        try store.complete(id: session.id, text: "new words", now: now)
        XCTAssertEqual(try store.current(now: now)?.selection, "old words")
        XCTAssertNil(try store.begin(now: now).selection)
    }

    func testASessionThatIsOverKeepsNoTextOfTheOtherApp() throws {
        let file = root.appendingPathComponent("Flow/session.json")
        let stored = { String(decoding: try Data(contentsOf: file), as: UTF8.self) }
        let edit = try store.begin(now: now)
        try store.edit(id: edit.id, selection: "private words", place: "place", before: "private start", now: now)
        let started = try store.request(for: edit.url, now: now)
        try store.cancel(id: edit.id, now: now)
        XCTAssertFalse(try stored().contains("private"))
        XCTAssertNil(try store.current(now: now)?.place)
        try store.resume(id: edit.id, edit: started, now: now)
        let resumed = try XCTUnwrap(store.current(now: now))
        XCTAssertEqual(resumed.selection, "private words", "Recover still changes the selected text")
        XCTAssertEqual(resumed.place, "place")
        XCTAssertEqual(resumed.before, "private start")
        try store.complete(id: edit.id, text: "new words", now: now)
        XCTAssertEqual(try store.consume(id: edit.id, now: now), "new words")
        XCTAssertFalse(try stored().contains("private"))

        let failed = try store.begin(now: now)
        try store.edit(id: failed.id, selection: "private words", before: "private start", now: now)
        _ = try store.request(for: failed.url, now: now)
        try store.fail(id: failed.id, message: "No speech heard", now: now)
        XCTAssertFalse(try stored().contains("private"))

        let abandoned = try store.begin(now: now)
        try store.edit(id: abandoned.id, selection: "private words", before: "private start", now: now)
        _ = try store.request(for: abandoned.url, now: now)
        try store.cancelAbandonedRecording()
        XCTAssertEqual(try store.current(now: now)?.state, .cancelled)
        XCTAssertFalse(try stored().contains("private"))
    }

    func testACleanupStaysOneWhenTheAppTakesItAndTheNextDictationIsNone() throws {
        let session = try store.begin(now: now)
        XCTAssertThrowsError(try store.edit(id: session.id, selection: String(repeating: "a", count: FlowSessionStore.cleanupLimit + 1), cleanup: true, now: now))
        try store.edit(id: session.id, selection: "um old words", cleanup: true, now: now)
        XCTAssertTrue(try store.request(for: session.url, now: now).cleansSelection)
        try store.complete(id: session.id, text: "Old words.", now: now)
        XCTAssertEqual(try store.consume(id: session.id, now: now), "Old words.")
        XCTAssertFalse(try store.begin(now: now).cleansSelection)
        let edit = try store.begin(now: now)
        try store.edit(id: edit.id, selection: "old words", now: now)
        XCTAssertFalse(try store.request(for: edit.url, now: now).cleansSelection)
    }

    func testCancelledSessionResumesOnlyBeforeReplacement() throws {
        let session = try store.begin(now: now)
        _ = try store.request(for: session.url, now: now)
        try store.cancel(id: session.id, now: now)
        XCTAssertEqual(try store.current(now: now)?.state, .cancelled)
        XCTAssertThrowsError(try store.complete(id: session.id, text: "late", now: now))
        XCTAssertThrowsError(try store.resume(id: session.id, now: now.addingTimeInterval(600)))
        try store.resume(id: session.id, now: now)
        XCTAssertThrowsError(try store.resume(id: session.id, now: now))
        try store.complete(id: session.id, text: "Recovered", now: now)
        XCTAssertEqual(try store.consume(id: session.id, now: now), "Recovered")

        let replaced = try store.begin(now: now)
        _ = try store.request(for: replaced.url, now: now)
        try store.cancel(id: replaced.id, now: now)
        _ = try store.begin(now: now)
        XCTAssertThrowsError(try store.resume(id: replaced.id, now: now))
    }

    func testFailedRecordingTellsTheKeyboardWhyAndCannotFinish() throws {
        let session = try store.begin(now: now)
        XCTAssertThrowsError(try store.fail(id: session.id, message: "early", now: now))
        _ = try store.request(for: session.url, now: now)
        XCTAssertThrowsError(try store.fail(id: UUID(), message: "other", now: now))
        XCTAssertThrowsError(try store.fail(id: session.id, message: "late", now: now.addingTimeInterval(600)))
        try store.stop(id: session.id, now: now)
        try store.fail(id: session.id, message: "No speech heard", now: now)

        let failed = try XCTUnwrap(FlowSessionStore(root: root).current(now: now))
        XCTAssertEqual(failed.state, .failed)
        XCTAssertEqual(failed.message, "No speech heard")
        XCTAssertNil(failed.command)
        XCTAssertNil(failed.text)
        XCTAssertFalse(try store.mayRecord(id: session.id, now: now))
        XCTAssertNil(try store.consume(id: session.id, now: now))
        XCTAssertThrowsError(try store.complete(id: session.id, text: "late", now: now))
        XCTAssertThrowsError(try store.stop(id: session.id, now: now))
        XCTAssertThrowsError(try store.resume(id: session.id, now: now))
        XCTAssertThrowsError(try store.fail(id: session.id, message: "again", now: now))

        _ = try store.begin(now: now)
        XCTAssertNil(try store.current(now: now)?.message)
    }

    func testTheTenMinutesStartWhenRecordingStarts() throws {
        let session = try store.begin(now: now)
        let started = now.addingTimeInterval(540)
        let claimed = try store.request(for: session.url, now: started)
        XCTAssertEqual(claimed.createdAt, started)
        XCTAssertEqual(claimed.expiresAt, started.addingTimeInterval(600))
        XCTAssertEqual(try store.current(now: now.addingTimeInterval(700))?.id, session.id)
        XCTAssertTrue(try store.mayRecord(id: session.id, now: started.addingTimeInterval(599)))
        XCTAssertNil(try store.current(now: started.addingTimeInterval(600)))
    }

    func testDuplicateAndUntrustedURLsCannotStartRecording() throws {
        let session = try store.begin(now: now)
        let suffix = session.id.uuidString
        for value in [
            "https://dictate?session=\(suffix)", "hushpen://other?session=\(suffix)",
            "hushpen://dictate/path?session=\(suffix)", "hushpen://dictate?session=\(suffix)&session=\(suffix)",
            "hushpen://dictate?session=\(suffix)#fragment", "hushpen://dictate?session=bad"
        ] {
            XCTAssertThrowsError(try store.request(for: XCTUnwrap(URL(string: value)), now: now))
        }
        _ = try store.request(for: session.url, now: now)
        XCTAssertThrowsError(try store.request(for: session.url, now: now))
    }

    func testEmptyAndOversizedTextLeaveRecordingUnfinished() throws {
        let session = try store.begin(now: now)
        _ = try store.request(for: session.url, now: now)
        XCTAssertThrowsError(try store.complete(id: session.id, text: " \n", now: now))
        XCTAssertThrowsError(try store.complete(id: session.id, text: String(repeating: "a", count: 1_048_577), now: now))
        for character in ["\"", "\\"] {
            let escaped = String(repeating: character, count: 600_000)
            XCTAssertLessThan(escaped.utf8.count, 1_048_576)
            XCTAssertThrowsError(try store.complete(id: session.id, text: escaped, now: now))
            XCTAssertEqual(try store.current(now: now)?.state, .recording)
            XCTAssertNil(try store.current(now: now)?.text)
        }
        XCTAssertEqual(try store.current(now: now)?.state, .recording)
    }

    func testContextDigestKeepsBoundariesAndDoesNotStoreSurroundingText() {
        let first = FlowSessionStore.context(before: "private", after: "text", selection: nil)
        XCTAssertEqual(first.count, 64)
        XCTAssertFalse(first.contains("private"))
        XCTAssertNotEqual(first, FlowSessionStore.context(before: "privatetext", after: "", selection: nil))
        XCTAssertNotEqual(first, FlowSessionStore.context(before: "private", after: "text", selection: ""))
    }

    func testNewRequestReplacesDamagedSessionWithoutHidingIOErrors() throws {
        let file = root.appendingPathComponent("Flow/session.json")
        try Data("broken json".utf8).write(to: file)
        XCTAssertThrowsError(try store.current(now: now))
        let session = try store.begin(now: now)
        XCTAssertEqual(try store.current(now: now)?.id, session.id)
        try FileManager.default.removeItem(at: file)
        try FileManager.default.createDirectory(at: file, withIntermediateDirectories: false)
        XCTAssertThrowsError(try store.begin(now: now))
    }

    func testTwoStoreInstancesCannotConsumeTheSameResult() async throws {
        let session = try store.begin(now: now)
        _ = try store.request(for: session.url, now: now)
        try store.complete(id: session.id, text: "one result", now: now)
        let first = try XCTUnwrap(store)
        let second = try FlowSessionStore(root: root)
        let now = self.now
        let values = try await withThrowingTaskGroup(of: String?.self) { group in
            for store in [first, second] {
                group.addTask {
                    try store.consume(id: session.id, now: now)
                }
            }
            var values: [String] = []
            for try await value in group {
                if let value { values.append(value) }
            }
            return values
        }
        XCTAssertEqual(values, ["one result"])
    }
}
