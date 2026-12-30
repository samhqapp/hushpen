import CryptoKit
import Darwin
import Foundation
import notify

enum FlowSessionState: String, Codable {
    case pending, recording, completed, cancelled, consumed, failed
}

enum FlowSessionCommand: String, Codable {
    /// `record` asks an app that holds the microphone ready to start by itself.
    case start, record, stop, cancel
}

struct FlowSession: Codable, Equatable {
    let id: UUID
    let createdAt: Date
    let expiresAt: Date
    var state: FlowSessionState
    var text: String?
    var command: FlowSessionCommand?
    /// Plain words for the keyboard when the state is `failed`.
    var message: String?
    /// Edit by voice: the selected text that the spoken words change. Nil for a dictation.
    var selection: String? = nil
    /// The selection only gets cleaned up. Nothing is recorded.
    var cleanup: Bool? = nil
    /// The keyboard had to read the selection with the cursor, so nothing is selected any more. The text stands before
    /// the cursor at this place, a hash of the text around it. Nil while the text is still selected.
    var place: String? = nil
    /// The text before the selection, as far as iOS shows it, to see that all of the selection and nothing else is gone.
    var before: String? = nil

    var cleansSelection: Bool { cleanup == true && selection != nil }

    /// A session that is over keeps none of the text of the other app in the shared container.
    mutating func forget() {
        text = nil
        selection = nil
        place = nil
        before = nil
    }

    var url: URL {
        URL(string: "hushpen://dictate?session=\(id.uuidString)")!
    }
}

enum FlowSessionError: LocalizedError {
    case unavailable, invalidURL, stale, wrongState, invalidText, damaged

    var errorDescription: String? {
        switch self {
        case .unavailable: "Allow Full Access for the Hushpen keyboard."
        case .invalidURL: "This dictation link is not valid."
        case .stale: "This dictation has ended. Start again from the keyboard."
        case .wrongState: "This dictation was already started or ended. Start again from the keyboard."
        case .invalidText: "The dictation text is empty or too long."
        case .damaged: "The dictation could not be read. Start again from the keyboard."
        }
    }
}

final class FlowSessionStore: @unchecked Sendable {
    static let groupIdentifier = SystemVoices.group
    private let file: URL

    convenience init(groupIdentifier: String = FlowSessionStore.groupIdentifier) throws {
        guard let root = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: groupIdentifier
        ) else { throw FlowSessionError.unavailable }
        try self.init(root: root)
    }

    init(root: URL) throws {
        let directory = root.appendingPathComponent("Flow", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var privateDirectory = directory
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try privateDirectory.setResourceValues(values)
        file = directory.appendingPathComponent("session.json")
    }

    static func context(before: String?, after: String?, selection: String?) -> String {
        let parts = [before, after, selection]
        let data = (try? JSONEncoder().encode(parts)) ?? Data()
        return SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    private static func pending(_ now: Date) -> FlowSession {
        FlowSession(id: UUID(), createdAt: now, expiresAt: now.addingTimeInterval(lifetime),
                    state: .pending, command: .start)
    }

    func begin(now: Date = Date()) throws -> FlowSession {
        try transaction(replacingDamaged: true) { stored in
            let session = Self.pending(now)
            stored = session
            return session
        }
    }

    /// A refresh may only replace the precise state it read, including an absent file.
    func begin(replacing expected: FlowSession?, now: Date = Date()) throws -> FlowSession? {
        try transaction(replacingDamaged: expected == nil) { stored in
            guard stored == expected, stored?.state != .recording, stored?.state != .completed else { return nil }
            let session = Self.pending(now)
            stored = session
            return session
        }
    }

    func expireRecording(id: UUID, now: Date = Date()) throws -> FlowSession? {
        try transaction { stored in
            guard stored?.id == id, stored?.state == .recording else { return nil }
            let session = Self.pending(now)
            stored = session
            return session
        }
    }

    /// Longer selections would not fit the session file.
    static let selectionLimit = 100_000

    /// A cleanup of more characters would not end before its session does.
    static let cleanupLimit = 20_000

    /// Makes the pending session an edit of `selection` by voice, or its cleanup.
    func edit(id: UUID, selection: String, cleanup: Bool = false, place: String? = nil, before: String? = nil, now: Date = Date()) throws {
        guard !selection.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              selection.utf8.count <= Self.selectionLimit,
              !cleanup || selection.count <= Self.cleanupLimit else { throw FlowSessionError.invalidText }
        try transaction { stored in
            guard var session = stored, session.id == id, Self.isLive(session, now: now)
            else { throw FlowSessionError.stale }
            guard session.state == .pending else { throw FlowSessionError.wrongState }
            session.selection = selection
            session.cleanup = cleanup ? true : nil
            session.place = place
            session.before = before
            stored = session
        }
    }

    /// Asks the app to start without being opened. It answers by turning the session into `recording`.
    func startInPlace(id: UUID, now: Date = Date()) throws {
        try transaction { stored in
            guard var session = stored, session.id == id, Self.isLive(session, now: now)
            else { throw FlowSessionError.stale }
            guard session.state == .pending else { throw FlowSessionError.wrongState }
            session.command = .record
            stored = session
        }
    }

    func request(for url: URL, now: Date = Date()) throws -> FlowSession {
        guard let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.scheme == "hushpen", parts.host == "dictate", parts.path.isEmpty,
              parts.user == nil, parts.password == nil, parts.port == nil, parts.fragment == nil,
              let items = parts.queryItems, items.count == 1, items[0].name == "session",
              let value = items[0].value, let id = UUID(uuidString: value)
        else { throw FlowSessionError.invalidURL }
        return try transaction { stored in
            // A keyboard can stay open longer than a request lives. Its microphone must work all the same.
            guard var session = stored, session.id == id, session.createdAt <= now,
                  session.state == .pending || Self.isLive(session, now: now)
            else { throw FlowSessionError.stale }
            guard session.state == .pending else { throw FlowSessionError.wrongState }
            // The 10 minutes count from the start of recording, not from when the keyboard opened.
            session = FlowSession(
                id: session.id, createdAt: now, expiresAt: now.addingTimeInterval(Self.lifetime),
                state: .recording, selection: session.selection, cleanup: session.cleanup, place: session.place, before: session.before
            )
            stored = session
            return session
        }
    }

    func complete(id: UUID, text: String, now: Date = Date()) throws {
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              text.utf8.count <= 1_048_576 else { throw FlowSessionError.invalidText }
        try transaction { stored in
            guard var session = stored, session.id == id, Self.isLive(session, now: now)
            else { throw FlowSessionError.stale }
            guard session.state == .recording else { throw FlowSessionError.wrongState }
            session.text = text
            session.state = .completed
            session.command = nil
            stored = session
        }
    }

    /// Takes back a cancel. A cancel forgets the text of an edit, so the app gives back the session it holds.
    func resume(id: UUID, edit: FlowSession? = nil, now: Date = Date()) throws {
        try transaction { stored in
            guard var session = stored, session.id == id, Self.isLive(session, now: now)
            else { throw FlowSessionError.stale }
            guard session.state == .cancelled else { throw FlowSessionError.wrongState }
            session.state = .recording
            session.command = nil
            if let edit, edit.id == id {
                session.selection = edit.selection
                session.place = edit.place
                session.before = edit.before
            }
            stored = session
        }
    }

    func cancel(id: UUID, now: Date = Date()) throws {
        try transaction { stored in
            guard var session = stored, session.id == id, Self.isLive(session, now: now)
            else { throw FlowSessionError.stale }
            guard session.state != .consumed, session.state != .completed else { throw FlowSessionError.wrongState }
            session.state = .cancelled
            session.forget()
            session.command = .cancel
            stored = session
        }
    }

    /// Ends a recording that produced no text, so the keyboard can say why instead of going quiet.
    func fail(id: UUID, message: String, now: Date = Date()) throws {
        try transaction { stored in
            guard var session = stored, session.id == id, Self.isLive(session, now: now)
            else { throw FlowSessionError.stale }
            guard session.state == .recording else { throw FlowSessionError.wrongState }
            session.state = .failed
            session.forget()
            session.command = nil
            session.message = message
            stored = session
        }
    }

    func stop(id: UUID, now: Date = Date()) throws {
        try transaction { stored in
            guard var session = stored, session.id == id, Self.isLive(session, now: now)
            else { throw FlowSessionError.stale }
            guard session.state == .recording else { throw FlowSessionError.wrongState }
            session.command = .stop
            stored = session
        }
    }

    func cancelAbandonedRecording() throws {
        try transaction(replacingDamaged: true) { stored in
            guard var session = stored, session.state == .recording else { return }
            session.state = .cancelled
            session.forget()
            session.command = .cancel
            stored = session
        }
    }

    func current(now: Date = Date()) throws -> FlowSession? {
        try transaction { stored in
            guard let session = stored else { return nil }
            guard Self.isLive(session, now: now) else {
                stored = nil
                return nil
            }
            return session
        }
    }

    func mayRecord(id: UUID, now: Date = Date()) throws -> Bool {
        guard let session = try current(now: now) else { return false }
        return session.id == id && session.state == .recording && session.command == nil
    }

    /// Hands the text over once. The caller inserts it at the cursor it has now: the user may
    /// have typed, or moved to another field, while the app was transcribing.
    func consume(id: UUID, now: Date = Date()) throws -> String? {
        try transaction { stored in
            guard var session = stored, session.id == id, Self.isLive(session, now: now),
                  session.state == .completed else { return nil }
            let text = session.text
            session.state = .consumed
            session.forget()
            stored = session
            return text
        }
    }

    private static func isLive(_ session: FlowSession, now: Date) -> Bool {
        session.createdAt <= now && session.expiresAt > now
            && session.expiresAt.timeIntervalSince(session.createdAt) == lifetime
    }

    private static let lifetime: TimeInterval = 600

    private func transaction<T>(
        replacingDamaged: Bool = false, _ body: (inout FlowSession?) throws -> T
    ) throws -> T {
        let coordinator = NSFileCoordinator()
        var coordinationError: NSError?
        var result: Result<T, Error>?
        var changed = false
        coordinator.coordinate(writingItemAt: file, options: .forMerging, error: &coordinationError) { url in
            result = Result {
                var session: FlowSession?
                if FileManager.default.fileExists(atPath: url.path) {
                    do {
                        let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
                        guard size <= 1_100_000 else { throw FlowSessionError.damaged }
                        let data = try Data(contentsOf: url)
                        guard data.count <= 1_100_000 else { throw FlowSessionError.damaged }
                        do {
                            session = try JSONDecoder().decode(FlowSession.self, from: data)
                        } catch is DecodingError {
                            throw FlowSessionError.damaged
                        }
                    } catch FlowSessionError.damaged where replacingDamaged {
                        session = nil
                    }
                }
                let original = session
                let value = try body(&session)
                guard session != original else { return value }
                if let session {
                    var options: Data.WritingOptions = [.atomic]
                    #if os(iOS)
                    options.insert(.completeFileProtection)
                    #endif
                    let encoded = try JSONEncoder().encode(session)
                    guard encoded.count <= 1_100_000 else { throw FlowSessionError.invalidText }
                    try encoded.write(to: url, options: options)
                } else if FileManager.default.fileExists(atPath: url.path) {
                    try FileManager.default.removeItem(at: url)
                }
                changed = true
                return value
            }
        }
        if let coordinationError { throw coordinationError }
        guard let result else { throw FlowSessionError.unavailable }
        if changed { notify_post(FlowSessionObservation.name) }
        return try result.get()
    }
}

@MainActor
final class RecordingWatch {
    private(set) var id: UUID?
    private(set) var task: Task<Void, Never>?

    func start(_ id: UUID, tick: @escaping @MainActor () -> Void) {
        guard self.id != id else { return }
        cancel()
        self.id = id
        task = Task { [weak self] in
            while !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
                guard !Task.isCancelled, self?.id == id else { return }
                tick()
            }
        }
    }

    func cancel() {
        task?.cancel()
        task = nil
        id = nil
    }
}

final class FlowSessionObservation {
    static let name = "com.mandalsuraj.hushpen.flow.changed"
    private var token: Int32 = -1

    init(changed: @escaping @Sendable () -> Void) throws {
        let status = notify_register_dispatch(Self.name, &token, .main) { _ in changed() }
        guard status == NOTIFY_STATUS_OK else { throw FlowSessionError.unavailable }
    }

    deinit { if token != -1 { notify_cancel(token) } }
}

/// Tells the app that the keyboard is in use, so a waiting microphone waits on. It says nothing about what is typed.
enum FlowTouch {
    static let name = "com.mandalsuraj.hushpen.flow.touch"
    /// Not every key counts: one notice in this time is enough for a wait of minutes.
    static let pause: TimeInterval = 15

    static func post() { notify_post(name) }

    final class Observer {
        private var token: Int32 = -1

        init(touched: @escaping @Sendable () -> Void) throws {
            let status = notify_register_dispatch(FlowTouch.name, &token, .main) { _ in touched() }
            guard status == NOTIFY_STATUS_OK else { throw FlowSessionError.unavailable }
        }

        deinit { if token != -1 { notify_cancel(token) } }
    }
}
