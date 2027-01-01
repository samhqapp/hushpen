import AVFoundation
import Foundation
import UIKit
import XCTest
@testable import Hushpen

@MainActor
final class AppTests: XCTestCase {
    private var folder: URL!
    private var repository: PhoneRepository!
    /// Stands in for the App Group that the app shares with the keyboard.
    private var shared: UserDefaults!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        shared = UserDefaults(suiteName: folder.lastPathComponent)
        repository = try await Task.detached { [folder = folder!] in
            try PhoneRepository(data: folder)
        }.value
    }

    override func tearDown() async throws {
        repository.engine.shutdown()
        repository.localCleanup.shutdown()
        shared.removePersistentDomain(forName: folder.lastPathComponent)
        try FileManager.default.removeItem(at: folder)
        repository = nil
    }

    func testHostedUnitTestsDoNotStartTheAppRuntime() async {
        let app = PhoneAppModel()
        await app.load()
        XCTAssertNil(app.runtime)
        XCTAssertFalse(app.loading)
    }

    func testTheDeviceKindIsWhatTheDeviceIs() {
        XCTAssertEqual(deviceKind, UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone")
    }

    func testPhoneRepositoryUsesRustCatalog() async {
        let state = await repository.snapshot()
        XCTAssertTrue(state.models.contains { $0.id == "small-q5_1" && $0.kind == .speech })
        XCTAssertFalse(state.models.contains { $0.id == "large-v3-turbo-q5_0" }, "too slow to load on a phone")
        XCTAssertEqual(state.models.filter { $0.kind == .systemCleanup }.count, 1)
        XCTAssertFalse(state.cleanupEnabled)
        XCTAssertFalse(state.systemAvailable)
    }

    func testFailedModelSelectionPreservesSavedChoice() async {
        await repository.prepareSpeech(for: nil)
        XCTAssertFalse(repository.speechPrepared)
        do {
            try await repository.selectModel(id: "parakeet-v3-q4_k")
            XCTFail("A missing model must not become selected.")
        } catch { XCTAssertEqual(phoneError(error), "The model has not passed verification.") }
        XCTAssertEqual(phoneError(MobileError.Failed(detail: "DOWNLOAD_FAILED: the connection closed")), "The connection closed.")
        XCTAssertEqual(repository.selectedModel, "")
    }

    func testDisabledAndBackgroundSystemCleanupFailsBeforeGeneration() throws {
        let model = NativeSystemLlm(enabled: false)
        model.foreground = true
        XCTAssertFalse(model.available())
        XCTAssertThrowsError(try model.cleanup(text: "Hello", instructions: "Keep text"))
        model.enabled = true
        model.foreground = false
        XCTAssertFalse(model.available())
        XCTAssertThrowsError(try model.cleanup(text: "Hello", instructions: "Keep text"))
    }

    func testModelsAndSettingsReadSharedState() async {
        let models = ModelsModel(repository: repository)
        await models.refresh()
        XCTAssertEqual(models.models, repository.catalog.models())
        XCTAssertEqual(models.selectedCleanupModel, repository.selectedCleanupModel)
        XCTAssertFalse(models.speechReady)
        let settings = SettingsModel(repository: repository, shared: shared)
        await settings.setCleanup(true)
        XCTAssertTrue(settings.cleanupEnabled)
        XCTAssertFalse(settings.systemAvailable)
        await settings.setCleanup(false)
        XCTAssertFalse(settings.cleanupEnabled)
    }

    func testACleanupChoiceMadeInTheKeyboardIsTakenOver() async {
        let settings = SettingsModel(repository: repository, shared: shared)
        await settings.refresh()
        XCTAssertEqual(shared.object(forKey: KeyboardSetting.cleanupKey) as? Bool, false, "the keyboard shows what the app does")
        shared.set(true, forKey: KeyboardSetting.cleanupKey)
        await settings.refresh()
        XCTAssertTrue(settings.cleanupEnabled)
        XCTAssertTrue(repository.nativeSystem.enabled)
        await settings.setCleanup(false)
        await settings.refresh()
        XCTAssertFalse(settings.cleanupEnabled, "a choice in the app wins over the older one from the keyboard")
    }

    func testWithoutASpeechModelNothingIsRecordedAndTheKeyboardSaysWhy() async throws {
        let store = try FlowSessionStore(root: folder)
        let dictation = try DictationModel(repository: repository, store: store)
        await dictation.open(url: try store.begin().url)
        XCTAssertTrue(dictation.needsModel)
        XCTAssertEqual(dictation.state, "idle")
        XCTAssertEqual(try store.current()?.state, .failed)
        XCTAssertEqual(try store.current()?.message, "Download a speech model in Hushpen.")
    }

    func testACleanupWithoutAModelLeavesTheTextAndSaysWhatIsMissing() async throws {
        let store = try FlowSessionStore(root: folder)
        let dictation = try DictationModel(repository: repository, store: store)
        let session = try store.begin()
        try store.edit(id: session.id, selection: "um old words", cleanup: true)
        guard !repository.canClean else { throw XCTSkip("Apple's model works here.") }
        await dictation.open(url: session.url)
        XCTAssertTrue(dictation.needsModel)
        XCTAssertTrue(dictation.cleansSelection)
        XCTAssertFalse(dictation.microphoneOn)
        XCTAssertEqual(try store.current()?.state, .failed)
        XCTAssertEqual(try store.current()?.message, "Download a cleanup model in Hushpen.")
    }

    func testKeyboardOnlyGetsNamedSnippetsAndForgetsDeletedOnes() throws {
        _ = try repository.words.add(phrase: "Hushpen", heardAs: "hush pen")
        let entry = try repository.words.add(phrase: "Kind regards", heardAs: "Snippet signature")
        try repository.shareSnippets(root: folder)
        XCTAssertEqual(KeyboardSnippet.read(root: folder), [KeyboardSnippet(id: entry.id, name: "signature", text: "Kind regards")])
        try repository.words.delete(id: entry.id)
        try repository.shareSnippets(root: folder)
        XCTAssertTrue(KeyboardSnippet.read(root: folder).isEmpty)
    }

    func testPhoneHistoryKeepsSearchesPrunesAndClearsOnThePhone() async throws {
        let day: Int64 = 86_400_000
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        func entry(_ text: String, daysAgo: Int64) -> NewHistoryEntry {
            NewHistoryEntry(createdMs: now - daysAgo * day, spokenMs: 7_000, tookMs: 1_400, rawText: text.lowercased(), text: text, modelId: "base-q5_1", language: "en", cleanup: "off")
        }
        _ = try repository.history.save(entry: entry("Call the dentist on Monday", daysAgo: 40))
        _ = try repository.history.save(entry: entry("Pick up oat milk", daysAgo: 1))
        let model = HistoryModel(repository: repository)
        await model.refresh()
        XCTAssertEqual(model.entries.map(\.text), ["Pick up oat milk", "Call the dentist on Monday"])
        XCTAssertEqual(model.entries.first?.words, 4)
        XCTAssertEqual(model.entries.first?.tookMs, 1_400)
        XCTAssertEqual(model.activity.count, 2)
        model.query = "dentist"
        await model.refresh()
        XCTAssertEqual(model.entries.count, 1)
        XCTAssertEqual(model.recent.count, 2, "a search on History does not change Home")
        model.query = ""
        await model.prune(keepingDays: 30)
        XCTAssertEqual(model.entries.map(\.text), ["Pick up oat milk"])
        await model.prune(keepingDays: 0)
        XCTAssertEqual(model.entries.count, 1)
        await model.clear()
        XCTAssertTrue(model.entries.isEmpty)
        XCTAssertTrue(model.activity.isEmpty)
    }

    func testModelDetailsComeFromTheCatalog() async {
        let state = await repository.snapshot()
        let speech = state.models.filter { $0.kind == .speech }
        XCTAssertFalse(speech.isEmpty)
        for model in speech {
            let details = state.details[model.id]
            XCTAssertNotNil(details, model.id)
            XCTAssertTrue((1...5).contains(Int(details?.accuracy ?? 0)))
        }
        XCTAssertNil(state.details["system"])
    }

    func testAppDataIsExcludedFromBackups() throws {
        let values = try folder.resourceValues(forKeys: [.isExcludedFromBackupKey])
        XCTAssertEqual(values.isExcludedFromBackup, true)
    }

    func testHistoryFilesStayProtectedUntilFirstUnlock() throws {
        XCTAssertEqual(PhoneRepository.historyProtection, .completeUntilFirstUserAuthentication)
        // The Simulator keeps no protection class (the value is nil there); an iPhone reports it.
        for name in ["history", "history/history.db"] {
            let attributes = try FileManager.default.attributesOfItem(atPath: folder.appendingPathComponent(name).path)
            if let actual = attributes[.protectionKey] as? FileProtectionType {
                XCTAssertEqual(actual, .completeUntilFirstUserAuthentication, name)
            }
        }
    }

    func testFailedPreferenceWriteKeepsTheSavedSetting() async throws {
        let destination = folder.appendingPathComponent("config/phone.json", isDirectory: true)
        try FileManager.default.createDirectory(at: destination, withIntermediateDirectories: true)
        let settings = SettingsModel(repository: repository, shared: shared)
        shared.set(true, forKey: KeyboardSetting.cleanupKey)
        await settings.refresh()
        XCTAssertFalse(settings.cleanupEnabled)
        XCTAssertFalse(settings.notice.isEmpty)
        XCTAssertFalse(repository.nativeSystem.enabled)
        XCTAssertFalse(shared.bool(forKey: KeyboardSetting.cleanupKey), "the keyboard goes back to what the app does")
    }

    func testConcurrentCleanupUpdatesKeepRuntimeAndSavedSettingsTogether() async throws {
        let phone = try XCTUnwrap(repository)
        try await withThrowingTaskGroup(of: Void.self) { group in
            for index in 0..<20 {
                group.addTask { try phone.setCleanup(index.isMultiple(of: 2)) }
            }
            try await group.waitForAll()
        }
        let saved = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: folder.appendingPathComponent("config/phone.json"))) as? [String: Any])
        XCTAssertEqual(saved["cleanup"] as? Bool, phone.nativeSystem.enabled)
    }

    func testAnUnrelatedQRCodeDoesNotPairAComputer() {
        let remote = repository.remote
        XCTAssertThrowsError(try remote.pairQr(payload: "https://example.org", name: ""))
        XCTAssertTrue(remote.desktops().isEmpty)
    }

    func testNativeNoteEditsAndDeletesReachAnotherStore() async throws {
        let peer = try History(dataDir: folder.appendingPathComponent("peer").path)
        let key = Data(repeating: 9, count: 32)
        let store = try NoteStore(data: folder), first = Note(text: "First"), id = first.id
        try store.save(first)
        try await NotesModel(repository: repository).prepareSync()
        var edited = try XCTUnwrap(store.all().first)
        XCTAssertNotNil(edited.mirroredIn)
        edited.title = "New title"
        edited.parts[0].text = "New body"
        edited.mirroredIn = nil
        try store.save(edited)
        let notes = try NotesModel(repository: repository)
        try await notes.prepareSync()
        _ = try peer.syncApply(key: key, envelope: repository.history.syncExport(key: key, after: nil))
        let row = try XCTUnwrap(peer.syncNotes().first)
        XCTAssertEqual(row.id, id.uuidString)
        XCTAssertEqual(row.title, "New title")
        XCTAssertEqual(row.body, "New body")
        notes.delete(id)
        _ = try peer.syncApply(key: key, envelope: repository.history.syncExport(key: key, after: nil))
        XCTAssertTrue(try peer.syncNotes().isEmpty)
        XCTAssertTrue(try NotesModel(repository: repository).notes.isEmpty)
    }

    func testIncomingPagesRefreshBothListsEvenWhenComputerUnavailable() async throws {
        let notes = try NotesModel(repository: repository)
        let history = HistoryModel(repository: repository)
        let peer = try History(dataDir: folder.appendingPathComponent("peer").path)
        let key = Data(repeating: 8, count: 32)
        let entry = try peer.save(entry: NewHistoryEntry(createdMs: 900, spokenMs: 10, tookMs: 1, rawText: "hi", text: "Hi", modelId: "test", language: "en", cleanup: "off"))
        let row = SyncNote(id: "desktop-id", title: "Desk", body: "From desktop", createdMs: 500, updatedMs: 700)
        try peer.syncSaveNote(note: row)
        func receive() async throws {
            _ = try repository.history.syncApply(key: key, envelope: peer.syncExport(key: key, after: nil))
            _ = try await repository.syncNow(id: "unknown")
        }
        try await receive()
        let note = try XCTUnwrap(notes.notes.first)
        XCTAssertEqual(note.syncID, row.id)
        XCTAssertFalse(note.hasAudio)
        XCTAssertEqual(history.entries.map(\.text), ["Hi"])
        try peer.syncSaveNote(note: SyncNote(id: row.id, title: "Changed", body: "Revised", createdMs: 500, updatedMs: 800))
        try await receive()
        XCTAssertEqual(notes.note(note.id)?.text, "Revised")
        XCTAssertEqual(notes.notes.count, 1)
        try peer.syncDeleteNote(id: row.id)
        try peer.delete(id: entry)
        try await receive()
        XCTAssertTrue(notes.notes.isEmpty)
        XCTAssertTrue(history.entries.isEmpty)
    }

    func testPendingEditSurvivesIncomingRefreshAndRestart() async throws {
        let store = try NoteStore(data: folder), local = Note(text: "Local"), id = local.id
        try store.save(local)
        try await NotesModel(repository: repository).prepareSync()
        var edited = try XCTUnwrap(store.all().first)
        edited.parts[0].text = "Typed while syncing"
        edited.mirroredIn = nil
        try store.save(edited)
        try repository.history.syncDeleteNote(id: id.uuidString)
        let reopened = try NotesModel(repository: repository)
        try reopened.mergeSync()
        XCTAssertEqual(reopened.note(id)?.text, "Typed while syncing")
        try await reopened.prepareSync()
        XCTAssertEqual(try repository.history.syncNotes().first?.body, "Typed while syncing")
    }

    func testIncomingEditKeepsMeetingTimingNamesAndAudio() async throws {
        let store = try NoteStore(data: folder)
        var meeting = Note(kind: .meeting, state: .done)
        meeting.seconds = 7
        meeting.parts = [.init(start: 2, end: 7, speaker: 0, text: "Before")]
        meeting.names = [0: "Ana"]
        try store.save(meeting)
        try Data([1, 2]).write(to: store.kept(meeting.id))
        let notes = try NotesModel(repository: repository)
        try await notes.prepareSync()
        try repository.history.syncSaveNote(note: SyncNote(id: meeting.syncID, title: "Edited", body: "After", createdMs: 1, updatedMs: 2))
        try notes.mergeSync()
        let saved = try XCTUnwrap(notes.note(meeting.id))
        XCTAssertEqual(saved.parts, [.init(start: 2, end: 7, speaker: 0, text: "After")])
        XCTAssertEqual(saved.names, meeting.names)
        XCTAssertEqual(saved.title, "Edited")
        XCTAssertEqual(try Data(contentsOf: store.kept(meeting.id)), Data([1, 2]))
    }

    func testSyncNeedsAPairedComputerAndMirrorsOnlyFinishedNotes() async throws {
        let before = try await repository.syncCode()
        XCTAssertNil(before)
        try await repository.startSync(code: nil)
        let generated = try await repository.syncCode()
        let code = try XCTUnwrap(generated)
        var note = Note(text: "Body", createdAt: Date(timeIntervalSince1970: 1))
        note.state = .recording
        try await repository.saveNoteForSync(note, updatedMs: 1000)
        let unfinished = try await repository.syncedNotes()
        XCTAssertTrue(unfinished.isEmpty)
        note.state = .done
        try await repository.saveNoteForSync(note, updatedMs: 2000)
        let result = try await repository.syncNow(id: "unknown")
        XCTAssertEqual(result.phase, .chooseComputer)
        let current = try await repository.syncStatus()
        XCTAssertEqual(current, result)
        try await repository.stopSync()
        let off = try await repository.syncStatus()
        XCTAssertEqual(off.phase, .off)
        let stopped = try await repository.syncCode()
        XCTAssertNil(stopped)
        try await repository.startSync(code: code.lowercased())
        let joined = try await repository.syncCode()
        XCTAssertTrue(joined == code)
        let saved = try await repository.syncedNotes()
        XCTAssertEqual(saved, [SyncNote(id: note.id.uuidString, title: "", body: "Body", createdMs: 1000, updatedMs: 2000)])
        try await repository.deleteNoteForSync(id: note.id.uuidString)
        let remaining = try await repository.syncedNotes()
        XCTAssertTrue(remaining.isEmpty)
    }

    func testSpokenSnippetKeepsTheSavedText() async throws {
        _ = try repository.words.add(phrase: "regards, Jan", heardAs: "snippet signature")
        let result = try await repository.cleanup(text: "Snippet signature.")
        XCTAssertEqual(result.text, "regards, Jan")
        XCTAssertEqual(result.outcome, "off")
    }

    func testCleanupUsesTheDictionaryAndAFailedServerKeepsTheRuleText() async throws {
        _ = try repository.words.add(phrase: "Hushpen", heardAs: "hush pen")
        var cleaned = try await repository.cleanup(text: "i use hush pen")
        XCTAssertTrue(cleaned.text.contains("Hushpen"))

        try repository.setCleanup(true)
        try repository.change { $0.server = ServerChoice(url: "http://127.0.0.1:9/v1", cleanupModel: "any", usesCleanup: true) }
        cleaned = try await repository.cleanup(text: "i use hush pen")
        XCTAssertTrue(cleaned.text.contains("Hushpen"))
        XCTAssertNotEqual(cleaned.outcome, "used")
    }

    func testAServerForSpeechNeedsNoModelOnThePhone() throws {
        XCTAssertFalse(repository.speechReady)
        try repository.change { $0.server = ServerChoice(url: "https://example.com/v1", speechModel: "whisper-1", usesSpeech: true) }
        XCTAssertTrue(repository.speechReady)
    }

    func testHistoryExportsEveryDictation() throws {
        _ = try repository.history.save(entry: NewHistoryEntry(createdMs: 1_800_000_000_000, spokenMs: 1_000, tookMs: 1, rawText: "hi", text: "Hi there.", modelId: "base-q5_1", language: "en", cleanup: "off"))
        let model = HistoryModel(repository: repository)
        for format in HistoryExport.Format.allCases {
            let file = try model.export(format).write(to: folder)
            XCTAssertTrue(try String(contentsOf: file, encoding: .utf8).contains("Hi there."), format.rawValue)
        }
    }

    func testUnavailableSystemCleanupKeepsRustRuleText() async throws {
        let system = repository.system
        let (rule, unavailable) = try await Task.detached {
            let rule = try cleanText(raw: "  hello   world  ", system: nil)
            let unavailable = try cleanText(raw: "  hello   world  ", system: system)
            return (rule, unavailable)
        }.value
        XCTAssertEqual(unavailable.text, rule.text)
        XCTAssertEqual(unavailable.outcome, "unavailable")
        XCTAssertEqual(rule.outcome, "off")
    }

    func testOldPhoneSettingsChooseTheCoreCleanupDefault() async throws {
        let root = folder.appendingPathComponent("old-settings", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("config"), withIntermediateDirectories: true)
        try Data("{\"speechModel\":\"\",\"cleanup\":false}".utf8).write(to: root.appendingPathComponent("config/phone.json"))
        let phone = try await Task.detached {
            try PhoneRepository(data: root, physicalMemory: 6_000_000_000)
        }.value
        defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
        XCTAssertEqual(phone.selectedCleanupModel, "kirinki-edit-14m")
        XCTAssertFalse(phone.nativeSystem.enabled)
    }

    func testTinyASRIsRecommendedInTheLanguageOfThePhone() async throws {
        for memory: UInt64 in [0, 6_000_000_000] {
            let phone = try await Task.detached { [root = folder.appendingPathComponent("tiny-\(memory)", isDirectory: true)] in
                try PhoneRepository(data: root, physicalMemory: memory, languages: ["en-IN", "hi-IN"])
            }.value
            defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
            let recommended = phone.catalog.models().filter { $0.kind == .speech && $0.recommended }.map(\.id)
            XCTAssertEqual(recommended, ["tinyasr-en"], "also on a phone with little memory")
            XCTAssertEqual(phone.selectedModel, "", "nothing is saved before a download")
            phone.catalog.setLanguages(languages: ["hi-IN", "en-IN"])
            let hindi = try XCTUnwrap(phone.catalog.models().first { $0.kind == .speech && $0.recommended })
            XCTAssertTrue(hindi.id.hasPrefix("tinyasr-"))
            XCTAssertEqual(phone.catalog.facts(id: hindi.id)?.languages.contains { $0.code == "hi" }, true)
        }
    }

    func testASavedSpeechModelStaysWhenAnotherOneIsRecommended() async throws {
        for saved in ["cohere-transcribe-2-nano-q8_0", "parakeet-v3-q4_k", "base-q5_1"] {
            let root = folder.appendingPathComponent("kept-\(saved)", isDirectory: true)
            try FileManager.default.createDirectory(at: root.appendingPathComponent("config"), withIntermediateDirectories: true)
            try Data("{\"speechModel\":\"\(saved)\",\"cleanup\":false}".utf8).write(to: root.appendingPathComponent("config/phone.json"))
            let phone = try await Task.detached { try PhoneRepository(data: root, physicalMemory: 6_000_000_000) }.value
            defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
            XCTAssertEqual(phone.selectedModel, saved)
            XCTAssertFalse(phone.speechMoved)
        }
    }

    func testDamagedSettingsAreKeptAndTheAppStartsWithTheDefaults() async throws {
        let config = folder.appendingPathComponent("damaged-settings/config", isDirectory: true)
        try FileManager.default.createDirectory(at: config, withIntermediateDirectories: true)
        let damaged = Data("{\"speechModel\":".utf8)
        try damaged.write(to: config.appendingPathComponent("phone.json"))
        for first in [true, false] {
            let phone = try await Task.detached { try PhoneRepository(data: config.deletingLastPathComponent()) }.value
            defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
            XCTAssertEqual(phone.settingsDamaged, first, "the message shows once")
            XCTAssertEqual(phone.selectedModel, "")
            let kept = try FileManager.default.contentsOfDirectory(at: config, includingPropertiesForKeys: nil).filter { $0.lastPathComponent.hasPrefix("phone-damaged-") }
            XCTAssertEqual(try kept.map { try Data(contentsOf: $0) }, [damaged], "nothing is deleted")
        }
    }

    func testARetiredSpeechModelIsNamedUntilAnotherOneIsReady() async throws {
        let root = folder.appendingPathComponent("retired-speech", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("config"), withIntermediateDirectories: true)
        try Data("{\"speechModel\":\"large-v3-turbo-q5_0\",\"cleanup\":false,\"cleanupModel\":\"s1-mini\"}".utf8).write(to: root.appendingPathComponent("config/phone.json"))
        // At the last start a server turns speech into text.
        for ready in [false, false, true] {
            let file = root.appendingPathComponent("config/phone.json")
            if ready {
                var saved = try JSONDecoder().decode(PhoneSettings.self, from: Data(contentsOf: file))
                XCTAssertEqual(saved.speechRetired, true)
                saved.server = ServerChoice(url: "http://localhost:1", speechModel: "whisper-1", usesSpeech: true)
                try JSONEncoder().encode(saved).write(to: file)
            }
            let phone = try await Task.detached { try PhoneRepository(data: root) }.value
            defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
            XCTAssertEqual(phone.speechMoved, !ready, "the message stays until speech works")
            XCTAssertEqual(phone.selectedModel, "", "nothing else is downloaded")
            let models = ModelsModel(repository: phone)
            XCTAssertEqual(models.notice.contains("Choose another one in Models."), !ready)
            XCTAssertFalse(models.notice.contains("Storage"), "there is no file to delete")
        }
    }

    func testOnlyAShorterHistoryAsksBeforeItDeletes() {
        XCTAssertTrue(HistoryModel.deletesMore(30, than: 0), "zero keeps everything")
        XCTAssertTrue(HistoryModel.deletesMore(30, than: 90))
        XCTAssertFalse(HistoryModel.deletesMore(90, than: 30))
        XCTAssertFalse(HistoryModel.deletesMore(0, than: 30))
        XCTAssertFalse(HistoryModel.deletesMore(30, than: 30))
    }

    func testSavedCleanupOutsideTheMemoryGateDoesNotBlockStartup() async throws {
        for memory: UInt64 in [0, 3_000_000_000, 6_000_000_000] {
            let root = folder.appendingPathComponent("memory-\(memory)", isDirectory: true)
            try FileManager.default.createDirectory(at: root.appendingPathComponent("config"), withIntermediateDirectories: true)
            try Data("{\"speechModel\":\"\",\"cleanup\":true,\"cleanupModel\":\"qwen3.5-2b\"}".utf8).write(to: root.appendingPathComponent("config/phone.json"))
            let phone = try await Task.detached {
                try PhoneRepository(data: root, physicalMemory: memory)
            }.value
            defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
            let expected = phone.catalog.models().first { $0.kind == .cleanup }?.id ?? ""
            XCTAssertEqual(phone.selectedCleanupModel, expected)
            let state = await phone.snapshot()
            XCTAssertEqual(state.selectedCleanupModel, expected)
        }
    }

    /// A file of the pinned size with the stamp of a checked download stands in for S1-mini.
    private func installS1Mini(in root: URL) throws {
        let file = root.appendingPathComponent("models/llm/s1-mini.gguf")
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        XCTAssertTrue(FileManager.default.createFile(atPath: file.path, contents: nil))
        let handle = try FileHandle(forWritingTo: file)
        try handle.truncate(atOffset: 484_219_808)
        try handle.close()
        try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSince1970: 1_700_000_000)], ofItemAtPath: file.path)
        let stamp = "{\"algo\":\"sha256\",\"hash\":\"3b41ebe2502cbd03e811d5d16b022f5ab551eda58d62597d152f89535003c634\",\"size\":484219808,\"mtime_ms\":1700000000000}"
        try Data(stamp.utf8).write(to: URL(fileURLWithPath: file.path + ".verified"))
    }

    func testAnUpgradeKeepsADownloadedS1Mini() async throws {
        let root = folder.appendingPathComponent("upgrade", isDirectory: true)
        try installS1Mini(in: root)
        let phone = try await Task.detached { try PhoneRepository(data: root, physicalMemory: 6_000_000_000) }.value
        defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
        XCTAssertEqual(phone.selectedCleanupModel, "s1-mini")
        XCTAssertTrue(phone.localCleanup.ready())
    }

    func testASavedCleanupModelThatIsNotOnThePhoneGivesWayToS1Mini() async throws {
        let root = folder.appendingPathComponent("absent", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("config"), withIntermediateDirectories: true)
        try Data("{\"speechModel\":\"\",\"cleanup\":true,\"cleanupModel\":\"kirinki-edit-14m\"}".utf8).write(to: root.appendingPathComponent("config/phone.json"))
        try installS1Mini(in: root)
        let phone = try await Task.detached { try PhoneRepository(data: root, physicalMemory: 6_000_000_000) }.value
        defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
        XCTAssertEqual(phone.selectedCleanupModel, "s1-mini")
        XCTAssertTrue(phone.localCleanup.ready())
    }

    func testADownloadedCleanupModelIsSelected() async throws {
        let root = folder.appendingPathComponent("download", isDirectory: true)
        let phone = try await Task.detached { try PhoneRepository(data: root, physicalMemory: 6_000_000_000) }.value
        defer { phone.engine.shutdown(); phone.localCleanup.shutdown() }
        XCTAssertEqual(phone.selectedCleanupModel, "kirinki-edit-14m")
        // A model that is on the phone already needs no network.
        try installS1Mini(in: root)
        let finished = try await phone.download(id: "s1-mini", progress: nil)
        XCTAssertTrue(finished)
        XCTAssertEqual(phone.selectedCleanupModel, "s1-mini")
        XCTAssertTrue(phone.localCleanup.ready())
    }

    func testMissingCleanupSelectionPreservesSpeechAndCleanupChoices() async {
        let speech = repository.selectedModel
        let cleanup = repository.selectedCleanupModel
        do {
            try await repository.selectModel(id: "s1-mini")
            XCTFail("A cleanup model must pass verification before selection.")
        } catch { XCTAssertFalse(phoneError(error).isEmpty) }
        XCTAssertEqual(repository.selectedModel, speech)
        XCTAssertEqual(repository.selectedCleanupModel, cleanup)
    }

    func testDictationNoticesExplainCoreErrors() {
        XCTAssertEqual(dictationNotice("ENGINE_NO_SPEECH"), "No speech was found. Try again.")
        XCTAssertEqual(dictationNotice("ENGINE_CRASHED"), "Speech recognition stopped. Try again.")
        XCTAssertEqual(dictationNotice("UNKNOWN_CODE"), "Dictation failed. Start again from the keyboard.")
    }

    func testKeyboardNoticesUsePlainWordsForEveryFailure() {
        XCTAssertEqual(keyboardNotice("ENGINE_NO_SPEECH"), "No speech heard")
        XCTAssertEqual(keyboardNotice("ENGINE_CRASHED"), "Transcription failed. Dictate again.")
        XCTAssertEqual(keyboardNotice("ENGINE_NO_MODEL"), "Download a speech model in Hushpen.")
        XCTAssertEqual(keyboardNotice("CAPTURE_FAILED"), "Microphone stopped. Try again.")
        XCTAssertEqual(keyboardNotice("BACKGROUND_TIME"), "iOS stopped Hushpen before the text was ready. Try again.")
        XCTAssertEqual(keyboardNotice("RECORDING_SAVED"), "Your recording is saved. Open Hushpen to get its text.")
        XCTAssertEqual(keyboardNotice("MICROPHONE_OFF"), "The microphone is off for Hushpen. Open Hushpen to allow it.")
        XCTAssertEqual(keyboardNotice("anything else"), "Dictation failed. Try again.")
    }

    func testFreshDictationCancelsOnlyAbandonedRecordings() throws {
        let store = try FlowSessionStore(root: folder)
        let abandoned = try store.begin()
        _ = try store.request(for: abandoned.url)
        _ = try DictationModel(repository: repository, store: store)
        XCTAssertEqual(try store.current()?.state, .cancelled)

        let pending = try store.begin()
        _ = try DictationModel(repository: repository, store: store)
        XCTAssertEqual(try store.request(for: pending.url).state, .recording)
        try store.complete(id: pending.id, text: "Ready")
        _ = try DictationModel(repository: repository, store: store)
        XCTAssertEqual(try store.consume(id: pending.id), "Ready")
    }

    func testDamagedSessionDoesNotBlockFreshDictation() throws {
        let store = try FlowSessionStore(root: folder)
        let file = folder.appendingPathComponent("Flow/session.json")
        let damaged = Data("damaged".utf8)
        try damaged.write(to: file)
        _ = try DictationModel(repository: repository, store: store)
        XCTAssertEqual(try Data(contentsOf: file), damaged)
        XCTAssertEqual(try store.begin().state, .pending)
    }

    /// A tone as the microphone sends it.
    private func tone(rate: Double, channels: AVAudioChannelCount, seconds: Double) throws -> AVAudioPCMBuffer {
        let format = try XCTUnwrap(AVAudioFormat(standardFormatWithSampleRate: rate, channels: channels))
        let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(rate * seconds)))
        buffer.frameLength = buffer.frameCapacity
        for channel in 0..<Int(channels) {
            for frame in 0..<Int(buffer.frameLength) { buffer.floatChannelData![channel][frame] = 0.5 * sin(Float(frame) * 440 * 2 * .pi / Float(rate)) }
        }
        return buffer
    }

    /// Headphones that connect in the middle of a take bring another rate and another number of channels.
    func testATakeGoesOnWhenTheInputChangesItsFormat() throws {
        let tap = MicrophoneTap(), url = folder.appendingPathComponent("take.wav")
        tap.receive(try tone(rate: 48_000, channels: 1, seconds: 1))
        XCTAssertFalse(tap.recording, "sound outside of a take is thrown away")
        try tap.begin(url: url, longest: 60)
        for _ in 0..<10 { tap.receive(try tone(rate: 48_000, channels: 1, seconds: 0.1)) }
        for _ in 0..<10 { tap.receive(try tone(rate: 44_100, channels: 2, seconds: 0.1)) }
        tap.end()
        let file = try AVAudioFile(forReading: url)
        XCTAssertEqual(file.fileFormat.sampleRate, 16_000)
        XCTAssertEqual(file.fileFormat.channelCount, 1)
        XCTAssertEqual(Double(file.length) / 16_000, 2, accuracy: 0.05)
        let read = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)))
        try file.read(into: read)
        let loudness = FlowLevel.decibels(UnsafeBufferPointer(start: read.floatChannelData![0], count: Int(read.frameLength)))
        XCTAssertEqual(loudness, -9, accuracy: 1.5)
    }

    func testATakeEndsAtItsLongestTime() throws {
        let tap = MicrophoneTap()
        let ended = expectation(description: "The take says that it is full")
        ended.assertForOverFulfill = false
        tap.ended = { whole in
            XCTAssertTrue(whole)
            ended.fulfill()
        }
        try tap.begin(url: folder.appendingPathComponent("long.wav"), longest: 0.5)
        for _ in 0..<8 { tap.receive(try tone(rate: 48_000, channels: 1, seconds: 0.1)) }
        wait(for: [ended], timeout: 1)
        XCTAssertLessThan(tap.seconds, 0.7)
        tap.end()
        XCTAssertFalse(tap.recording)
    }

    func testAMicrophoneWithoutATakeIsNotOpen() {
        let microphone = Microphone()
        microphone.stop()
        XCTAssertFalse(microphone.isOpen)
        microphone.release()
        XCTAssertFalse(microphone.isOpen)
    }

    func testFailedReconnectClassifiesTheOpenTakeExactlyOnce() throws {
        for (duration, expected) in [(0.6, "finish"), (0.5, "fail"), (0.0, "lost")] {
            let tap = MicrophoneTap()
            let mic = Microphone(tap: tap)
            var events: [String] = []
            mic.finished = { events.append("finish"); tap.end() }
            mic.failed = { _ in events.append("fail"); tap.end() }
            mic.lost = { events.append("lost") }
            if duration > 0 {
                // Short buffers as from a microphone: the converter keeps back the end of one that is longer than 4,096 frames.
                func half() throws {
                    for _ in 0..<Int((duration / 0.1).rounded()) { tap.receive(try tone(rate: 16_000, channels: 1, seconds: 0.05)) }
                }
                try tap.begin(url: folder.appendingPathComponent("\(expected).wav"), longest: 60)
                try half()
                mic.restoreInput {}
                XCTAssertTrue(tap.recording)
                try half()
                XCTAssertEqual(tap.seconds, duration, accuracy: 0.001)
            }
            mic.restoreInput { throw CocoaError(.fileReadUnknown) }
            mic.beat()
            XCTAssertEqual(events, [expected])
        }
    }
}
