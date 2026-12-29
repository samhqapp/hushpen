import UIKit
import UniformTypeIdentifiers

/// The text in what an app shares. Apps hand it over as a string, as styled text or as a file. For the selection of a text
/// view, iOS 27 says plain text, but its data is an archived string, so only `loadItem` gives the words.
@MainActor
enum SharedText {
    static func read(from items: [NSExtensionItem]) async -> String {
        for provider in items.flatMap({ $0.attachments ?? [] }) {
            if let text = await read(from: provider) { return text }
        }
        return items.lazy.compactMap { $0.attributedContentText?.string }.first { !blank($0) } ?? ""
    }

    static func read(from provider: NSItemProvider) async -> String? {
        for type in provider.registeredTypeIdentifiers where UTType(type)?.conforms(to: .text) == true {
            let text: String? = await withCheckedContinuation { done in
                provider.loadItem(forTypeIdentifier: type) { @Sendable item, _ in done.resume(returning: string(of: item, type: type)) }
            }
            if let text, !blank(text) { return text }
        }
        if provider.canLoadObject(ofClass: NSAttributedString.self) {
            let text: String? = await withCheckedContinuation { done in
                _ = provider.loadObject(ofClass: NSAttributedString.self) { @Sendable item, _ in done.resume(returning: (item as? NSAttributedString)?.string) }
            }
            if let text, !blank(text) { return text }
        }
        return nil
    }

    nonisolated private static func string(of item: (any NSSecureCoding)?, type: String) -> String? {
        switch item {
        case let text as String: text
        case let text as NSAttributedString: text.string
        case let data as Data: string(of: data, type: type)
        case let file as URL where file.isFileURL: (try? Data(contentsOf: file)).flatMap { string(of: $0, type: type) }
        default: nil
        }
    }

    nonisolated private static func string(of data: Data, type: String) -> String? {
        // Marks of a page or of styles are nothing to read aloud. A page also comes as plain text.
        if UTType(type)?.conforms(to: .rtf) == true {
            return try? NSAttributedString(data: data, options: [.documentType: NSAttributedString.DocumentType.rtf], documentAttributes: nil).string
        }
        guard UTType(type)?.conforms(to: .html) != true else { return nil }
        return String(data: data, encoding: .utf8) ?? String(data: data, encoding: .utf16)
    }

    nonisolated private static func blank(_ text: String) -> Bool { text.allSatisfy(\.isWhitespace) }
}
