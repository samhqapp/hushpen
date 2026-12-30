import Foundation
import Observation
import OSLog
import Speakers
import UIKit

/// Keeps the notes and meetings of earlier versions, which have no page of their own, and mirrors them to a paired
/// computer. It also turns a recording into text when its dictation ended without any, and gives that text to History.
@Observable @MainActor
final class NotesModel {
    static let speakerLabelsKey = "speakerLabels"

    @ObservationIgnored private let repository: PhoneRepository
    @ObservationIgnored private let store: NoteStore
    @ObservationIgnored private let speakerModel: SpeakerModel
    @ObservationIgnored private var work: Task<Void, Never>?
    /// The dictation goes first: the engine reads one recording at a time.
    @ObservationIgnored var dictating: @MainActor () -> Bool = { false }

    private(set) var notes: [Note] = []
    /// The note that is being turned into text.
    private(set) var working: UUID?
    private(set) var speakersReady = false
    var notice = ""
    static var labelsSpeakers: Bool { UserDefaults.standard.object(forKey: speakerLabelsKey) as? Bool ?? true }

    /// The saved dictations that have no text yet, oldest first.
    var rescued: [Note] { notes.filter { $0.rescued == true }.reversed() }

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
        change(id) {
            // Nothing was heard, so all of it is read again. Otherwise only what is missing.
            if $0.text.isEmpty { $0.parts = [] }
            $0.state = .waiting
        }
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
        if note(id)?.rescued == true {
            moveToHistory(id)
            return true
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

    /// Puts the text of a saved dictation into History, then lets its recording go. Without words the recording stays.
    func moveToHistory(_ id: UUID) {
        guard let note = note(id) else { return }
        let text = note.parts.compactMap(\.text).filter { !$0.isEmpty }.joined(separator: " ")
        guard !text.isEmpty else { return change(id) { $0.state = .failed } }
        do {
            _ = try repository.history.save(entry: NewHistoryEntry(
                createdMs: Int64(note.createdAt.timeIntervalSince1970 * 1000), spokenMs: UInt64(note.seconds * 1000), tookMs: 0,
                rawText: "", text: text, modelId: repository.selectedModel, language: "", cleanup: "off"
            ))
        } catch {
            notice = phoneError(error)
            return change(id) { $0.state = .failed }
        }
        // History has it now. If the delete fails, it is an ordinary old note and never comes a second time.
        change(id) { $0.state = .done; $0.rescued = nil }
        working = nil
        delete(id)
        Task { await repository.historyModel?.refresh() }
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
        while dictating() {
            do { try await Task.sleep(for: .milliseconds(300)) } catch { return false }
        }
        return UIApplication.shared.applicationState != .background
    }

    private func plan(_ id: UUID, _ audio: URL) async -> [Note.Part] {
        guard let note = note(id) else { return [] }
        // The phone core has a type of the same name.
        var turns: [Speakers.SpeakerTurn] = []
        if note.kind == .meeting, speakersReady, Self.labelsSpeakers {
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

    /// Keeps the recording of a dictation that ended without text. The text comes while the app is in front.
    @discardableResult func keep(recording: URL, createdAt: Date = Date()) -> Bool {
        guard let seconds = try? Recording.seconds(recording), seconds >= 0.5 else { return false }
        var note = Note(kind: .note, createdAt: createdAt, state: .waiting)
        note.seconds = seconds
        note.rescued = true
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

    func deleteSpeakers() {
        do { try speakerModel.delete() } catch { notice = error.localizedDescription }
        speakersReady = speakerModel.ready
    }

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
}
