import AVFoundation
import XCTest
@testable import Hushpen

final class ReadAloudTests: XCTestCase {
    func testTheCoresSamplesBecomeAPlayableBuffer() throws {
        let format = try XCTUnwrap(AVAudioFormat(standardFormatWithSampleRate: 24_000, channels: 1))
        // 0, 16384, -32768 as little-endian pairs, and half a sample that is left out.
        let buffer = try XCTUnwrap(speechBuffer(pcm: Data([0x00, 0x00, 0x00, 0x40, 0x00, 0x80, 0x01]), format: format))
        XCTAssertEqual(buffer.frameLength, 3)
        let samples = try XCTUnwrap(buffer.floatChannelData)[0]
        XCTAssertEqual([samples[0], samples[1], samples[2]], [0, 0.5, -1])
        XCTAssertNil(speechBuffer(pcm: Data(), format: format))
    }

    func testAStoppedOutputTakesNoMoreSound() throws {
        let output = SpeechOutput { XCTFail("Nothing may play.") }
        output.stop()
        XCTAssertFalse(output.audio(sampleRate: 24_000, pcm: Data([0, 0])))
        try output.finish()
    }

    func testTheChosenModelIsUsedAndElseTheFirstDownloadedOne() {
        func model(_ id: String, ready: Bool) -> VoiceModel {
            VoiceModel(id: id, name: id, description: "", bytes: 1, ready: ready, gated: false, sourcePage: "")
        }
        let models = [model("a", ready: false), model("b", ready: true), model("c", ready: false)]
        XCTAssertEqual(ReadAloudModel.current(of: models, chosen: "c")?.id, "c")
        XCTAssertEqual(ReadAloudModel.current(of: models, chosen: "")?.id, "b")
        XCTAssertEqual(ReadAloudModel.current(of: models, chosen: "gone")?.id, "b")
        XCTAssertEqual(ReadAloudModel.current(of: [models[0], models[2]], chosen: "")?.id, "a")
        XCTAssertNil(ReadAloudModel.current(of: [], chosen: "a"))
    }
}

/// The voice models, and the voices that a person made with an earlier version. Nothing here downloads.
@MainActor
final class VoiceModelTests: XCTestCase {
    private var folder: URL!
    private var settings: UserDefaults!
    private var tokens: TokenStore!
    private var model: ReadAloudModel!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        settings = UserDefaults(suiteName: folder.lastPathComponent)
        // Never the token of the person who runs the tests.
        tokens = TokenStore(service: folder.lastPathComponent)
        model = ReadAloudModel(data: folder, tokens: tokens, settings: settings)
        await model.open()
    }

    override func tearDown() async throws {
        tokens.delete()
        settings.removePersistentDomain(forName: folder.lastPathComponent)
        try FileManager.default.removeItem(at: folder)
        model = nil
    }

    func testTheTokenIsKeptReplacedAndRemoved() throws {
        XCTAssertNil(tokens.read())
        try tokens.save("first")
        try tokens.save("second")
        XCTAssertEqual(tokens.read(), "second")
        tokens.delete()
        XCTAssertNil(tokens.read())
    }

    func testAGatedDownloadAsksForATokenAndAsksAgainWithTheReason() async throws {
        let entry = try XCTUnwrap(model.models.first { $0.id == ReadAloudModel.cloningModel })
        XCTAssertTrue(entry.gated)
        XCTAssertNotNil(URL(string: entry.sourcePage))
        let entries = [entry, try XCTUnwrap(model.missingJapanese)]
        await model.download(entries)
        let first = try XCTUnwrap(model.asking)
        XCTAssertEqual(first.entries, entries, "every download goes on after the answer")
        XCTAssertEqual(first.reason, "")
        XCTAssertTrue(model.downloads.isEmpty)

        // The core refuses a token with a space before it asks the internet.
        try model.answer(first, token: "not a token")
        XCTAssertTrue(model.hasToken)
        XCTAssertNil(model.asking)
        await model.resume()
        let second = try XCTUnwrap(model.asking)
        XCTAssertTrue(second.reason.hasPrefix("Hugging Face did not accept the token."), second.reason)
        XCTAssertTrue(model.downloads.isEmpty)
        XCTAssertEqual(model.notice, "")

        model.asking = nil
        await model.resume()
        XCTAssertNil(model.asking, "a closed sheet starts nothing")
        model.removeToken()
        XCTAssertFalse(model.hasToken)
        XCTAssertNil(tokens.read())
    }

    func testAChosenModelIsRemembered() async throws {
        await model.choose(ReadAloudModel.cloningModel)
        XCTAssertEqual(model.current?.id, ReadAloudModel.cloningModel)
        XCTAssertFalse(model.voices.isEmpty)
        let next = ReadAloudModel(data: folder, tokens: tokens, settings: settings)
        await next.open()
        XCTAssertEqual(next.current?.id, ReadAloudModel.cloningModel)
        await next.delete(ReadAloudModel.cloningModel)
        XCTAssertNotEqual(next.current?.id, ReadAloudModel.cloningModel, "a deleted model is not chosen anymore")
    }

    func testCancelDuringRefreshStopsTheBatchButAllowsRetry() async {
        let entries = ["one", "two"].map {
            VoiceModel(id: $0, name: $0, description: "", bytes: 1, ready: false, gated: false, sourcePage: "")
        }
        var started: [String] = []
        await model.download(entries, transfer: { id, _, _ in
            started.append(id)
            return true
        }, refresh: {
            await Task.yield()
            self.model.cancelDownload("one")
        })
        XCTAssertEqual(started, ["one"])
        XCTAssertTrue(model.downloads.isEmpty)
        await model.download([entries[1]], transfer: { id, _, _ in
            started.append(id)
            return true
        }, refresh: {})
        XCTAssertEqual(started, ["one", "two"])
    }

    func testThreeTransfersCancelOneAndFailOneIndependently() async {
        let entries = ["one", "two", "three"].map {
            VoiceModel(id: $0, name: $0, description: "", bytes: 1, ready: false, gated: false, sourcePage: "")
        }
        await model.download([entries[0]], transfer: { _, _, first in
            await self.model.download([entries[1]], transfer: { _, _, second in
                await self.model.download([entries[2]], transfer: { _, _, third in
                    XCTAssertEqual(Set(self.model.downloads.keys), Set(entries.map(\.id)))
                    self.model.cancelDownload("one")
                    XCTAssertTrue(first.cancelled())
                    XCTAssertFalse(second.cancelled())
                    XCTAssertFalse(third.cancelled())
                    return true
                }, refresh: {})
                throw MobileError.Failed(detail: "DOWNLOAD_FAILED: connection reset")
            }, refresh: {})
            return false
        }, refresh: {})
        XCTAssertTrue(model.downloads.isEmpty)
        XCTAssertEqual(Array(model.failures.keys), ["two"])
    }

    func testEveryLanguageHasAPreview() {
        XCTAssertEqual(model.languages.count, 9)
        for language in model.languages { XCTAssertNotNil(ReadAloudModel.samples[language.id], language.name) }
        XCTAssertNotNil(model.missingJapanese)
    }

    func testAVoiceFromAnEarlierVersionStaysUntilItIsDeleted() async throws {
        XCTAssertFalse(model.extras.contains { $0.id == "neutts-voice-encoder-q8_0" }, "the part that makes voices is not offered")
        let voice = folder.appendingPathComponent("voices/v1", isDirectory: true)
        try FileManager.default.createDirectory(at: voice, withIntermediateDirectories: true)
        for name in ["reference.wav", "voice.mtv"] { try Data("x".utf8).write(to: voice.appendingPathComponent(name)) }
        try Data(#"{"name":"Me","created_ms":1,"duration_ms":3000,"transcript":"Hello there.","language":"en"}"#.utf8)
            .write(to: voice.appendingPathComponent("voice.json"))
        await model.choose(ReadAloudModel.cloningModel)
        XCTAssertEqual(model.cloned.map(\.name), ["Me"])
        XCTAssertEqual(model.voices.first?.id, "v1", "it is still in the list of voices")
        let renamed = await model.rename("v1", "I")
        XCTAssertTrue(renamed)
        await model.delete(ReadAloudModel.cloningModel)
        XCTAssertEqual(model.cloned.map(\.name), ["I"], "deleting the model leaves the voice")
        await model.deleteVoice("v1")
        XCTAssertTrue(model.cloned.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: voice.path))
    }

    func testADownloadSaysWhatItDoesFromTheFirstMoment() {
        var download = DownloadState()
        XCTAssertEqual(download.text, "Connecting")
        download.queued = true
        XCTAssertEqual(download.text, "Queued")
        download.queued = false
        XCTAssertNil(download.fraction)
        download.total = 73_000_000
        XCTAssertEqual(download.text, "Downloading 0 MB of 73 MB")
        XCTAssertEqual(download.fraction, 0)
        download.verifying = true
        XCTAssertEqual(download.text, "Checking the file")
        XCTAssertNil(download.fraction)
        XCTAssertTrue(download.hint.hasSuffix("Keep Hushpen open until it is done."))
        download.background = true
        XCTAssertTrue(download.hint.hasSuffix("It goes on while you use other apps."))
    }
}
