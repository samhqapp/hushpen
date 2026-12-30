import Foundation
import Observation
import OSLog
import Speakers
import UIKit

/// The notes and meetings: records them, turns them into text one part at a time, and keeps what the person changes.
@Observable @MainActor
final class NotesModel {
    static let findNotesKey = "findNotes"
    static let speakerLabelsKey = "speakerLabels"

    @ObservationIgnored private let repository: PhoneRepository
    @ObservationIgnored private let store: NoteStore
    @ObservationIgnored let speakerModel: SpeakerModel
    @ObservationIgnored private let activity = PhoneActivity()
    @ObservationIgnored private var work: Task<Void, Never>?
    /// The dictation goes first: the engine reads one recording at a time.
    @ObservationIgnored var dictating: @MainActor () -> Bool = { false }

    private(set) var notes: [Note] = []
    /// The note that is being recorded.
    private(set) var current: Note?
    private(set) var recorder: VoiceRecorder?
    /// The note that is being turned into text.
    private(set) var working: UUID?
    private(set) var findingSpeakers = false
    private(set) var speakersReady = false
    /// From 0 to 1 while the speaker model downloads.
    private(set) var speakerDownload: Double?
    var notice = ""
    /// About the speaker model. It shows on the pages of the models, not on those of the notes.
    var speakerNotice = ""
    static var labelsSpeakers: Bool { UserDefaults.standard.object(forKey: speakerLabelsKey) as? Bool ?? true }

    init(repository: PhoneRepository) throws {
        self.repository = repository
        store = try NoteStore(data: repository.data)
        speakerModel = SpeakerModel(directory: repository.data.appendingPathComponent("models/speakers", isDirectory: true))
        speakersReady = speakerModel.ready
        notes = store.all().map { note in
            // iOS ended the app while it recorded. The file holds everything up to then.
            guard note.state == .recording else { return note }
            var saved = note
            saved.seconds = store.audio(note.id).flatMap { try? Recording.seconds($0) } ?? 0
            saved.state = .waiting
            return saved
        }
        for note in notes where note.state == .waiting && note.seconds < 0.5 { delete(note.id) }
        repository.notesModel = self
    }

    func note(_ id: UUID) -> Note? { notes.first { $0.id == id } }
    func audio(_ id: UUID) -> URL? { store.audio(id) }

    // MARK: Recording

    func record(_ kind: Note.Kind) async {
        guard current == nil else { return }
        notice = ""
        let note = Note(kind: kind)
        let next = VoiceRecorder()
        current = note
        do {
            try store.save(note)
            try await next.start(url: store.recording(note.id))
        } catch {
            notice = phoneError(error)
            current = nil
            try? store.delete(note.id)
            return
        }
        recorder = next
        next.changed = { [weak self] in self?.showActivity() }
        next.ended = { [weak self] message in
            self?.finish()
            if let message { self?.notice = message }
        }
        PhoneActivity.actions = { [weak self] action in
            switch action {
            case .stop: self?.finish()
            case .pause: self?.togglePause()
            }
        }
        showActivity()
    }

    func togglePause() {
        guard let recorder else { return }
        if recorder.paused { recorder.resume() } else { recorder.pause() }
    }

    func setTitle(_ title: String) { current?.title = title }

    /// Ends the recording and starts on its text. Returns the note.
    @discardableResult func finish() -> UUID? {
        guard var note = current, let recorder else { return nil }
        recorder.stop()
        endRecording()
        note.seconds = (try? store.audio(note.id).map(Recording.seconds)) ?? recorder.seconds
        guard note.seconds >= 0.5 else {
            try? store.delete(note.id)
            notice = "The recording was too short."
            return nil
        }
        note.state = .waiting
        put(note)
        process()
        return note.id
    }

    func discard() {
        guard let note = current else { return }
        recorder?.stop()
        endRecording()
        try? store.delete(note.id)
    }

    private func endRecording() {
        activity.end()
        PhoneActivity.actions = nil
        current = nil
        recorder = nil
    }

    private func showActivity() {
        guard let current, let recorder else { return }
        activity.show(
            current.kind == .meeting ? .meeting : .note, id: current.id,
            state: .init(phase: recorder.paused ? "paused" : "recording", since: recorder.paused ? nil : Date().addingTimeInterval(-recorder.seconds), held: recorder.seconds)
        )
    }

    // MARK: Text

    /// Works through the waiting notes. The model runs only while the app is in front; what is left waits until then.
    func process() {
        guard work == nil, repository.speechReady else { return }
        work = Task {
            while let next = notes.last(where: { $0.state == .waiting }), !Task.isCancelled {
                guard await read(next.id) else { break }
            }
            working = nil
            work = nil
            if !dictating() { repository.releaseSpeech() }
        }
    }

    func retry(_ id: UUID) {
        change(id) { $0.state = .waiting }
        process()
    }

    /// Makes the text of a finished note anew, for a meeting that was read before the speaker model was there. The old
    /// text goes, so the page asks first.
    func transcribeAgain(_ id: UUID) {
        guard note(id)?.state == .done, store.audio(id) != nil else { return }
        change(id) { $0.parts = []; $0.state = .waiting }
        process()
    }

    /// False when the work has to stop for now.
    private func read(_ id: UUID) async -> Bool {
        guard let audio = store.audio(id) else {
            change(id) { $0.state = .failed }
            return true
        }
        working = id
        if note(id)?.parts.isEmpty == true {
            let parts = await plan(id, audio)
            guard note(id) != nil else { return true }
            change(id) { $0.parts = parts }
        }
        while let index = note(id)?.parts.firstIndex(where: { $0.text == nil }), let part = note(id)?.parts[index] {
            guard await yield() else { return false }
            var text: String?
            for attempt in 0..<3 where text == nil {
                // A dictation that starts cancels the engine's work, so a part gets another try once it is through.
                if attempt > 0 { guard await yield() else { return false } }
                do { text = try await repository.text(of: part, in: audio, clean: note(id)?.kind == .note) }
                catch { Logger(subsystem: "com.mandalsuraj.hushpen", category: "Notes").error("A part has no text yet: \(error.localizedDescription, privacy: .public)") }
            }
            guard note(id) != nil else { return true }
            guard let text else {
                guard UIApplication.shared.applicationState != .background else { return false }
                change(id) { $0.state = .failed }
                return true
            }
            change(id) { $0.parts[index].text = text }
        }
        change(id) { note in
            note.parts = Self.joined(note.parts)
            note.state = .done
        }
        let recording = store.recording(id), kept = store.kept(id)
        if audio == recording {
            let small = await Task.detached { () -> Bool in (try? Recording.shrink(recording, to: kept)) != nil }.value
            if small { try? FileManager.default.removeItem(at: recording) }
        }
        return true
    }

    /// Leaves out what stayed silent, and joins the pieces of one speaker into paragraphs of about a minute.
    static func joined(_ parts: [Note.Part]) -> [Note.Part] {
        parts.reduce(into: []) { result, part in
            guard let text = part.text, !text.isEmpty else { return }
            if part.speaker != nil, let last = result.last, last.speaker == part.speaker, part.end - last.start < Recording.longest {
                result[result.count - 1].end = part.end
                result[result.count - 1].text = "\(last.text ?? "") \(text)"
            } else { result.append(part) }
        }
    }

    /// Waits while someone dictates. False when the app is in the background, where iOS gives no time for this.
    private func yield() async -> Bool {
        while dictating() || current != nil {
            do { try await Task.sleep(for: .milliseconds(300)) } catch { return false }
        }
        return UIApplication.shared.applicationState != .background
    }

    private func plan(_ id: UUID, _ audio: URL) async -> [Note.Part] {
        guard let note = note(id) else { return [] }
        // The phone core has a type of the same name.
        var turns: [Speakers.SpeakerTurn] = []
        if note.kind == .meeting, speakersReady, Self.labelsSpeakers {
            findingSpeakers = true
            defer { findingSpeakers = false }
            do { turns = try await speakerModel.turns(in: audio) }
            // Without the labels it is still the text of the meeting.
            catch { Logger(subsystem: "com.mandalsuraj.hushpen", category: "Notes").error("No speaker labels: \(error.localizedDescription, privacy: .public)") }
        }
        let known = turns.map { (speaker: $0.speaker, start: $0.start, end: $0.end) }
        return await Task.detached {
            Recording.parts(seconds: note.seconds, turns: known, levels: (try? Recording.levels(audio)) ?? [], step: 0.1)
        }.value
    }

    // MARK: Changes

    /// Keeps a dictation that is a note, by its first words.
    func keep(dictation text: String) {
        guard UserDefaults.standard.object(forKey: Self.findNotesKey) as? Bool ?? true, let found = NoteDetector.note(in: text) else { return }
        add(text: found)
    }

    func add(text: String) { put(Note(text: text)) }

    /// Keeps the recording of a dictation that ended without text. The text comes while the app is in front.
    @discardableResult func keep(recording: URL, createdAt: Date = Date()) -> Bool {
        guard let seconds = try? Recording.seconds(recording), seconds >= 0.5 else { return false }
        var note = Note(kind: .note, createdAt: createdAt, state: .waiting)
        note.seconds = seconds
        let file = store.recording(note.id)
        do {
            try store.save(note)
            try FileManager.default.moveItem(at: recording, to: file)
        } catch {
            try? store.delete(note.id)
            return false
        }
        // A file from an earlier version came with a stricter class. That one stays when the phone is locked now.
        try? FileManager.default.setAttributes([.protectionKey: PhoneRepository.historyProtection], ofItemAtPath: file.path)
        put(note)
        return true
    }

    /// Recordings that are left when iOS ends the app in the middle of a dictation.
    func keepLeft(in folder: URL) {
        guard let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.creationDateKey]) else { return }
        for file in files {
            if let seconds = try? Recording.seconds(file), seconds < 0.5 {
                try? FileManager.default.removeItem(at: file)
                continue
            }
            keep(recording: file, createdAt: (try? file.resourceValues(forKeys: [.creationDateKey]))?.creationDate ?? Date())
        }
        // A locked recording or a failed note write must survive until the next launch.
        if (try? FileManager.default.contentsOfDirectory(atPath: folder.path).isEmpty) == true {
            try? FileManager.default.removeItem(at: folder)
        }
    }

    func rename(_ id: UUID, _ title: String) {
        guard note(id)?.title != title else { return }
        change(id) { $0.title = title.trimmingCharacters(in: .whitespacesAndNewlines) }
    }

    func name(_ id: UUID, speaker: Int, _ name: String) {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        change(id) { $0.names[speaker] = name.isEmpty ? nil : name }
    }

    /// Gives a paragraph to another speaker.
    func assign(_ id: UUID, part: Int, to speaker: Int) {
        change(id) { if $0.parts.indices.contains(part) { $0.parts[part].speaker = speaker } }
    }

    func edit(_ id: UUID, part: Int, _ text: String) {
        change(id) { if $0.parts.indices.contains(part) { $0.parts[part].text = text } }
    }

    func delete(_ id: UUID) {
        if working == id { repository.engine.cancel() }
        do {
            if let note = note(id) { try repository.history.syncDeleteNote(id: note.syncID) }
            try store.delete(id)
            notes.removeAll { $0.id == id }
        } catch { notice = error.localizedDescription }
    }

    // A nil marker also picks up notes saved before sync was available.
    func prepareSync() async throws {
        let source = try repository.history.syncId()
        for note in notes where note.state == .done && note.mirroredIn != source {
            try await repository.saveNoteForSync(note, updatedMs: Int64(Date.now.timeIntervalSince1970 * 1000))
            guard let index = notes.firstIndex(where: { $0.id == note.id }) else {
                try repository.history.syncDeleteNote(id: note.syncID)
                continue
            }
            guard notes[index] == note else { continue }
            var saved = note
            saved.mirroredIn = source
            try store.save(saved)
            notes[index] = saved
        }
    }

    func mergeSync() throws {
        let source = try repository.history.syncId()
        var rows = try [String: SyncNote](uniqueKeysWithValues: repository.history.syncNotes().map { ($0.id, $0) })
        for note in notes {
            let row = rows.removeValue(forKey: note.syncID)
            // Keep edits and transcriptions made while the network was busy.
            guard note.state == .done, note.mirroredIn == source else { continue }
            guard let row else {
                try store.delete(note.id)
                notes.removeAll { $0.id == note.id }
                continue
            }
            guard note.title != row.title || note.text != row.body else { continue }
            var updated = note
            updated.apply(row, store: source)
            try store.save(updated)
            if let index = notes.firstIndex(where: { $0.id == note.id }) { notes[index] = updated }
        }
        for row in rows.values {
            var added = Note(text: row.body, createdAt: Date(timeIntervalSince1970: Double(row.createdMs) / 1000))
            added.apply(row, store: source)
            try store.save(added)
            notes.append(added)
        }
        notes.sort { $0.createdAt > $1.createdAt }
    }

    /// Removes the recordings of finished notes. The text stays.
    func deleteAudio() {
        for note in notes where note.state == .done && note.hasAudio {
            guard let file = store.audio(note.id) else { continue }
            do {
                try FileManager.default.removeItem(at: file)
                change(note.id) { $0.hasAudio = false }
            } catch { notice = error.localizedDescription }
        }
    }

    func audioBytes() async -> UInt64 { await Task.detached { [store] in store.audioBytes() }.value }

    private func put(_ note: Note) {
        notes.removeAll { $0.id == note.id }
        notes.append(note)
        notes.sort { $0.createdAt > $1.createdAt }
        save(note)
    }

    private func change(_ id: UUID, _ edit: (inout Note) -> Void) {
        guard let index = notes.firstIndex(where: { $0.id == id }) else { return }
        let old = notes[index]
        edit(&notes[index])
        if old.title != notes[index].title || old.text != notes[index].text || old.state != notes[index].state {
            notes[index].mirroredIn = nil
        }
        save(notes[index])
    }

    private func save(_ note: Note) {
        do { try store.save(note) } catch { notice = error.localizedDescription }
    }

    // MARK: Speaker labels

    func downloadSpeakers() async {
        guard speakerDownload == nil else { return }
        speakerDownload = 0
        speakerNotice = ""
        defer { speakerDownload = nil }
        do {
            try await speakerModel.download { [weak self] fraction in Task { @MainActor in
                guard let self, let shown = self.speakerDownload else { return }
                self.speakerDownload = max(shown, fraction)
            } }
        } catch { speakerNotice = "The speaker model did not download. Check your connection and try again." }
        speakersReady = speakerModel.ready
    }

    func deleteSpeakers() {
        do { try speakerModel.delete() } catch { speakerNotice = error.localizedDescription }
        speakersReady = speakerModel.ready
    }
}
