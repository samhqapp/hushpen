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

/// The voices that a person clones. Nothing here downloads.
@MainActor
final class CloneVoiceTests: XCTestCase {
    private var folder: URL!
    private var settings: UserDefaults!
    private var tokens: TokenStore!
    private var model: ReadAloudModel!
    private var repository: PhoneRepository!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        settings = UserDefaults(suiteName: folder.lastPathComponent)
        // Never the token of the person who runs the tests.
        tokens = TokenStore(service: folder.lastPathComponent)
        repository = try await Task.detached { [folder = folder!] in try PhoneRepository(data: folder) }.value
        model = ReadAloudModel(data: folder, tokens: tokens, settings: settings)
        await model.open()
    }

    override func tearDown() async throws {
        repository.engine.shutdown()
        repository.localCleanup.shutdown()
        tokens.delete()
        settings.removePersistentDomain(forName: folder.lastPathComponent)
        try FileManager.default.removeItem(at: folder)
        model = nil
        repository = nil
    }

    private func neutts() throws -> VoiceModel {
        try XCTUnwrap(model.missing.first { $0.id == ReadAloudModel.cloningModel })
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
        let entry = try neutts()
        XCTAssertTrue(entry.gated)
        XCTAssertNotNil(URL(string: entry.sourcePage))
        await model.download(model.missing)
        let first = try XCTUnwrap(model.asking)
        XCTAssertEqual(first.entries, model.missing, "every download goes on after the answer")
        XCTAssertEqual(first.reason, "")
        XCTAssertNil(model.downloading)

        // The core refuses a token with a space before it asks the internet.
        try model.answer(first, token: "not a token")
        XCTAssertTrue(model.hasToken)
        XCTAssertNil(model.asking)
        await model.resume()
        let second = try XCTUnwrap(model.asking)
        XCTAssertTrue(second.reason.hasPrefix("Hugging Face did not accept the token."), second.reason)
        XCTAssertNil(model.downloading)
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
            self.model.cancelDownload()
        })
        XCTAssertEqual(started, ["one"])
        XCTAssertNil(model.downloading)
        await model.download([entries[1]], transfer: { id, _, _ in
            started.append(id)
            return true
        }, refresh: {})
        XCTAssertEqual(started, ["one", "two"])
    }

    func testEveryLanguageHasAPreview() {
        XCTAssertEqual(model.languages.count, 9)
        for language in model.languages { XCTAssertNotNil(ReadAloudModel.samples[language.id], language.name) }
        XCTAssertNotNil(model.missingJapanese)
    }

    /// Three seconds of a tone, as an audio file that the person chose.
    private func recording(_ name: String, seconds: Double = 3) throws -> URL {
        let url = folder.appendingPathComponent(name)
        let format = try XCTUnwrap(AVAudioFormat(standardFormatWithSampleRate: 44_100, channels: 1))
        let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(44_100 * seconds)))
        buffer.frameLength = buffer.frameCapacity
        for frame in 0..<Int(buffer.frameLength) { buffer.floatChannelData![0][frame] = 0.3 * sin(Float(frame) * 0.06) }
        let file = try AVAudioFile(forWriting: url, settings: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 44_100, AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16,
        ])
        try file.write(from: buffer)
        file.close()
        return url
    }

    func testAnErrorLeavesTheRecordingAndTheWordsInPlace() async throws {
        var draft: VoiceDraft? = VoiceDraft(model: model)
        let good = try recording("good.wav"), bad = folder.appendingPathComponent("bad.wav")
        try Data("no audio".utf8).write(to: bad)
        await draft?.use(good, repository)
        let clip = try XCTUnwrap(draft?.clip), file = try XCTUnwrap(draft?.file)
        XCTAssertEqual(Double(clip.durationMs), 3_000, accuracy: 200)
        XCTAssertFalse(clip.cut)
        XCTAssertEqual(draft?.clipNotice, "")
        XCTAssertTrue(FileManager.default.fileExists(atPath: good.path), "a chosen file belongs to the person")

        await draft?.use(bad, repository)
        XCTAssertNotEqual(draft?.clipNotice, "")
        XCTAssertEqual(draft?.file, file)
        XCTAssertEqual(draft?.preparing, false)

        await draft?.create()
        XCTAssertEqual(draft?.notice, "Type the words you say in the recording.")
        draft?.words = "Hello there."
        await draft?.create()
        XCTAssertEqual(draft?.notice, "Give the voice a name.")
        draft?.name = "Me"
        await draft?.create()
        XCTAssertEqual(draft?.notice, "Download NeuTTS Mini 1 first.")
        XCTAssertNil(draft?.made)
        XCTAssertEqual(draft?.words, "Hello there.")
        XCTAssertEqual(draft?.name, "Me")
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path))

        draft = nil
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path), "the recording goes with the page")
    }

    func testTheSpeechEngineGetsTheClipAt16Kilohertz() throws {
        let target = folder.appendingPathComponent("speech.wav")
        try Recording.forSpeech(recording("clip.wav"), to: target)
        let file = try AVAudioFile(forReading: target)
        XCTAssertEqual(file.fileFormat.sampleRate, 16_000)
        XCTAssertEqual(Double(file.length) / 16_000, 3, accuracy: 0.05)
    }
}
