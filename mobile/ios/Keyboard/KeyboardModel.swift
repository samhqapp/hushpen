import Observation
import SwiftUI
import UIKit

/// What the bar above the keys says about a dictation. `idle` shows the words and tools.
enum KeyboardPill: Equatable {
    case idle, starting, listening, transcribing, cleaning, inserted
    case pasteFailed(copied: Bool)
    case notice(String)
}

/// What stands under the bar.
enum KeyboardPanel { case keys, emoji, gifs, settings }

/// What the return key says and does, from the field's own wish.
struct ReturnKey: Equatable {
    var label = "return"
    var symbol = "return"
    /// Blue, because it sends or searches.
    var acts = false
    var enabled = true

    init() {}

    init(_ type: UIReturnKeyType) {
        switch type {
        case .go: (label, symbol, acts) = ("Go", "arrow.right", true)
        case .join: (label, symbol, acts) = ("Join", "arrow.right", true)
        case .search, .google, .yahoo: (label, symbol, acts) = ("Search", "magnifyingglass", true)
        case .send: (label, symbol, acts) = ("Send", "arrow.up", true)
        case .done: (label, symbol, acts) = ("Done", "checkmark", true)
        case .next: (label, symbol) = ("Next", "arrow.forward.to.line")
        case .continue: (label, symbol, acts) = ("Continue", "arrow.right", true)
        default: break
        }
    }
}

@Observable
@MainActor
final class KeyboardModel {
    var pill = KeyboardPill.idle {
        didSet { if pill != .idle, panel == .settings { panel = .keys } }
    }
    var url: URL?
    var fullAccess = true
    /// The speech model, as the app last said. Nothing means that the app never ran.
    var speech: SpeechStatus?

    var needsGlobe = false
    var metrics = KeyMetrics.of(width: 402, landscape: false, pad: false) {
        didSet { if metrics != oldValue { controller?.resize() } }
    }
    /// The notch of an iPhone on its side.
    var insets = UIEdgeInsets.zero
    var page = KeyPage.letters
    var field = KeyField.text
    var returnKey = ReturnKey()
    var shift = ShiftKey()
    /// A key held down must not go on typing under a panel.
    var panel = KeyboardPanel.keys {
        didSet { if panel != oldValue { keys.cancelAll() } }
    }
    /// The words of an emoji or GIF search. While it is not nil, the keys type here and not into the app.
    var query: String? {
        didSet { if (query == nil) != (oldValue == nil) { controller?.resize() } }
    }
    var words = WordSuggestions.none

    /// Dictate on the left, the tools on the right.
    var leftHanded = false
    var voicePicture = VoicePicture.liquid
    var haptics = HapticStrength.medium
    var cleanup = false
    var suggests = true
    var corrects = true
    static let languages = UITextChecker.availableLanguages.sorted()
    var language = UserDefaults.standard.string(forKey: "keyboardLanguage") ?? "en_US" {
        didSet {
            UserDefaults.standard.set(language, forKey: "keyboardLanguage")
            controller?.refreshWords()
        }
    }
    var gifsAllowed = false
    let clipboard = Clipboard()
    var canUndoEdit = false
    var canRedoEdit = false
    /// The field has selected text, so Clean up and Edit by voice show.
    var hasSelection = false
    /// The microphone level, 0...1, while the app listens.
    var level = 0.0
    /// When the take began; the strip counts from here.
    var listeningSince = Date()
    weak var controller: KeyboardController?
    let keys = KeyTracker()
    let emoji = EmojiModel()
    let gifs = GifModel(search: GifSearch(key: Bundle.main.object(forInfoDictionaryKey: "HushpenKlipyKey") as? String))

    /// A sign was typed since 123, so the next space goes back to the letters.
    private var signTyped = false

    init() {
        keys.onEvent = { [weak self] event in self?.handle(event) }
        keys.choices = { [weak self] key in
            guard let self, let character = key.character else { return [] }
            return KeyboardLayout.choices(for: character, upper: shift.isOn)
        }
        keys.shown = { [weak self] key in self?.shown(key) }
    }

    // MARK: Size

    /// The row of results over the keys while a search is typed.
    var resultsHeight: CGFloat {
        guard query != nil else { return 0 }
        return panel == .gifs ? 96 : 50
    }

    var height: CGFloat { metrics.height + resultsHeight }

    // MARK: Keys

    /// What a key shows and types with the shift of this moment.
    func text(of cap: KeyCap) -> String {
        guard let character = cap.key.character else { return "" }
        return KeyboardLayout.shown(character, upper: shift.isOn)
    }

    private func shown(_ key: KeyID) -> String? {
        guard key.character != nil else { return nil }
        return keys.caps.first { $0.key == key }.map(text) ?? key.character
    }

    private func handle(_ event: KeyEvent) {
        switch event {
        case let .down(key): keyFeedback(for: key)
        case .accents: controller?.tick()
        case let .trackpad(on): controller?.trackpad(on)
        case let .move(steps): if query == nil { controller?.moveCursor(steps) }
        case .deleteWord: if query == nil { controller?.deleteWord() } else { deleteFromQuery(word: true) }
        case let .text(text): type(text)
        case let .press(key): press(key)
        case .released(.shift): shift.follow(capital: false)
        case .released: if page != .letters { setPage(.letters) }
        }
    }

    func press(_ key: KeyID) {
        switch key {
        case .character: type(shown(key) ?? "")
        case .space: type(" ")
        case .enter:
            if query == nil { controller?.enter() } else { finishSearch() }
        case .backspace:
            if query == nil { controller?.backspace() } else { deleteFromQuery(word: false) }
        case .shift: shift.tap(at: ProcessInfo.processInfo.systemUptime)
        case .symbols: setPage(page == .letters ? .numbers : .letters)
        case .more: setPage(page == .more ? .numbers : .more)
        case .emoji: open(.emoji)
        case .globe: break
        }
    }

    func type(_ text: String) {
        if page != .letters, text != " " { signTyped = true }
        if query == nil { controller?.type(text) } else { query?.append(text) }
        // While shift is held down it stays on for every letter.
        if !keys.presses.values.contains(where: { $0.origin.key == .shift }) { shift.typed() }
        if page != .letters, TypingRules.returnsToLetters(typed: text, signTyped: signTyped),
           !keys.presses.values.contains(where: { $0.origin.key == .symbols }) { setPage(.letters) }
        if query == nil { controller?.followText() }
    }

    func setPage(_ next: KeyPage) {
        page = next
        signTyped = false
    }

    func keyFeedback() { controller?.keyFeedback() }

    func keyFeedback(for key: KeyID) { controller?.keyFeedback(HapticTap(key)) }

    /// The capital that the text asks for. A finger on shift knows better.
    func follow(capital: Bool) {
        guard !keys.presses.values.contains(where: { $0.origin.key == .shift }) else { return }
        shift.follow(capital: capital)
    }

    // MARK: Panels

    func open(_ next: KeyboardPanel) {
        query = nil
        panel = next
        if next == .emoji { emoji.open() }
        if next == .keys { controller?.followText() }
    }

    func startSearch() {
        shift.follow(capital: false)
        setPage(.letters)
        query = panel == .gifs ? gifs.words : ""
    }

    /// Puts the letters away. The GIFs that were found stay.
    func finishSearch() {
        if panel == .gifs, let query { gifs.show(query) }
        query = nil
    }

    private func deleteFromQuery(word: Bool) {
        guard let text = query else { return }
        query = String(text.dropLast(word ? TypingRules.wordLength(before: text) : 1))
    }

    // MARK: Settings

    func readSettings() {
        let previous = (suggests, corrects)
        leftHanded = KeyboardSetting.leftHanded
        voicePicture = KeyboardSetting.voicePicture(KeyboardSetting.defaults)
        haptics = KeyboardSetting.haptics
        cleanup = KeyboardSetting.cleanup
        suggests = KeyboardSetting.suggestions
        corrects = KeyboardSetting.correction
        gifsAllowed = KeyboardSetting.gifs
        gifs.setAllowed(gifsAllowed && fullAccess)
        if previous != (suggests, corrects) { controller?.refreshWords() }
    }

    /// Taps once, so the new strength is felt.
    func setHaptics(_ strength: HapticStrength) {
        KeyboardSetting.defaults?.set(strength.rawValue, forKey: KeyboardSetting.hapticsKey)
        readSettings()
        controller?.keyFeedback()
    }

    /// Saves one of the keyboard's own settings and uses it at once.
    func set(_ on: Bool, for key: String) {
        KeyboardSetting.defaults?.set(on, forKey: key)
        readSettings()
    }

    func pick(_ word: String) { controller?.pick(word) }
    func undo() { controller?.undo() }
    func cancel() { controller?.cancel() }
    func stop() { controller?.stop() }
    func explainAccess() { controller?.explainAccess() }
    func retry() { controller?.retry() }
    func startInPlace(orOpen open: @escaping (URL) -> Void) { controller?.startInPlace(orOpen: open) }
    func editByVoice(orOpen open: @escaping (URL) -> Void) { controller?.editByVoice(open: open) }
    func cleanSelection(orOpen open: @escaping (URL) -> Void) { controller?.cleanSelection(open: open) }
    func copy() { controller?.copyRescuedText() }
    func dismiss() { controller?.dismissFailure() }
    func undoEdit() { controller?.undoEdit() }
    func redoEdit() { controller?.redoEdit() }
}

/// The emoji panel. Its list is read once, when the panel opens for the first time.
@Observable
@MainActor
final class EmojiModel {
    private(set) var sections: [EmojiSection] = []
    private var used: [String] = UserDefaults.standard.stringArray(forKey: EmojiBook.recentKey) ?? []
    private(set) var tones: [String: String] = UserDefaults.standard.dictionary(forKey: "emojiTones") as? [String: String] ?? [:]
    @ObservationIgnored private var loading: Task<Void, Never>?
    @ObservationIgnored private var book: [EmojiSection] = []

    /// The recent ones are taken once, so nothing moves under the finger when one is used.
    func open() {
        guard book.isEmpty else { return arrange() }
        guard loading == nil else { return }
        loading = Task {
            book = await Task.detached(priority: .userInitiated) { EmojiBook.load() }.value
            loading = nil
            arrange()
        }
    }

    private func arrange() {
        let recent = used.isEmpty ? [] : [EmojiSection(title: "Frequently Used", emoji: used.map { Emoji(text: $0) })]
        sections = recent + book
    }

    func find(_ words: String) -> [Emoji] {
        words.trimmingCharacters(in: .whitespaces).isEmpty ? used.map { Emoji(text: $0) } : EmojiBook.search(book, words)
    }

    func shown(_ emoji: Emoji) -> String { tones[emoji.text] ?? emoji.text }

    func use(_ text: String) {
        used = EmojiBook.adding(text, to: used)
        UserDefaults.standard.set(used, forKey: EmojiBook.recentKey)
    }

    func setTone(_ text: String, of emoji: Emoji) {
        tones[emoji.text] = text
        UserDefaults.standard.set(tones, forKey: "emojiTones")
    }

    /// The list goes when the keyboard closes: iOS gives a keyboard little memory.
    func forget() {
        loading?.cancel()
        loading = nil
        book = []
        sections = []
    }
}

/// The GIF search while the keyboard is open.
@Observable
@MainActor
final class GifModel {
    private(set) var words = ""
    private(set) var gifs: [Gif] = []
    private(set) var loading = false
    private(set) var problem: String?
    /// The GIF that is on the clipboard now.
    private(set) var copied: String?
    @ObservationIgnored let search: GifSearch?
    @ObservationIgnored private var allowed = false
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var copyNotice: Task<Void, Never>?
    @ObservationIgnored private var page = 0
    @ObservationIgnored private var more = false
    @ObservationIgnored private let pictures = GifPictures()

    init(search: GifSearch?) {
        self.search = search
    }

    func setAllowed(_ value: Bool) {
        if allowed && !value { forget() }
        allowed = value
    }

    /// A search waits for a short pause in the typing.
    func show(_ words: String, after pause: Duration = .zero) {
        let words = words.trimmingCharacters(in: .whitespaces)
        guard allowed, words != self.words || (gifs.isEmpty && !loading) else { return }
        task?.cancel()
        self.words = words
        loading = true
        problem = nil
        task = Task {
            try? await Task.sleep(for: pause)
            guard !Task.isCancelled else { return }
            await load(1, before: [])
        }
    }

    func again() {
        problem = nil
        gifs.isEmpty ? show(words) : next()
    }

    /// The next page, when the last tiles come into view.
    func next() {
        guard allowed, more, !loading, problem == nil, page < 5 else { return }
        loading = true
        task = Task { await load(page + 1, before: gifs) }
    }

    private func load(_ number: Int, before: [Gif]) async {
        guard let search else { return }
        do {
            let answer = try await search.page(words, number)
            guard allowed, !Task.isCancelled else { return }
            let known = Set(before.map(\.id))
            gifs = before + answer.gifs.filter { !known.contains($0.id) }
            (page, more) = (number, answer.more)
        } catch {
            guard allowed, !Task.isCancelled, !(error is CancellationError), (error as? URLError)?.code != .cancelled else { return }
            if before.isEmpty { gifs = [] }
            problem = error.localizedDescription
        }
        loading = false
    }

    func preview(_ gif: Gif) async -> Data? {
        guard allowed, let search, let url = gif.preview else { return nil }
        return await pictures.preview(url) { try await search.picture(url, most: GifSearch.previewBytes) }
    }

    /// iOS lets a keyboard type text only, so the GIF goes on the clipboard and the user pastes it.
    func copy(_ gif: Gif) async {
        guard allowed, let search, let url = gif.file else { return }
        await pictures.copy {
            try await search.picture(url, most: GifSearch.fileBytes)
        } publish: { result in
            guard allowed else { return }
            switch result {
            case let .success(data):
                UIPasteboard.general.setData(data, forPasteboardType: "com.compuserve.gif")
                copied = gif.id
                copyNotice?.cancel()
                copyNotice = Task { [weak self] in
                    do { try await Task.sleep(for: .seconds(4)) } catch { return }
                    self?.copied = nil
                }
            case let .failure(error): problem = error.localizedDescription
            }
        }
    }

    /// KLIPY does not allow keeping its pictures, so all of them go when the keyboard closes.
    func forget() {
        allowed = false
        task?.cancel()
        copyNotice?.cancel()
        pictures.forget()
        (words, gifs, loading, problem, copied, page, more) = ("", [], false, nil, nil, 0, false)
    }
}
