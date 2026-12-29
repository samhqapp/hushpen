import AVFoundation
import Foundation
import Observation
import OSLog
import UIKit

@Observable @MainActor
final class DictationModel {
    private let repository: PhoneRepository
    private let store: FlowSessionStore
    private let microphone = Microphone()
    private let activity = PhoneActivity()
    private var machine: Dictation
    private var flow: FlowSession?
    private var generation = UUID()
    private var audio: [UInt64: URL] = [:]
    private var notes: [UInt64: RunNotes] = [:]
    private var jobs: [UInt64: Task<Void, Never>] = [:]
    private var timer: Task<Void, Never>?
    private var observation: FlowSessionObservation?
    private var backgroundTask: UIBackgroundTaskIdentifier = .invalid
    private var active = true
    private var failedCode = ""
    private(set) var state = "idle"
    private(set) var sessionID = ""
    private(set) var result = ""
    private(set) var recoverable = false
    private(set) var busy = false
    /// No speech model is ready, so nothing was recorded.
    private(set) var needsModel = false
    /// The page is about the selected text of another app: nothing listens, and nothing listened.
    private(set) var cleansSelection = false
    var notice = ""
    /// Called after a finished dictation is kept in the phone history, with its text.
    var kept: (@MainActor (String) -> Void)?
    /// Takes the recording of a dictation that ended without text. False when it could not.
    var rescue: (@MainActor (URL) -> Bool)?
    static let recordings = FileManager.default.temporaryDirectory.appendingPathComponent("dictation", isDirectory: true)
    /// The microphone stays open until then, so the keyboard can start the next dictation without opening the app.
    private(set) var readyUntil: Date?
    private var readyTimer: Task<Void, Never>?
    private var asks: FlowSessionObservation?
    private var touches: FlowTouch.Observer?
    private var pulse: Timer?
    private var preparing: Date?
    private(set) var listeningSince = Date()

    init(repository: PhoneRepository, store: FlowSessionStore) throws {
        self.repository = repository
        self.store = store
        machine = try Dictation(maxMinutes: 5)
        try store.cancelAbandonedRecording()
        microphone.failed = { [weak self] message in
            guard let self else { return }
            self.notice = message
            self.abort(failure: keyboardNotice("CAPTURE_FAILED"))
        }
        microphone.finished = { [weak self] in
            guard let self, self.state == "listening" else { return }
            self.send(.toggle)
        }
        microphone.lost = { [weak self] in self?.endReady() }
        report()
    }

    // MARK: Ready microphone

    /// Tells the keyboard about the speech model and the microphone.
    func report() {
        let model: SpeechStatus.Model
        if state == "listening", preparing != nil { model = .loading }
        else if state == "listening", repository.speechPrepared { model = .ready }
        else { model = repository.speechReady ? .idle : .missing }
        SpeechStatus(model: model, since: preparing ?? Date(), readyUntil: readyUntil).write()
    }

    /// Loads the speech model while the keyboard shows that it does.
    private func prepare() {
        guard preparing == nil, !repository.speechElsewhere else { return }
        let token = generation
        preparing = Date()
        report()
        let wav = audio.values.first
        Task {
            await repository.prepareSpeech(for: wav)
            guard generation == token else { return }
            preparing = nil
            report()
        }
    }

    /// After a take, however it ended: closes the microphone, or keeps it open for as long as the person chose. The time
    /// starts anew with every dictation and while the keyboard is in use.
    private func rest() {
        let minutes = KeyboardSetting.readyMinutes
        guard minutes > 0, microphone.isOpen else { return endReady() }
        do {
            if asks == nil { asks = try FlowSessionObservation { [weak self] in Task { @MainActor in await self?.answer() } } }
            if touches == nil { touches = try FlowTouch.Observer { [weak self] in Task { @MainActor in self?.touched() } } }
        } catch { return endReady() }
        readyUntil = Date().addingTimeInterval(Double(minutes) * 60)
        report()
        readyTimer?.cancel()
        readyTimer = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(minutes * 60)) } catch { return }
            guard let self else { return }
            // A long dictation is no idle time.
            if self.busy { self.rest() } else { self.endReady() }
        }
        if !busy { showReady() }
    }

    /// The keyboard is in use, or the person chose another time or Off. The end of a running dictation does the same by itself.
    func touched() {
        if readyUntil != nil, !busy { rest() }
    }

    private func showReady() {
        guard let readyUntil else { return }
        PhoneActivity.actions = { [weak self] _ in self?.endReady() }
        // The same activity as the dictation: iOS lets no app in the background start another one.
        activity.show(.dictation, id: UUID(), state: .init(phase: "ready", until: readyUntil), stale: readyUntil)
    }

    /// Closes the waiting microphone. A dictation that runs goes on, and its microphone closes at its end.
    func endReady() {
        readyTimer?.cancel()
        readyTimer = nil
        asks = nil
        touches = nil
        if readyUntil != nil {
            readyUntil = nil
            PhoneActivity.actions = nil
            report()
        }
        guard !busy else { return }
        activity.end()
        microphone.release()
    }

    /// The app holds the microphone: it listens, or waits for the keyboard.
    var microphoneOn: Bool { readyUntil != nil || state == "listening" }

    /// The person turns the microphone off now, so the orange dot goes. Words that were spoken still become text.
    func stopMicrophone() {
        if state == "listening" { send(.toggle) }
        endReady()
        // `endReady` leaves a running dictation its microphone. The take is closed by now, so nothing needs it.
        microphone.release()
    }

    /// The keyboard asks for a dictation without opening the app.
    private func answer() async {
        guard let until = readyUntil, until > Date(), !busy, let asked = try? store.current(),
              asked.state == .pending, asked.command == .record else { return }
        // Without an answer the keyboard opens the app, and there the microphone can start again.
        guard microphone.isOpen else { return endReady() }
        await open(url: asked.url)
        if !active, state == "listening" { prepare() }
    }

    /// Ends a request that cannot start now, and lets the keyboard say why.
    func refuse(url: URL, _ message: String) {
        guard let asked = try? store.request(for: url) else { return }
        try? store.fail(id: asked.id, message: message)
    }

    // MARK: Dictation

    func open(url: URL) async {
        // The keyboard opens the app when an answer takes too long. The answer may have come meanwhile.
        if let flow, busy, flow.url == url { return }
        needsModel = false
        let requested: FlowSession
        do { requested = try store.request(for: url) }
        catch { notice = error.localizedDescription; return }
        do {
            abort()
            flow = requested
            observation = try FlowSessionObservation { [weak self] in
                Task { @MainActor in self?.handleSignal() }
            }
            sessionID = requested.id.uuidString
            generation = UUID()
            machine = try Dictation(maxMinutes: 5)
            result = ""
            notice = ""
            cleansSelection = requested.cleansSelection
            if cleansSelection, let selection = requested.selection { return clean(selection, for: requested) }
            // Asked before the microphone opens: words spoken without a model would be lost.
            needsModel = !repository.speechReady
            if needsModel { abort(failure: keyboardNotice("ENGINE_NO_MODEL")); return }
            if AVAudioApplication.shared.recordPermission != .granted {
                guard await AVAudioApplication.requestRecordPermission() else {
                    throw MobileError.Failed(detail: microphoneOffNotice)
                }
            }
            guard flow?.id == requested.id else { return }
            // iOS can refuse the microphone in the first moments after the app comes to the front.
            for attempt in 1...8 {
                do { try openMicrophone(); break } catch {
                    guard attempt < 8 else { throw error }
                    try await Task.sleep(for: .milliseconds(250))
                    guard flow?.id == requested.id else { return }
                }
            }
            guard try store.mayRecord(id: requested.id) else { abort(); return }
            send(.toggle)
        } catch {
            notice = phoneError(error)
            abort(failure: keyboardNotice(notice == microphoneOffNotice ? "MICROPHONE_OFF" : ""))
        }
    }

    /// Cleans up the text that is selected in another app. It never opens the microphone.
    private func clean(_ selection: String, for request: FlowSession) {
        needsModel = !repository.canClean
        if needsModel { return abort(failure: "Download a cleanup model in Hushpen.") }
        state = "cleaning"
        busy = true
        beat()
        PhoneActivity.actions = nil
        activity.show(.dictation, id: request.id, state: .init(phase: state), stale: request.expiresAt)
        updateBackgroundTask()
        scheduleWake()
        let token = generation
        jobs[0] = Task { [weak self, repository] in
            do {
                let cleaned = try await repository.clean(selection: selection)
                guard let self, self.generation == token, !Task.isCancelled else { return }
                guard cleaned != selection else {
                    self.notice = "There is nothing to clean up in this text."
                    self.abort(failure: self.notice)
                    // A good text is no failure.
                    self.state = "done"
                    return
                }
                try self.store.complete(id: request.id, text: cleaned)
                self.result = cleaned
                self.notice = "Swipe right along the bottom edge. The new text replaces the one you selected."
                self.state = "done"
                self.handedOver()
            } catch {
                guard let self, self.generation == token, !Task.isCancelled else { return }
                self.notice = phoneError(error)
                self.abort(failure: self.notice)
            }
        }
    }

    /// The keyboard has the text, or will read it when it shows again.
    private func handedOver() {
        jobs.removeAll()
        flow = nil
        observation = nil
        busy = false
        endBackgroundTask()
        timer?.cancel()
        timer = nil
        rest()
    }

    private func openMicrophone() throws {
        #if DEBUG
        // An open microphone keeps the app running in the background, so a test of that asks for it.
        if fixture != nil, ProcessInfo.processInfo.environment["HUSHPEN_TEST_MICROPHONE"] == nil { return }
        #endif
        try microphone.open()
    }

    func finish() { send(.toggle) }
    func cancel() { if flow?.cleansSelection == true { abort() } else { send(.cancel) } }
    func recover() { send(.recover) }

    func setActive(_ value: Bool) {
        active = value
        // iOS rejects GPU work from the background, so models loaded from now on run on the CPU.
        setBackground(background: !value)
        updateBackgroundTask()
        // The person went back to their app and speaks there. Loaded any earlier, the model would use the GPU.
        if !value, state == "listening" { prepare() }
        if value { handleSignal(); report() }
    }

    /// Ends the dictation. A `failure` tells the keyboard why no text came; without one the session is cancelled.
    func abort(failure: String? = nil) {
        generation = UUID()
        preparing = nil
        timer?.cancel()
        timer = nil
        observation = nil
        endBackgroundTask()
        repository.cancelSpeech()
        jobs.values.forEach { $0.cancel() }
        jobs.removeAll()
        repository.releaseSpeech()
        microphone.stop()
        for file in audio.values { try? FileManager.default.removeItem(at: file) }
        audio.removeAll()
        notes.removeAll()
        if let flow {
            do {
                if let failure { try store.fail(id: flow.id, message: failure) }
                else { try store.cancel(id: flow.id) }
            } catch { if notice.isEmpty { notice = error.localizedDescription } }
        }
        flow = nil
        busy = false
        recoverable = false
        state = "idle"
        rest()
        report()
    }

    /// Ends a dictation whose text does not come, and keeps its recording for the notes.
    private func giveUp(_ code: String) {
        // The words are there. Only the cleanup did not end in time, so they go in as they were spoken.
        if state == "cleaning", flow?.selection == nil, let (session, run) = notes.first, !run.raw.isEmpty {
            jobs.values.forEach { $0.cancel() }
            generation = UUID()
            notes[session]?.cleanup = "timeout"
            return send(.cleaned(session: session, text: repository.ruleText(run.raw)))
        }
        // The words over a selection are an instruction and no text to keep.
        var saved = false
        if state == "transcribing" || state == "cleaning", flow?.selection == nil {
            for (session, file) in audio {
                if rescue?(file) == true { saved = true }
                // A recording that could not be kept now stays where the next start of the app finds it.
                audio[session] = nil
            }
        }
        let code = saved ? "RECORDING_SAVED" : code
        notice = keyboardNotice(code)
        abort(failure: notice)
    }

    private func scheduleWake() {
        timer?.cancel()
        timer = nil
        guard let flow else { return }
        // Some seconds early: the keyboard reads no answer from a session that is over.
        let end = flow.expiresAt.addingTimeInterval(-5)
        let expiry = UInt64(max(1, end.timeIntervalSinceNow * 1000))
        let delay = min(machine.nextWakeMs(nowMs: now()) ?? expiry, expiry)
        timer = Task { [weak self] in
            do { try await Task.sleep(for: .milliseconds(Int64(clamping: delay))) }
            catch { return }
            guard let self, !Task.isCancelled, self.flow != nil else { return }
            if end <= Date() { return self.giveUp("TOO_LONG") }
            self.send(.tick)
        }
    }

    enum Signal { case superseded, cancel, finish }

    nonisolated static func signal(for id: UUID, state: String, read: () throws -> FlowSession?) rethrows -> Signal? {
        guard let current = try read(), current.id == id else { return .superseded }
        if current.state == .cancelled, state != "cancelled" { return .cancel }
        if current.command == .stop, state == "listening" { return .finish }
        return nil
    }

    private func handleSignal() {
        guard let flow else { return }
        do {
            switch try Self.signal(for: flow.id, state: state, read: { try store.current() }) {
            case .superseded: abort()
            case .cancel: cancel()
            case .finish: finish()
            case nil: break
            }
        } catch FlowSessionError.damaged {
            notice = FlowSessionError.damaged.localizedDescription
            abort()
        } catch {
            // A locked phone can prevent a read. The next pulse retries even without another notice.
            Logger(subsystem: "com.mandalsuraj.hushpen", category: "Dictation").notice("The session could not be read: \(error.localizedDescription, privacy: .public)")
        }
    }

    private func updateBackgroundTask() {
        if active || !busy || state == "listening" { endBackgroundTask(); return }
        guard backgroundTask == .invalid else { return }
        backgroundTask = UIApplication.shared.beginBackgroundTask(withName: "Dictation") { [weak self] in
            // iOS ends the app if the task is still open when this returns, so the failure is written now.
            MainActor.assumeIsolated { self?.giveUp("BACKGROUND_TIME") }
        }
    }

    private func endBackgroundTask() {
        guard backgroundTask != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundTask)
        backgroundTask = .invalid
    }

    private func send(_ event: DictationEvent) {
        guard flow != nil else { return }
        do {
            let time = now()
            if case .recover = event, machine.snapshot(nowMs: time).recoverableSession != nil, let flow {
                try store.resume(id: flow.id, edit: flow)
            }
            for effect in try machine.handle(event: event, nowMs: time) { try execute(effect) }
            let snapshot = machine.snapshot(nowMs: now())
            let cancelled = snapshot.state == "cancelled" && state != "cancelled"
            let wasListening = state == "listening"
            state = snapshot.state
            if wasListening && state != "listening" { report() }
            recoverable = snapshot.recoverableSession != nil
            busy = ["listening", "transcribing", "cleaning"].contains(state)
            beat()
            if cancelled, let flow { try store.cancel(id: flow.id) }
            if busy, let flow {
                // A dictation has no buttons of its own: the keyboard has them.
                PhoneActivity.actions = nil
                activity.show(.dictation, id: flow.id, state: .init(phase: state, since: state == "listening" ? listeningSince : nil), stale: flow.expiresAt)
            } else if readyUntil != nil { showReady() }
            else { activity.end() }
            updateBackgroundTask()
            if !busy && !recoverable && state != "done" && flow != nil {
                abort(failure: state == "failed" ? keyboardNotice(failedCode) : nil)
            } else { scheduleWake() }
        } catch {
            notice = phoneError(error)
            abort(failure: keyboardNotice(""))
        }
    }

    /// While text is made no loudness goes to the keyboard. A sign once a second tells it that the app still runs.
    private func beat() {
        guard busy, pulse == nil else { return }
        pulse = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                if self.busy { self.handleSignal() }
                if self.state == "listening", self.preparing == nil, self.repository.speechPrepared { self.report() }
                if self.busy { return self.microphone.beat() }
                self.pulse?.invalidate()
                self.pulse = nil
            }
        }
    }

    #if DEBUG
    /// Tests have no microphone. The file stands in for it.
    private var fixture: URL? {
        let documentsWav = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("flow-test.wav")
        return ProcessInfo.processInfo.environment["HUSHPEN_TEST_WAV"].map {
            $0 == "documents" ? documentsWav : URL(fileURLWithPath: $0)
        } ?? (FileManager.default.fileExists(atPath: documentsWav.path) ? documentsWav : nil)
    }

    /// Writes `source` as fast as a person would speak it.
    private func speak(_ source: URL, into file: URL) throws {
        let from = try FileHandle(forReadingFrom: source)
        try (from.read(upToCount: 4096) ?? Data()).write(to: file)
        let to = try FileHandle(forWritingTo: file)
        try to.seekToEnd()
        Task.detached {
            let start = ContinuousClock.now
            var written = 0
            while let piece = try? from.read(upToCount: 16_000), !piece.isEmpty {
                try? to.write(contentsOf: piece)
                written += 1
                try? await Task.sleep(until: start + .milliseconds(500 * written), clock: .continuous)
            }
            try? to.close()
        }
    }
    #endif

    private func execute(_ effect: DictationEffect) throws {
        switch effect {
        case let .startCapture(session):
            let folder = Self.recordings
            // The class of the history: the recording must still open when the phone locks before its text is made.
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.protectionKey: PhoneRepository.historyProtection])
            // A folder from an earlier version has a stricter class, and a new file takes the class of its folder.
            try? FileManager.default.setAttributes([.protectionKey: PhoneRepository.historyProtection], ofItemAtPath: folder.path)
            let file = folder.appendingPathComponent("session-\(UUID().uuidString).wav")
            audio[session] = file
            notes[session] = RunNotes()
            listeningSince = Date()
            #if DEBUG
            if let source = fixture {
                if ProcessInfo.processInfo.environment["HUSHPEN_TEST_MICROPHONE"] == "live" { try speak(source, into: file) }
                else { try FileManager.default.copyItem(at: source, to: file) }
                try FileManager.default.setAttributes([.protectionKey: PhoneRepository.historyProtection], ofItemAtPath: file.path)
                microphone.meter(fixture: source)
                return
            }
            #endif
            try microphone.start(url: file)
            // A phone that locks in the middle of a sentence must go on writing it, and the closed file must open again
            // for its text, or for the notes when the text fails.
            try FileManager.default.setAttributes([.protectionKey: PhoneRepository.historyProtection], ofItemAtPath: file.path)
        case let .stopCapture(session, keep):
            // The microphone stays open until the text goes in: that keeps iOS from suspending the app in the background.
            microphone.stop()
            #if DEBUG
            if ProcessInfo.processInfo.environment["HUSHPEN_TEST_MICROPHONE"] == "lost" { microphone.release() }
            #endif
            notes[session]?.stoppedAt = Date()
            if keep, let flow { try store.stop(id: flow.id) }
            if !keep {
                closeMicrophone()
                dropAudio(session)
            }
        case .holdCapture:
            microphone.stop()
            closeMicrophone()
        case let .dropAudio(session):
            dropAudio(session)
        case let .transcribe(session):
            guard let file = audio[session] else { throw MobileError.Failed(detail: "The recording is missing.") }
            let token = generation
            jobs[session] = Task { [weak self, repository] in
                do {
                    let transcript = try await repository.transcribe(wav: file)
                    guard let self, self.generation == token, !Task.isCancelled else { return }
                    self.notes[session]?.heard(transcript)
                    self.send(.transcribed(session: session, text: transcript.text))
                } catch {
                    guard let self, self.generation == token, !Task.isCancelled else { return }
                    Logger(subsystem: "com.mandalsuraj.hushpen", category: "Dictation").error("Transcription failed: \(error.localizedDescription, privacy: .public)")
                    self.giveUp("ENGINE_CRASHED")
                }
            }
        case let .clean(session, raw):
            let token = generation
            if let selection = flow?.selection {
                // The spoken words are the instruction. A failed edit must never put them over the selected text.
                jobs[session] = Task { [weak self, repository] in
                    do {
                        let edited = try await repository.rewrite(selection, instruction: raw)
                        guard let self, self.generation == token, !Task.isCancelled else { return }
                        self.notes[session]?.cleanup = "used"
                        self.send(.cleaned(session: session, text: edited))
                    } catch {
                        guard let self, self.generation == token, !Task.isCancelled else { return }
                        let words = phoneError(error)
                        self.notice = words
                        self.abort(failure: words)
                    }
                }
                return
            }
            jobs[session] = Task { [weak self, repository] in
                do {
                    if let enabled = KeyboardSetting.defaults?.object(forKey: KeyboardSetting.cleanupKey) as? Bool,
                       enabled != repository.choices.cleanup {
                        try await Task.detached { [repository] in try repository.setCleanup(enabled) }.value
                    }
                    let cleaned = try await repository.cleanup(text: raw, keyboard: true)
                    guard let self, self.generation == token, !Task.isCancelled else { return }
                    self.notes[session]?.cleanup = cleaned.outcome
                    self.send(.cleaned(session: session, text: cleaned.text))
                } catch {
                    guard let self, self.generation == token, !Task.isCancelled else { return }
                    self.notice = phoneError(error)
                    self.notes[session]?.cleanup = "error"
                    self.send(.cleaned(session: session, text: raw))
                }
            }
        case let .cancelTranscribe(session):
            repository.cancelSpeech()
            jobs.removeValue(forKey: session)?.cancel()
        case let .stopLlm(session):
            jobs.removeValue(forKey: session)?.cancel()
        case let .insert(session, text, copy):
            guard let flow, !copy else { throw MobileError.Failed(detail: "The keyboard cannot take this text. Start again from the keyboard.") }
            try store.complete(id: flow.id, text: text)
            result = text
            notice = "Return to your previous app. The text goes in at the cursor."
            send(.inserted(session: session))
            self.flow = nil
            observation = nil
            busy = false
            endBackgroundTask()
            rest()
            timer?.cancel()
            timer = nil
        case let .saveRow(session, status, text, _):
            jobs.removeValue(forKey: session)
            dropAudio(session)
            if let run = notes.removeValue(forKey: session), status == "done", let text {
                keep(run, text: text)
            }
        case let .notify(_, code):
            failedCode = code
            notice = dictationNotice(code)
        case let .maxDurationWarning(secondsLeft): notice = "\(secondsLeft) seconds left."
        case .edit: throw MobileError.Failed(detail: "Keyboard editing is unavailable.")
        case .cue, .updatePasteLast, .pasteLast: break
        }
    }

    /// After a take without text, while the dictation still counts as busy.
    private func closeMicrophone() {
        if KeyboardSetting.readyMinutes > 0 { rest() } else { microphone.release() }
    }

    /// A history failure never blocks the text the keyboard waits for.
    private func keep(_ run: RunNotes, text: String) {
        let entry = run.entry(text: text, model: repository.selectedModel)
        Task { [repository, weak self] in
            do {
                _ = try await Task.detached { try repository.history.save(entry: entry) }.value
                self?.kept?(text)
            } catch {
                Logger(subsystem: "com.mandalsuraj.hushpen", category: "History").error("History was not saved: \(error.localizedDescription, privacy: .public)")
            }
        }
    }

    private func dropAudio(_ session: UInt64) {
        guard let file = audio.removeValue(forKey: session) else { return }
        do { try FileManager.default.removeItem(at: file) }
        catch { notice = error.localizedDescription }
    }

    private func now() -> UInt64 { UInt64(ProcessInfo.processInfo.systemUptime * 1000) }
}

/// What one dictation tells the history: the engine's words and times, and how cleanup went.
private struct RunNotes {
    var raw = ""
    var language = ""
    var spokenMs: UInt64 = 0
    var cleanup = "off"
    var stoppedAt: Date?

    mutating func heard(_ transcript: Transcript) {
        raw = transcript.text
        language = transcript.language
        spokenMs = transcript.audioMs
    }

    func entry(text: String, model: String, now: Date = Date()) -> NewHistoryEntry {
        let tookMs = stoppedAt.map { max(0, now.timeIntervalSince($0) * 1000) } ?? 0
        return NewHistoryEntry(
            createdMs: Int64((stoppedAt ?? now).timeIntervalSince1970 * 1000), spokenMs: spokenMs, tookMs: UInt64(tookMs),
            rawText: raw, text: text, modelId: model, language: language, cleanup: cleanup
        )
    }
}

/// What the keyboard pill says when a dictation fails: plain words, never an error string.
func keyboardNotice(_ code: String) -> String {
    switch code {
    case "ENGINE_NO_SPEECH": "No speech heard"
    case "ENGINE_CRASHED": "Transcription failed. Dictate again."
    case "ENGINE_NO_MODEL": "Download a speech model in Hushpen."
    case "CAPTURE_FAILED": "Microphone stopped. Try again."
    case "MICROPHONE_OFF": "The microphone is off for Hushpen. Open Hushpen to allow it."
    case "BACKGROUND_TIME": "iOS stopped Hushpen before the text was ready. Try again."
    case "TOO_LONG": "The text took too long. Try again."
    case "RECORDING_SAVED": "Your recording is saved. Open Hushpen, then Notes."
    default: "Dictation failed. Try again."
    }
}

func dictationNotice(_ code: String) -> String {
    switch code {
    case "ENGINE_NO_SPEECH": "No speech was found. Try again."
    case "ENGINE_CRASHED": "Speech recognition stopped. Try again."
    case "ENGINE_NO_MODEL": "Choose a downloaded speech model."
    case "CAPTURE_FAILED": "Microphone recording failed. Try again."
    case "INSERT_NO_RECEIPT": "The keyboard could not receive the text. Start again."
    default: "Dictation failed. Start again from the keyboard."
    }
}
