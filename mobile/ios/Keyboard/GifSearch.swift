import Foundation

struct Gif: Identifiable, Equatable, Sendable {
    let id: String
    let title: String
    let size: CGSize
    /// A moving WebP for the tile.
    let preview: URL?
    /// The GIF that is sent.
    let file: URL?

    /// A very tall or very wide one is cut in the grid, so its neighbors stay in view. It is sent whole.
    var ratio: CGFloat { min(max(size.width / max(size.height, 1), 0.8), 2.2) }
}

struct GifPage: Equatable, Sendable {
    var gifs: [Gif] = []
    var more = false
}

enum GifError: LocalizedError, Equatable {
    case unreachable, refused, failed
    case busy(seconds: Int)

    var errorDescription: String? {
        switch self {
        case .unreachable: "The GIF service did not answer. Check your connection."
        case .refused: "GIF search is not available right now."
        case .failed: "The GIFs did not load."
        case let .busy(seconds): "Too many searches. Try again in \(seconds < 90 ? "\(seconds) seconds" : "\((seconds + 59) / 60) minutes")."
        }
    }
}

/// GIF search at KLIPY (https://klipy.com), once the person turned it on. The same rules as `gifs.rs` in the core, which
/// a keyboard extension is too small to hold: KLIPY gets the words and the network address, no user id and no language.
/// Its pictures stay in memory and go with the keyboard.
struct GifSearch: Sendable {
    static let previewBytes = 600 * 1024
    static let fileBytes = 8 * 1024 * 1024
    private static let pageBytes = 1024 * 1024

    let key: String
    private let session: URLSession

    /// Nothing in a build without a KLIPY key: the keyboard then shows nothing of the search.
    init?(key: String?, protocols: [AnyClass]? = nil) {
        guard let key, (8...128).contains(key.utf8.count),
              key.utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) || $0 == 45 || $0 == 95 }) else { return nil }
        self.key = key
        let setup = URLSessionConfiguration.ephemeral
        setup.urlCache = nil
        setup.httpCookieStorage = nil
        setup.timeoutIntervalForRequest = 10
        // iOS would send the phone's languages by itself.
        setup.httpAdditionalHeaders = ["User-Agent": "Hushpen", "Accept-Language": "*"]
        if let protocols { setup.protocolClasses = protocols }
        session = URLSession(configuration: setup)
    }

    static func url(key: String, words: String, page: Int) -> URL {
        let words = words.trimmingCharacters(in: .whitespacesAndNewlines)
        var parts = URLComponents(string: "https://api.klipy.com/api/v1/\(key)/gifs/\(words.isEmpty ? "trending" : "search")")!
        parts.queryItems = [
            URLQueryItem(name: "page", value: String(page)), URLQueryItem(name: "per_page", value: "24"),
            URLQueryItem(name: "content_filter", value: "high"), URLQueryItem(name: "format_filter", value: "webp,gif"),
        ] + (words.isEmpty ? [] : [URLQueryItem(name: "q", value: words)])
        return parts.url!
    }

    /// The first page is 1. Without words it brings what is popular now.
    func page(_ words: String, _ page: Int = 1) async throws -> GifPage {
        try Self.parse(try await load(Self.url(key: key, words: words, page: page), most: Self.pageBytes))
    }

    /// The bytes of a tile or of the GIF to send.
    func picture(_ url: URL, most: Int) async throws -> Data {
        do {
            let data = try await load(url, most: most)
            guard Self.isPicture(data) else { throw GifError.failed }
            return data
        } catch GifError.refused {
            // A file that is gone says nothing about the key.
            throw GifError.failed
        }
    }

    func close() { session.invalidateAndCancel() }

    private func load(_ url: URL, most: Int) async throws -> Data {
        guard Self.allowed(url) else { throw GifError.failed }
        do {
            let (bytes, response) = try await session.bytes(from: url, delegate: SameService())
            let task = bytes.task
            defer { task.cancel() }
            guard let http = response as? HTTPURLResponse, response.expectedContentLength <= Int64(most) else {
                throw GifError.failed
            }
            switch http.statusCode {
            case 200..<300: break
            // The key is part of the address, so KLIPY answers 404 to a wrong one.
            case 401, 403, 404: throw GifError.refused
            case 429: throw GifError.busy(seconds: min(max(http.value(forHTTPHeaderField: "Retry-After").flatMap(Int.init) ?? 60, 1), 3600))
            default: throw GifError.failed
            }
            return try await withTaskCancellationHandler {
                var data = Data()
                for try await byte in bytes {
                    guard data.count < most else { throw GifError.failed }
                    data.append(byte)
                }
                try Task.checkCancellation()
                return data
            } onCancel: { task.cancel() }
        } catch let error as URLError where error.code != .cancelled {
            throw GifError.unreachable
        }
    }

    static func allowed(_ url: URL) -> Bool {
        guard url.scheme == "https", let host = url.host()?.lowercased() else { return false }
        return host == "klipy.com" || host.hasSuffix(".klipy.com")
    }

    /// A redirect may not lead to another service.
    private final class SameService: NSObject, URLSessionTaskDelegate {
        func urlSession(_: URLSession, task: URLSessionTask, willPerformHTTPRedirection _: HTTPURLResponse, newRequest request: URLRequest) async -> URLRequest? {
            request.url.map(GifSearch.allowed) == true ? request : nil
        }
    }

    // MARK: Answers

    static func parse(_ body: Data) throws -> GifPage {
        guard let root = try? JSONSerialization.jsonObject(with: body) as? [String: Any] else { throw GifError.failed }
        if root["result"] as? Bool == false { throw GifError.refused }
        guard let data = root["data"] as? [String: Any], let items = data["data"] as? [[String: Any]] else { throw GifError.failed }
        return GifPage(gifs: items.compactMap(gif), more: data["has_next"] as? Bool ?? false)
    }

    private static func gif(_ item: [String: Any]) -> Gif? {
        guard let files = item["file"] as? [String: [String: Any]], let id = item["id"] else { return nil }
        func entry(_ size: String, _ format: String) -> [String: Any]? { files[size]?[format] as? [String: Any] }
        func number(_ entry: [String: Any], _ name: String) -> Int { entry[name] as? Int ?? 0 }
        func link(_ entry: [String: Any]?) -> URL? { (entry?["url"] as? String).flatMap(URL.init(string:)).flatMap { allowed($0) ? $0 : nil } }
        let shape = ["sm", "xs", "md", "hd"].flatMap { [entry($0, "webp"), entry($0, "gif")] }.compactMap { $0 }
            .map { CGSize(width: number($0, "width"), height: number($0, "height")) }.first { $0.width > 0 && $0.height > 0 }
        let preview = ["sm", "xs"].compactMap { entry($0, "webp") }.first { number($0, "size") <= previewBytes }
        let file = link(entry("sm", "gif")) ?? link(entry("xs", "gif"))
        guard file != nil else { return nil }
        return Gif(
            id: "\(id)", title: String((item["title"] as? String ?? "").prefix(120)), size: shape ?? CGSize(width: 1, height: 1),
            preview: link(preview) ?? file, file: file
        )
    }

    static func isPicture(_ data: Data) -> Bool {
        data.starts(with: Array("GIF8".utf8)) || (data.starts(with: Array("RIFF".utf8)) && data.dropFirst(8).starts(with: Array("WEBP".utf8)))
    }
}

/// Own the in-flight pictures as well as the cache. A cancelled request can still return bytes.
@MainActor
final class GifPictures {
    private let cache = NSCache<NSURL, NSData>()
    private var previews: [UUID: Task<Data, Error>] = [:]
    private var generation = UUID()
    private var copyTask: Task<Data, Error>?
    private var copyID: UUID?

    init() { cache.totalCostLimit = 6 * 1024 * 1024 }

    func preview(_ url: URL, load: @escaping @MainActor () async throws -> Data) async -> Data? {
        let lifetime = generation
        while previews.count >= 4, let active = previews.values.first {
            _ = await active.result
            guard !Task.isCancelled, lifetime == generation else { return nil }
        }
        guard !Task.isCancelled else { return nil }
        if let kept = cache.object(forKey: url as NSURL) { return kept as Data }
        let id = UUID()
        let task = Task {
            defer { previews[id] = nil }
            try Task.checkCancellation()
            return try await load()
        }
        previews[id] = task
        let data = await withTaskCancellationHandler {
            try? await task.value
        } onCancel: { task.cancel() }
        guard let data, !Task.isCancelled, lifetime == generation else { return nil }
        cache.setObject(data as NSData, forKey: url as NSURL, cost: data.count)
        return data
    }

    func copy(load: @escaping @MainActor () async throws -> Data, publish: (Result<Data, Error>) -> Void) async {
        guard !Task.isCancelled else { return }
        copyTask?.cancel()
        let id = UUID()
        copyID = id
        let task = Task { try Task.checkCancellation(); return try await load() }
        copyTask = task
        let result = await withTaskCancellationHandler {
            await task.result
        } onCancel: { task.cancel() }
        guard copyID == id else { return }
        copyTask = nil
        copyID = nil
        if !Task.isCancelled { publish(result) }
    }

    func forget() {
        generation = UUID()
        copyID = nil
        copyTask?.cancel()
        copyTask = nil
        for task in previews.values { task.cancel() }
        previews.removeAll()
        cache.removeAllObjects()
    }
}
