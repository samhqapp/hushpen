import Foundation
import XCTest
@testable import Hushpen

/// The same rules as the tests of `gifs.rs`: what is asked, what is said about the person, and what is taken.
final class GifSearchTests: XCTestCase {
    private static let key = "test-key_1234"

    private final class Service: URLProtocol {
        nonisolated(unsafe) static var seen: [URLRequest] = []
        nonisolated(unsafe) static var answer: (Int, [String: String], Data) = (200, [:], Data())
        override class func canInit(with _: URLRequest) -> Bool { true }
        override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
        override func startLoading() {
            Self.seen.append(request)
            let (status, headers, body) = Self.answer
            client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: headers)!, cacheStoragePolicy: .notAllowed)
            if request.url?.lastPathComponent == "held" {
                // No EOF. Only the header or the extra byte can end this request.
                if !body.isEmpty {
                    client?.urlProtocol(self, didLoad: body.dropLast())
                    client?.urlProtocol(self, didLoad: body.suffix(1))
                }
                return
            }
            client?.urlProtocol(self, didLoad: body)
            client?.urlProtocolDidFinishLoading(self)
        }
        override func stopLoading() {}
    }

    override func setUp() { Service.seen = [] }

    private func search() throws -> GifSearch { try XCTUnwrap(GifSearch(key: Self.key, protocols: [Service.self])) }

    func testOversizeIsRejectedBeforeEOF() async throws {
        let file = try XCTUnwrap(URL(string: "https://static.klipy.com/held"))
        let most = GifSearch.previewBytes
        let service = try search()
        defer { service.close() }
        for announced in [true, false] {
            // Without a type, or with image/gif, iOS holds the header back until it has seen some of the body.
            Service.answer = announced
                ? (200, ["Content-Length": String(most + 1), "Content-Type": "image/webp"], Data())
                : (200, [:], Data(repeating: 1, count: most + 1))
            do {
                _ = try await service.picture(file, most: most)
                XCTFail("An oversized response must be cancelled without waiting for EOF")
            } catch { XCTAssertEqual(error as? GifError, .failed) }
        }
    }

    @MainActor
    func testOnlyNewestCopyPublishesAndForgetRejectsALatePreview() async throws {
        let pictures = GifPictures()
        let (starts, ready) = AsyncStream.makeStream(of: CheckedContinuation<Data, Never>.self)
        var pending = starts.makeAsyncIterator()
        var published: [Data] = []
        let first = Task {
            await pictures.copy {
                await withCheckedContinuation { ready.yield($0) }
            } publish: { _ in XCTFail("The older tap published") }
        }
        let old = await pending.next()
        await pictures.copy { Data([2]) } publish: { result in
            if let data = try? result.get() { published.append(data) }
        }
        old?.resume(returning: Data([1]))
        await first.value
        XCTAssertEqual(published, [Data([2])])

        let url = try XCTUnwrap(URL(string: "https://static.klipy.com/preview"))
        let late = Task {
            await pictures.preview(url) { await withCheckedContinuation { ready.yield($0) } }
        }
        let preview = await pending.next()
        pictures.forget()
        preview?.resume(returning: Data([3]))
        let forgotten = await late.value
        XCTAssertNil(forgotten)
        let fresh = await pictures.preview(url) { Data([4]) }
        XCTAssertEqual(fresh, Data([4]))
    }

    private func entry(_ name: String, _ size: Int) -> [String: Any] { ["url": "https://static.klipy.com/\(name)", "width": 220, "height": 110, "size": size] }

    private func body(webp: Int = 117_000, more: Bool = true) throws -> Data {
        let files: [String: Any] = [
            "sm": ["gif": entry("sm.gif", 200_000), "webp": entry("sm.webp", webp)],
            "xs": ["gif": entry("xs.gif", 60_000), "webp": entry("xs.webp", 35_000)],
        ]
        return try JSONSerialization.data(withJSONObject: ["result": true, "data": ["has_next": more, "data": [
            ["id": 7, "title": "A cat", "file": files], ["id": 5, "file": [String: Any]()],
        ]]])
    }

    func testWithoutAKeyThereIsNoSearch() {
        for key in [nil, "", "short", "${HUSHPEN_KLIPY_KEY}", "has space in it"] { XCTAssertNil(GifSearch(key: key)) }
    }

    func testASearchSendsTheWordsAndNothingAboutThePerson() async throws {
        Service.answer = (200, [:], try body())
        let page = try await search().page("  happy birthday & más ", 2)
        XCTAssertTrue(page.more)
        XCTAssertEqual(page.gifs.map(\.id), ["7"], "one without a file is left out")
        XCTAssertEqual(page.gifs[0].preview?.lastPathComponent, "sm.webp")
        XCTAssertEqual(page.gifs[0].file?.lastPathComponent, "sm.gif")
        XCTAssertEqual(page.gifs[0].ratio, 2)
        let request = try XCTUnwrap(Service.seen.first)
        let parts = try XCTUnwrap(URLComponents(url: try XCTUnwrap(request.url), resolvingAgainstBaseURL: false))
        XCTAssertEqual(parts.path, "/api/v1/\(Self.key)/gifs/search")
        XCTAssertEqual(parts.queryItems?.map(\.name), ["page", "per_page", "content_filter", "format_filter", "q"])
        XCTAssertEqual(parts.queryItems?.last?.value, "happy birthday & más")
        XCTAssertEqual(GifSearch.url(key: Self.key, words: " ", page: 1).path, "/api/v1/\(Self.key)/gifs/trending")
    }

    func testASlowPreviewGivesWayToTheSmallerOne() throws {
        XCTAssertEqual(try GifSearch.parse(try body(webp: 900_000)).gifs[0].preview?.lastPathComponent, "xs.webp")
    }

    func testAnswersThatAreNotPages() async throws {
        for (status, expected) in [(404, GifError.refused), (401, .refused), (500, .failed), (429, .busy(seconds: 90))] {
            Service.answer = (status, ["Retry-After": "90"], Data())
            do {
                _ = try await search().page("cat")
                XCTFail("\(status) is no page")
            } catch { XCTAssertEqual(error as? GifError, expected) }
        }
        XCTAssertThrowsError(try GifSearch.parse(Data(#"{"result":false}"#.utf8))) { XCTAssertEqual($0 as? GifError, .refused) }
        XCTAssertThrowsError(try GifSearch.parse(Data("oops".utf8))) { XCTAssertEqual($0 as? GifError, .failed) }
    }

    func testOnlyPicturesFromKlipyAreLoaded() async throws {
        let gif = Data("GIF89a....".utf8)
        Service.answer = (200, [:], gif)
        let file = try XCTUnwrap(URL(string: "https://static.klipy.com/a.gif"))
        let loaded = try await search().picture(file, most: 100)
        XCTAssertEqual(loaded, gif)
        for (url, most) in [("https://static.klipy.com/a.gif", 4), ("http://static.klipy.com/a.gif", 100), ("https://klipy.com.example.org/a.gif", 100)] {
            do {
                _ = try await search().picture(try XCTUnwrap(URL(string: url)), most: most)
                XCTFail(url)
            } catch { XCTAssertEqual(error as? GifError, .failed) }
        }
        Service.answer = (200, [:], Data("<html>".utf8))
        do {
            _ = try await search().picture(file, most: 100)
            XCTFail("a page is no picture")
        } catch { XCTAssertEqual(error as? GifError, .failed) }
    }
}
