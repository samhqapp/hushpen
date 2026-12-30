import os
import XCTest
@testable import Hushpen

final class SystemVoiceTests: XCTestCase {
    func testTheWordsAndTheSpeedComeOutOfTheMarkup() {
        let speech = SpeechText(ssml: """
        <?xml version="1.0"?><speak version="1.1" xmlns="http://www.w3.org/2001/10/synthesis" xml:lang="en-US"><prosody rate="150%">\
        Tom &amp; Ann<break time="1s"/>meet at <sub alias="noon">12</sub>.</prosody></speak>
        """)
        XCTAssertEqual(speech.text, "Tom & Ann\nmeet at noon.")
        XCTAssertEqual(speech.speed, 1.5)
        XCTAssertEqual(SpeechText(ssml: "3 < 4, not markup").text, "3 < 4, not markup")
        XCTAssertEqual(SpeechText(ssml: "<speak><prosody rate=\"900%\">Hi</prosody></speak>").speed, 2, "the core has a limit")
        XCTAssertEqual(SpeechText(ssml: "<speak></speak>").parts, [])
    }

    func testEveryWayToWriteASpeedIsRead() {
        XCTAssertEqual(SpeechText.speed("80%"), 0.8)
        XCTAssertEqual(SpeechText.speed("+20%"), 1.2)
        XCTAssertEqual(SpeechText.speed("-50%"), 0.5)
        XCTAssertEqual(SpeechText.speed("1.25"), 1.25)
        XCTAssertEqual(SpeechText.speed("x-fast"), 2)
        XCTAssertNil(SpeechText.speed("soon"))
    }

    func testALongTextIsCutBetweenWordsForTheCore() {
        let words = Array(repeating: "fünfzehn", count: 5_000).joined(separator: " ")
        let parts = SpeechText(ssml: "<speak>\(words)</speak>").parts
        XCTAssertGreaterThan(parts.count, 1)
        XCTAssertTrue(parts.allSatisfy { $0.utf8.count <= SpeechText.limit })
        XCTAssertEqual(parts.joined(separator: " "), words)
    }

    func testTheReaderWaitsForSoundAndHearsTheEnd() {
        let feed = SpeechFeed()
        let job = feed.begin()
        DispatchQueue.global().async {
            _ = feed.add([1, 2, 3], to: job)
            usleep(50_000)
            _ = feed.add([4, 5], to: job)
            feed.end(job)
        }
        XCTAssertEqual(read(feed).0, [1, 2, 3, 4], "it waited for the fourth sample")
        let last = read(feed)
        XCTAssertEqual(last.0, [5, 0, 0, 0])
        XCTAssertTrue(last.1)
    }

    func testSpeechGoesOnAfterAPause() async {
        let feed = SpeechFeed()
        let job = feed.begin()
        // 16 s of sound in blocks of 2 s. Nobody reads at first, as while the speech is paused.
        DispatchQueue.global().async {
            for _ in 0..<8 { _ = feed.add([Float](repeating: 1, count: 48_000), to: job) }
            feed.end(job)
        }
        try? await Task.sleep(for: .milliseconds(300))
        let ended = expectation(description: "the reader hears the end")
        DispatchQueue.global().async {
            var block = [Float](repeating: 0, count: 4_800), heard = 0
            while !block.withUnsafeMutableBufferPointer({ feed.fill($0) }) { heard += block.count }
            XCTAssertEqual(heard + block.count, 384_000, "no sound is lost")
            ended.fulfill()
        }
        await fulfillment(of: [ended], timeout: 10)
        feed.cancel()
    }

    /// A paused request holds the one voice of every app. It gives way when another request waits, and only then.
    func testAPausedRequestGivesWayToAnotherOne() async {
        let feed = SpeechFeed()
        let job = feed.begin()
        let others = OSAllocatedUnfairLock(initialState: false)
        let ended = expectation(description: "the paused request gives way")
        DispatchQueue.global().async {
            // 6 s of sound, and nobody reads it.
            XCTAssertTrue(feed.add([Float](repeating: 1, count: 144_000), to: job))
            XCTAssertFalse(feed.add([1], to: job, patience: 0.2) { others.withLock { $0 } })
            ended.fulfill()
        }
        try? await Task.sleep(for: .milliseconds(500))
        XCTAssertTrue(feed.isCurrent(job), "with nobody else waiting it waits on")
        others.withLock { $0 = true }
        await fulfillment(of: [ended], timeout: 2)
        XCTAssertFalse(feed.isCurrent(job))
        XCTAssertTrue(read(feed).1, "the reader hears the end")
    }

    func testACanceledRequestEndsAtOnceAndTakesNoMoreSound() {
        let feed = SpeechFeed()
        let job = feed.begin()
        XCTAssertTrue(feed.add([1], to: job))
        feed.cancel()
        XCTAssertFalse(feed.add([2], to: job))
        XCTAssertTrue(read(feed).1)
        let next = feed.begin()
        feed.end(job)
        XCTAssertTrue(feed.isCurrent(next), "the end of an old request does not end the new one")
        XCTAssertTrue(feed.add([3], to: next))
    }

    func testTheVoicesAreSharedAsLinksAndTakenAwayWithTheModel() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let source = folder.appendingPathComponent("app", isDirectory: true), root = folder.appendingPathComponent("group", isDirectory: true)
        try FileManager.default.createDirectory(at: source, withIntermediateDirectories: true)
        let file = source.appendingPathComponent("model.bin")
        try Data([1, 2, 3]).write(to: file)
        let voice = SystemVoice(VoiceChoice(id: "imogen", name: "Imogen (British, female)", language: "en-GB"))
        XCTAssertEqual(voice, SystemVoice(id: "imogen", name: "Imogen", language: "en-GB", female: true))
        XCTAssertFalse(SystemVoice(VoiceChoice(id: "hugh", name: "Hugh (British, male)", language: "en-GB")).female)

        var value = SystemVoices(model: "phonon", bytes: 3, voices: [voice])
        XCTAssertNil(SystemVoices.read(root))
        XCTAssertTrue(try SystemVoices.update(value, source: source, root: root))
        XCTAssertFalse(try SystemVoices.update(value, source: source, root: root), "nothing is new")
        let shared = root.appendingPathComponent("models/tts/phonon/model.bin")
        let number = { (url: URL) in try FileManager.default.attributesOfItem(atPath: url.path)[.systemFileNumber] as? Int }
        XCTAssertEqual(try number(shared), try number(file), "one file under two names takes no more space")

        value.chosen = "imogen"
        XCTAssertFalse(try SystemVoices.update(value, source: source, root: root), "iOS has the same voices as before")
        XCTAssertEqual(SystemVoices.read(root)?.preferred, voice)
        XCTAssertTrue(try SystemVoices.update(nil, source: nil, root: root))
        XCTAssertFalse(FileManager.default.fileExists(atPath: root.path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path), "the app keeps its own")
    }

    private func read(_ feed: SpeechFeed) -> ([Float], Bool) {
        var samples = [Float](repeating: -1, count: 4)
        let over = samples.withUnsafeMutableBufferPointer { feed.fill($0) }
        return (samples, over)
    }
}
