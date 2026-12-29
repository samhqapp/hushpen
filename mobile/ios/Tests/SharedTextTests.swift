import UIKit
import UniformTypeIdentifiers
import XCTest

/// What "Speak with Hushpen" reads out of the things that apps share.
@MainActor
final class SharedTextTests: XCTestCase {
    private let words = "The lemon trees stand beside the old station."

    private func item(_ provider: NSItemProvider) -> NSExtensionItem {
        let item = NSExtensionItem()
        item.attachments = [provider]
        return item
    }

    func testReadsAString() async {
        let text = await SharedText.read(from: [item(NSItemProvider(object: words as NSString))])
        XCTAssertEqual(text, words)
    }

    func testReadsStyledText() async throws {
        let styled = NSAttributedString(string: words, attributes: [.font: UIFont.boldSystemFont(ofSize: 20)])
        let object = await SharedText.read(from: [item(NSItemProvider(object: styled))])
        XCTAssertEqual(object, words)
        // As an object under the type of plain text, which gives no plain data.
        let coded = await SharedText.read(from: [item(NSItemProvider(item: styled, typeIdentifier: UTType.plainText.identifier))])
        XCTAssertEqual(coded, words)
        let rtf = try styled.data(from: NSRange(location: 0, length: styled.length), documentAttributes: [.documentType: NSAttributedString.DocumentType.rtf])
        let data = await SharedText.read(from: [item(NSItemProvider(item: rtf as NSData, typeIdentifier: UTType.rtf.identifier))])
        XCTAssertEqual(data, words)
    }

    func testReadsATextFile() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("shared-\(UUID().uuidString).txt")
        try words.write(to: file, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: file) }
        let provider = try XCTUnwrap(NSItemProvider(contentsOf: file))
        let text = await SharedText.read(from: [item(provider)])
        XCTAssertEqual(text, words)
    }

    func testReadsTheTextOfTheItemWhenNothingIsAttached() async {
        let shared = NSExtensionItem()
        shared.attributedContentText = NSAttributedString(string: words)
        let text = await SharedText.read(from: [shared])
        XCTAssertEqual(text, words)
        let nothing = await SharedText.read(from: [NSExtensionItem()])
        XCTAssertEqual(nothing, "")
    }
}
