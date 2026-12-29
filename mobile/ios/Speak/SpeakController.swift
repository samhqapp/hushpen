import SwiftUI
import UIKit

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
        Task { model.speak(await SharedText.read(from: items)) }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        model.stop()
    }

    private func close() {
        model.stop()
        extensionContext?.completeRequest(returningItems: nil)
    }
}
