import UIKit

/// Tells whether there is text to paste, and reads it only after a tap.
///
/// Apple's own paste button would never make iOS ask, but it always has a fill: without one iOS draws a black box
/// (seen on iOS 27.3). So Paste is a plain icon like its neighbors, and iOS asks until the person allows it for good.
@MainActor @Observable
final class Clipboard {
    private(set) var hasText = false
    @ObservationIgnored private var seen = 0
    @ObservationIgnored private var opening: Task<Void, Never>?
    @ObservationIgnored private var changes: Task<Void, Never>?

    /// iOS keeps the clipboard from a keyboard that is only just opening: it looks empty, with a count of 0. So this
    /// looks again until iOS shows it. Neither the count nor the kind of the content makes iOS ask.
    func watch() {
        stop()
        opening = Task { [weak self] in
            for _ in 0..<120 {
                guard let self else { return }
                if look() { return }
                do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
            }
        }
        changes = Task { [weak self] in
            for await _ in NotificationCenter.default.notifications(named: UIPasteboard.changedNotification).map({ _ in () }) { self?.look() }
        }
    }

    func stop() {
        opening?.cancel()
        changes?.cancel()
    }

    /// False while iOS keeps the clipboard back. What was known before stays then.
    @discardableResult
    func look() -> Bool {
        let board = UIPasteboard.general, count = board.changeCount
        // A copy from another device can get its text later, without a new count.
        guard count != 0 else { return false }
        guard count != seen || !hasText else { return true }
        seen = count
        let now = board.hasStrings
        if hasText != now { hasText = now }
        return true
    }

    /// Nil when iOS or the person says no. It does not block the keys while iOS asks.
    func read() async -> String? {
        guard let provider = UIPasteboard.general.itemProviders.first(where: { $0.canLoadObject(ofClass: NSString.self) }) else { return nil }
        return await withCheckedContinuation { done in
            _ = provider.loadObject(ofClass: String.self) { text, _ in done.resume(returning: text) }
        }
    }
}
