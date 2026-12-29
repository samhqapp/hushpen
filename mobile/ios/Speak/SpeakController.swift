import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// "Speak with Hushpen" in the Share sheet: reads the shared text aloud over the app it came from.
final class SpeakController: UIViewController {
    private let model = SpeakModel()

    override func viewDidLoad() {
        super.viewDidLoad()
        let page = UIHostingController(rootView: SpeakScreen(model: model) { [weak self] in self?.close() })
        addChild(page)
        page.view.frame = view.bounds
        page.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(page.view)
        page.didMove(toParent: self)
        let items = extensionContext?.inputItems.compactMap { $0 as? NSExtensionItem } ?? []
        Task { model.speak(await Self.text(in: items)) }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        model.stop()
    }

    private func close() {
        model.stop()
        extensionContext?.completeRequest(returningItems: nil)
    }

    private static func text(in items: [NSExtensionItem]) async -> String {
        for provider in items.flatMap({ $0.attachments ?? [] }) where provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
            let text: String? = await withCheckedContinuation { done in
                // Also reads a shared text file.
                _ = provider.loadDataRepresentation(for: .plainText) { data, _ in done.resume(returning: data.flatMap { String(data: $0, encoding: .utf8) }) }
            }
            if let text, !text.isEmpty { return text }
        }
        return items.lazy.compactMap { $0.attributedContentText?.string }.first ?? ""
    }
}
