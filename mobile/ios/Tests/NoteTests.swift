import AVFoundation
import XCTest
@testable import Hushpen

/// The notes that earlier versions left on the phone, and the recordings of dictations without text. No microphone and no model.
@MainActor
final class NoteTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws { try FileManager.default.removeItem(at: folder) }

    // MARK: Parts

    func testALongRecordingIsCutWhereItIsQuiet() {
        var levels = [Float](repeating: -20, count: 1_500)
        levels[450] = -60
        levels[900] = -60
        let parts = Recording.parts(seconds: 150, turns: [], levels: levels, step: 0.1)
        XCTAssertEqual(parts.count, 3)
        for (part, start) in zip(parts, [0, 45.05, 90.05]) { XCTAssertEqual(part.start, start, accuracy: 0.001) }
        XCTAssertEqual(parts.last?.end, 150)
        XCTAssertTrue(parts.allSatisfy { $0.end - $0.start <= Recording.longest })
    }

    func testThePartsFollowTheSpeakersAndNeverOverlap() {
        let parts = Recording.parts(seconds: 30, turns: [(0, 0.5, 4), (0, 5, 9), (1, 9.1, 12), (0, 20, 29.9)], levels: [], step: 0.1)
        XCTAssertEqual(parts.map(\.speaker), [0, 1, 0], "a short pause does not end a turn")
        for (one, next) in zip(parts, parts.dropFirst()) { XCTAssertLessThanOrEqual(one.end, next.start) }
        XCTAssertEqual(try XCTUnwrap(parts.last).end, 30, accuracy: 0.001)
    }

    func testTheTextOfOneSpeakerJoinsAndSilenceGoes() {
        let joined = NotesModel.joined([
            .init(start: 0, end: 10, speaker: 0, text: "One."), .init(start: 10, end: 20, speaker: 0, text: "Two."),
            .init(start: 20, end: 25, speaker: 1, text: ""), .init(start: 25, end: 30, speaker: 1, text: "Three."),
        ])
        XCTAssertEqual(joined.map(\.text), ["One. Two.", "Three."])
        XCTAssertEqual(joined.first?.end, 20)
    }

    // MARK: Files

    func testARecordingIsCutAndShrunkAndSilenceIsLeftOut() throws {
        let source = folder.appendingPathComponent("recording.caf"), piece = folder.appendingPathComponent("piece.wav"), small = folder.appendingPathComponent("audio.m4a")
        try write(tone: 2, silence: 2, to: source)
        XCTAssertTrue(try Recording.cut(source, .init(start: 0.5, end: 1.5), to: piece))
        XCTAssertEqual(try Recording.seconds(piece), 1, accuracy: 0.01)
        XCTAssertFalse(try Recording.cut(source, .init(start: 2.5, end: 3.5), to: folder.appendingPathComponent("silent.wav")))
        let levels = try Recording.levels(source)
        XCTAssertEqual(levels.count, 40)
        XCTAssertGreaterThan(levels[5], levels[35] + 30)
        try Recording.shrink(source, to: small)
        XCTAssertEqual(try Recording.seconds(small), 4, accuracy: 0.2)
        XCTAssertTrue(FileManager.default.fileExists(atPath: source.path), "the caller removes the original")
    }

    func testTheStoreKeepsNotesOutOfBackupsAndFindsTheirAudio() throws {
        let store = try NoteStore(data: folder)
        var old = Note(kind: .meeting, createdAt: Date(timeIntervalSince1970: 1_000), state: .done)
        old.names[0] = "Anna"
        let new = Note(text: "Buy milk")
        try store.save(old)
        try store.save(new)
        XCTAssertEqual(store.all().map(\.id), [new.id, old.id])
        XCTAssertEqual(store.all().last?.names, [0: "Anna"])
        XCTAssertEqual(try folder.appendingPathComponent("notes").resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
        XCTAssertNil(store.audio(old.id))
        try Data(count: 1_000).write(to: store.recording(old.id))
        XCTAssertEqual(store.audioBytes(), 1_000)
        try store.delete(old.id)
        XCTAssertEqual(store.all().map(\.id), [new.id])
    }

    // MARK: The model

    func testTheNotesOfAnEarlierVersionStay() async throws {
        let repository = try await Task.detached { [folder = folder!] in try PhoneRepository(data: folder) }.value
        defer { repository.engine.shutdown(); repository.localCleanup.shutdown() }
        // A recording that iOS cut off.
        let store = try NoteStore(data: folder)
        let cut = Note(kind: .meeting, createdAt: Date(timeIntervalSince1970: 1_000))
        try store.save(cut)
        try write(tone: 2, silence: 0, to: store.recording(cut.id))
        var shop = Note(text: "Buy oat milk")
        shop.title = "Shop"
        try store.save(shop)

        let notes = try NotesModel(repository: repository)
        XCTAssertEqual(notes.note(cut.id)?.state, .waiting, "what was recorded until then becomes text later")
        XCTAssertEqual(try XCTUnwrap(notes.note(cut.id)).seconds, 2, accuracy: 0.01)
        notes.process()
        XCTAssertEqual(notes.note(cut.id)?.state, .waiting, "without a speech model a note waits")
        XCTAssertTrue(notes.rescued.isEmpty, "Home shows only the recordings of dictations")

        let again = try NotesModel(repository: repository)
        XCTAssertEqual(again.note(shop.id)?.title, "Shop")
        XCTAssertEqual(again.note(shop.id)?.text, "Buy oat milk")
        XCTAssertNotNil(again.audio(cut.id))
        XCTAssertTrue(try repository.history.page(query: "", after: nil, limit: 10).entries.isEmpty)
    }

    func testTheTextOfASavedDictationGoesToHistoryOnce() async throws {
        let repository = try await Task.detached { [folder = folder!] in try PhoneRepository(data: folder) }.value
        defer { repository.engine.shutdown(); repository.localCleanup.shutdown() }
        let store = try NoteStore(data: folder)
        var spoken = Note(kind: .note, createdAt: Date(timeIntervalSince1970: 1_000), state: .waiting), silent = Note(kind: .note, state: .waiting)
        for note in [spoken, silent] { try write(tone: 2, silence: 0, to: store.recording(note.id)) }
        spoken.seconds = 2
        spoken.rescued = true
        spoken.parts = [.init(start: 0, end: 1, text: "Buy oat milk."), .init(start: 1, end: 2, text: "And bread.")]
        silent.seconds = 2
        silent.rescued = true
        silent.parts = [.init(start: 0, end: 2, text: "")]
        try store.save(spoken)
        try store.save(silent)

        let notes = try NotesModel(repository: repository)
        XCTAssertEqual(notes.rescued.map(\.id), [spoken.id, silent.id], "oldest first")
        notes.moveToHistory(spoken.id)
        notes.moveToHistory(spoken.id)
        notes.moveToHistory(silent.id)
        let kept = try repository.history.page(query: "", after: nil, limit: 10).entries
        XCTAssertEqual(kept.map(\.text), ["Buy oat milk. And bread."])
        XCTAssertEqual(kept.first?.createdMs, 1_000_000)
        XCTAssertEqual(try NotesModel(repository: repository).notes.map(\.id), [silent.id])
        XCTAssertEqual(notes.note(silent.id)?.state, .failed)
        XCTAssertNotNil(notes.audio(silent.id), "without words the recording stays")
    }

    func testTheRecordingOfADictationWithoutTextIsSaved() async throws {
        let repository = try await Task.detached { [folder = folder!] in try PhoneRepository(data: folder) }.value
        defer { repository.engine.shutdown(); repository.localCleanup.shutdown() }
        let notes = try NotesModel(repository: repository), left = folder.appendingPathComponent("dictation", isDirectory: true)
        try FileManager.default.createDirectory(at: left, withIntermediateDirectories: true)
        let failed = folder.appendingPathComponent("session.wav"), short = left.appendingPathComponent("short.wav")
        // The microphone of a dictation writes WAV files.
        for (file, seconds) in [(failed, 2.0), (left.appendingPathComponent("killed.wav"), 3), (short, 0.2)] {
            let source = folder.appendingPathComponent("\(UUID().uuidString).caf")
            try write(tone: 4, silence: 0, to: source)
            XCTAssertTrue(try Recording.cut(source, .init(start: 0, end: seconds), to: file))
        }

        XCTAssertTrue(notes.keep(recording: failed))
        XCTAssertFalse(FileManager.default.fileExists(atPath: failed.path))
        let note = try XCTUnwrap(notes.notes.first)
        XCTAssertEqual(note.state, .waiting)
        XCTAssertEqual(note.rescued, true)
        XCTAssertEqual(note.seconds, 2, accuracy: 0.01)
        XCTAssertEqual(try Recording.seconds(XCTUnwrap(notes.audio(note.id))), 2, accuracy: 0.01, "it still opens after the move")

        notes.keepLeft(in: left)
        XCTAssertEqual(notes.notes.map { Int($0.seconds.rounded()) }.sorted(), [2, 3], "a tap by mistake is no recording")
        XCTAssertFalse(FileManager.default.fileExists(atPath: left.path))

        try FileManager.default.createDirectory(at: left, withIntermediateDirectories: true)
        let unreadable = left.appendingPathComponent("unreadable.wav")
        try Data("invalid".utf8).write(to: unreadable)
        notes.keepLeft(in: left)
        XCTAssertTrue(FileManager.default.fileExists(atPath: unreadable.path))
    }

    private func write(tone: Double, silence: Double, to url: URL) throws {
        let format = try XCTUnwrap(AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1))
        let count = AVAudioFrameCount((tone + silence) * 16_000)
        let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: count))
        buffer.frameLength = count
        for index in 0..<Int(count) {
            buffer.floatChannelData![0][index] = Double(index) < tone * 16_000 ? 0.4 * sinf(Float(index) * 2 * .pi * 300 / 16_000) : 0
        }
        let file = try AVAudioFile(forWriting: url, settings: format.settings)
        try file.write(from: buffer)
        file.close()
    }
}
