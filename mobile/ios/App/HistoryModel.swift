import CoreTransferable
import Foundation
import Observation
import UniformTypeIdentifiers

/// The dictations this phone kept, newest first, read from the phone's own history database.
@Observable @MainActor
final class HistoryModel {
    nonisolated static let pageSize: UInt32 = 50
    private let repository: PhoneRepository
    private var next: HistoryCursor?
    private var generation = 0
    private(set) var entries: [HistoryEntry] = []
    /// The newest dictations for Home. A search on History leaves them alone.
    private(set) var recent: [HistoryEntry] = []
    private(set) var activity: [HistoryActivity] = []
    private(set) var loaded = false
    private(set) var hasMore = false
    var query = ""
    var notice = ""

    init(repository: PhoneRepository) {
        self.repository = repository
        repository.historyModel = self
    }

    /// Reloads the first page for the current search and the numbers behind Home and Stats.
    func refresh() async {
        generation += 1
        let token = generation
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            let (page, recent, activity) = try await Task.detached { [repository] in
                let page = try repository.history.page(query: query, after: nil, limit: Self.pageSize)
                let recent = query.isEmpty ? page.entries : try repository.history.page(query: "", after: nil, limit: Self.pageSize).entries
                return (page, recent, try repository.history.activity(sinceMs: 0))
            }.value
            guard token == generation else { return }
            entries = page.entries
            self.recent = recent
            next = page.next
            hasMore = page.next != nil
            self.activity = activity
            loaded = true
            notice = ""
        } catch { notice = phoneError(error) }
    }

    func loadMore() async {
        guard let cursor = next else { return }
        let token = generation
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            let page = try await Task.detached { [repository] in
                try repository.history.page(query: query, after: cursor, limit: Self.pageSize)
            }.value
            guard token == generation, next == cursor else { return }
            entries += page.entries
            next = page.next
            hasMore = page.next != nil
        } catch { notice = phoneError(error) }
    }

    /// Every dictation as a file. It is written only once a share target asks for it.
    func export(_ format: HistoryExport.Format) -> HistoryExport {
        HistoryExport(history: repository.history, format: format)
    }

    func delete(_ id: String) async {
        do {
            try await Task.detached { [repository] in try repository.history.delete(id: id) }.value
            notice = ""
        } catch { notice = phoneError(error) }
        await refresh()
    }

    func clear() async {
        do {
            try await Task.detached { [repository] in try repository.history.clear() }.value
            notice = ""
        } catch { notice = phoneError(error) }
        await refresh()
    }

    /// Whether "Keep History" of `days` can delete dictations that `current` keeps. Zero keeps everything.
    nonisolated static func deletesMore(_ days: Int, than current: Int) -> Bool { days > 0 && (current == 0 || days < current) }

    /// "Keep History": removes what is older than `days`. Zero keeps everything.
    func prune(keepingDays days: Int, now: Date = Date()) async {
        guard days > 0, let cutoff = Calendar.current.date(byAdding: .day, value: -days, to: now) else { return }
        let before = Int64(cutoff.timeIntervalSince1970 * 1000)
        do { try await Task.detached { [repository] in try repository.history.prune(beforeMs: before) }.value }
        catch { notice = phoneError(error) }
        await refresh()
    }
}

struct HistoryExport: Transferable {
    enum Format: String, CaseIterable {
        case txt, csv, json

        var title: String {
            switch self {
            case .txt: "Text"
            case .csv: "CSV"
            case .json: "JSON"
            }
        }

        var fileName: String { "Hushpen history.\(rawValue)" }
    }

    let history: History
    let format: Format

    /// Writes the file into `folder` and returns it.
    func write(to folder: URL = FileManager.default.temporaryDirectory) throws -> URL {
        let file = folder.appendingPathComponent(format.fileName)
        _ = try history.export(format: format.rawValue, path: file.path)
        return file
    }

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(exportedContentType: .data) { (export: HistoryExport) in SentTransferredFile(try export.write()) }
    }
}

extension HistoryEntry: Identifiable {
    var date: Date { Date(timeIntervalSince1970: Double(createdMs) / 1000) }
}
