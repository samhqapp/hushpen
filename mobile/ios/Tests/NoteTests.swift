import AVFoundation
import XCTest
@testable import Hushpen

/// Voice notes and meetings, from the first word to the files on the phone. No microphone and no model.
@MainActor
final class NoteTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() async throws { try FileManager.default.removeItem(at: folder) }

    // MARK: Finding notes

    func testADictationThatBeginsLikeANoteIsOne() {
        for (said, kept) in [
            ("Note to self, buy oat milk.", "Buy oat milk."),
            ("Take a note: the code is on the door", "The code is on the door"),
            ("Make a note that the train leaves at six.", "The train leaves at six."),
            ("Remind me to call Anna tomorrow.", "Remind me to call Anna tomorrow."),
            ("Don\u{2019}t forget to water the plants.", "Don't forget to water the plants."),
            ("Shopping list: eggs, bread", "Shopping list: eggs, bread"),
            ("To-do: send the slides", "To-do: send the slides"),
        ] { XCTAssertEqual(NoteDetector.note(in: said), kept, said) }
    }

    func testOrdinaryTextIsNoNote() {
        for said in ["", "Hi Tom, see you at six.", "To do that, we need more time.", "Note to self", "Noted, thanks.", "I made a note to self yesterday.", "Remember today?"] {
            XCTAssertNil(NoteDetector.note(in: said), said)
        }
    }

    // MARK: What a note shows

    func testANoteWithoutATitleShowsItsFirstLine() {
        var note = Note(text: "Buy oat milk. And bread.")
        XCTAssertEqual(note.shownTitle, "Buy oat milk")
        XCTAssertEqual(note.shared, "Buy oat milk. And bread.")
        note.title = "Shop"
        XCTAssertEqual(note.shownTitle, "Shop")
        note.title = ""
        XCTAssertEqual(note.shownTitle, "Buy oat milk", "a title that is cleared gives the first line back")
        XCTAssertEqual(Note(kind: .meeting).shownTitle, "Meeting")
        let long = Note(text: String(repeating: "word ", count: 40)).shownTitle
        XCTAssertLessThanOrEqual(long.count, 61)
        XCTAssertTrue(long.hasSuffix("word\u{2026}"))
    }

    func testAMeetingIsSharedAndFoundByItsSpeakers() {
        var note = Note(kind: .meeting)
        note.parts = [.init(start: 0, end: 5, speaker: 0, text: "Shall we start?"), .init(start: 65, end: 70, speaker: 1, text: "Yes.")]
        note.names[1] = "Anna"
        XCTAssertEqual(note.shared, "Shall we start?\n\nSpeaker 1 (0:00)\nShall we start?\n\nAnna (1:05)\nYes.")
        XCTAssertTrue(note.matches("anna start"))
        XCTAssertFalse(note.matches("anna budget"))
        XCTAssertEqual(clock(3_723), "1:02:03")
    }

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

    func testNotesAreKeptChangedAndDeleted() async throws {
        let repository = try await Task.detached { [folder = folder!] in try PhoneRepository(data: folder) }.value
        defer { repository.engine.shutdown(); repository.localCleanup.shutdown() }
        // A recording that iOS cut off.
        let store = try NoteStore(data: folder)
        let cut = Note(kind: .meeting, createdAt: Date(timeIntervalSince1970: 1_000))
        try store.save(cut)
        try write(tone: 2, silence: 0, to: store.recording(cut.id))

        let notes = try NotesModel(repository: repository)
        XCTAssertEqual(notes.note(cut.id)?.state, .waiting, "what was recorded until then becomes text later")
        XCTAssertEqual(try XCTUnwrap(notes.note(cut.id)).seconds, 2, accuracy: 0.01)
        notes.keep(dictation: "See you at six.")
        XCTAssertEqual(notes.notes.count, 1, "ordinary text is no note")
        notes.keep(dictation: "Note to self, buy milk")
        let id = try XCTUnwrap(notes.notes.first?.id)
        XCTAssertEqual(notes.note(id)?.text, "Buy milk")
        notes.rename(id, " Shop ")
        notes.edit(id, part: 0, "Buy oat milk")
        notes.edit(id, part: 7, "nothing")
        notes.process()
        XCTAssertEqual(notes.note(cut.id)?.state, .waiting, "without a speech model a note waits")

        let again = try NotesModel(repository: repository)
        XCTAssertEqual(again.note(id)?.title, "Shop")
        XCTAssertEqual(again.note(id)?.text, "Buy oat milk")
        again.delete(id)
        again.delete(cut.id)
        XCTAssertTrue(try NotesModel(repository: repository).notes.isEmpty)
    }

    func testTheRecordingOfADictationWithoutTextBecomesANote() async throws {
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

    func testOnlyAFinishedNoteWithItsRecordingIsTranscribedAgain() async throws {
        let repository = try await Task.detached { [folder = folder!] in try PhoneRepository(data: folder) }.value
        defer { repository.engine.shutdown(); repository.localCleanup.shutdown() }
        let store = try NoteStore(data: folder)
        var meeting = Note(kind: .meeting, state: .done), noAudio = Note(text: "Buy milk")
        meeting.seconds = 2
        meeting.parts = [.init(start: 0, end: 2, text: "Hello")]
        noAudio.title = "Shop"
        try store.save(meeting)
        try store.save(noAudio)
        try write(tone: 2, silence: 0, to: store.recording(meeting.id))
        let notes = try NotesModel(repository: repository)
        notes.transcribeAgain(meeting.id)
        XCTAssertEqual(notes.note(meeting.id)?.state, .waiting)
        XCTAssertEqual(notes.note(meeting.id)?.parts, [])
        notes.transcribeAgain(noAudio.id)
        XCTAssertEqual(notes.note(noAudio.id)?.text, "Buy milk", "a text without a recording is never thrown away")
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
