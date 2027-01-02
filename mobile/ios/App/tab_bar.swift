import SwiftUI
import UIKit

extension View {
    /// A page without the tab bar. On the way back the bar fades in together with the swipe or the tap on Back.
    /// `toolbarVisibility` brings it back only when the page already stands still, about 0.2 seconds late on iOS 27.
    func hidesTabBar() -> some View { background(TabBarHider().frame(width: 0, height: 0).accessibilityHidden(true)) }
}

private struct TabBarHider: UIViewControllerRepresentable {
    final class Controller: UIViewController {
        /// Kept, because a page that is gone has no tab bar controller any more.
        private weak var tabs: UITabBarController?

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            tabs = tabBarController
            tabs?.setTabBarHidden(true, animated: animated)
        }

        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            // Only for the way to another page of the same stack. A sheet over this page changes nothing.
            guard let tabs, let move = transitionCoordinator, let next = move.viewController(forKey: .to),
                  next.navigationController != nil, next.navigationController === navigationController, !Self.hides(next) else { return }
            move.animate { _ in
                tabs.setTabBarHidden(false, animated: false)
            } completion: { move in
                // The swipe was let go, so this page stays.
                if move.isCancelled { tabs.setTabBarHidden(true, animated: false) }
            }
        }

        override func viewDidDisappear(_ animated: Bool) {
            super.viewDidDisappear(animated)
            // A link can change the tab without going back first.
            if let tabs, let shown = tabs.selectedViewController.flatMap(Self.top), !Self.hides(shown) { tabs.setTabBarHidden(false, animated: false) }
        }

        private static func hides(_ page: UIViewController) -> Bool { page is Controller || page.children.contains(where: hides) }

        /// The page in front in the stack of a tab.
        private static func top(_ tab: UIViewController) -> UIViewController? {
            if let stack = tab as? UINavigationController { return stack.topViewController }
            return tab.children.lazy.compactMap(top).first
        }
    }

    func makeUIViewController(context: Context) -> Controller { Controller() }
    func updateUIViewController(_ controller: Controller, context: Context) {}
}
