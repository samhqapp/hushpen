import SwiftUI
import UIKit

final class KeyboardController: UIInputViewController {
    private let model = KeyboardModel()
    private var store: FlowSessionStore?
    private var observation: FlowSessionObservation?
    private var levelObservation: FlowLevel.Observer?
    private var history = EditHistory()
    private var visible = false
    private var hostActive = true
    private var signs = StripSigns()
    private var underStrip = false
    /// The user has gone to another keyboard, so ours comes back in an app that has loaded that one.
    private static let switchedKey = "switchedAway"
    private var delivering = false
    private var insertion: (document: UUID?, text: String, context: String, replaced: String)?
    private var rescued: String?
    private var expiry: Task<Void, Never>?
    /// The reason the last dictation failed, while its notice shows.
    private var failure: String?
    private var heartbeat: KeyboardHeartbeat?
    /// Counts the host's text and cursor notices, so a cursor move shows whether the host answered.
    private var contextEvents = 0
    private var height: NSLayoutConstraint?
    /// The size of the window that iOS keeps until the screen has turned.
    private var turning: CGSize?
    /// The keyboard's ground below that window, where iOS would show black.
    private let ground = UIView()
    private let dictionary = SystemWords()
    private var suggesting: Task<Void, Never>?
    /// The text before the cursor that shift and the words were last set for.
    private var followed: String?
    private var keyboardType: UIKeyboardType?
    private var fieldText = FieldText()
    /// When the space bar was last typed: a second one soon after makes a period.
    private var spacedAt: TimeInterval = 0
    private var refreshing: Task<Void, Never>?
    private let watching = RecordingWatch()
    /// The last sign of the app during a dictation.
    private var heardAt: TimeInterval = 0
    private var touchedAt: TimeInterval = 0
    /// The last word was picked in the bar and brought its own space.
    private var ownSpace = false
    /// The last correction. Delete right after it brings the typed word back.
    private var corrected: (typed: String, fixed: String)?
    /// Words that the user took back once stay as they are typed.
    private var kept: Set<String> = []

    /// The input view must adopt `UIInputViewAudioFeedback` for `playInputClick()` to sound.
    override func loadView() {
        inputView = ClickingInputView(frame: .zero, inputViewStyle: .keyboard)
    }

    private let motor = KeyHaptics()

    /// The accents opened, or the space bar became a trackpad.
    func tick() {
        motor.play(.tick, model.haptics)
    }

    /// The motor goes before the click, so it is felt as the finger lands. The click honors the user's Keyboard Clicks
    /// setting.
    func keyFeedback(_ tap: HapticTap = .character) {
        motor.play(tap, model.haptics)
        UIDevice.current.playInputClick()
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        model.controller = self
        shareStatus()
        NotificationCenter.default.addObserver(self, selector: #selector(pauseHost), name: .NSExtensionHostWillResignActive, object: extensionContext)
        NotificationCenter.default.addObserver(self, selector: #selector(pauseHost), name: .NSExtensionHostDidEnterBackground, object: extensionContext)
        NotificationCenter.default.addObserver(self, selector: #selector(resumeHost), name: .NSExtensionHostDidBecomeActive, object: extensionContext)
        let host = UIHostingController(rootView: KeyboardView(model: model))
        host.view.backgroundColor = .clear
        host.safeAreaRegions = []
        addChild(host)
        host.view.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(host.view)
        let height = view.heightAnchor.constraint(equalToConstant: model.height)
        height.priority = UILayoutPriority(999)
        self.height = height
        NSLayoutConstraint.activate([
            height,
            host.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            host.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            host.view.topAnchor.constraint(equalTo: view.topAnchor),
            host.view.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
        host.didMove(toParent: self)
        dictionary.readReplacements(from: self)
        dictionary.language = model.language
    }

    /// iOS keeps the old height of an open keyboard until the view around it lays out again.
    func resize() {
        height?.constant = model.height
        view.setNeedsUpdateConstraints()
        view.superview?.setNeedsLayout()
    }

    /// iPadOS can give the keyboard the width of an iPhone at any time, so the room decides, never the device.
    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        if turning != nil, view.superview?.bounds.size != turning { fillWindow() }
        guard view.bounds.width > 0 else { return }
        let screen = view.window?.windowScene?.screen.bounds.size ?? .zero
        let pad = traitCollection.userInterfaceIdiom == .pad
        var metrics = KeyMetrics.of(width: view.bounds.width, landscape: screen.width > screen.height, pad: pad)
        // Until iOS has a height for a new keyboard, its window is as high as the screen.
        if signs.openedAt == nil, let opened = view.superview?.bounds.height, opened < screen.height * 0.8 {
            signs.opened(at: opened, switched: UserDefaults.standard.bool(forKey: Self.switchedKey))
            UserDefaults.standard.removeObject(forKey: Self.switchedKey)
            underStrip = !pad && metrics.hasStrip(openedAt: opened, loaded: signs.loaded)
        }
        metrics.underStrip = underStrip
        model.metrics = metrics
        model.insets = view.safeAreaInsets
    }

    /// The width of the keyboard after the last turn to the side. iPhones differ in it, and iOS tells it only after the turn.
    private static let widthKey = "sidewaysWidth"

    /// iOS gives the window its new height only after the screen has turned, so the keys would jump then. They take
    /// their last places as the turn begins.
    override func viewWillTransition(to size: CGSize, with coordinator: any UIViewControllerTransitionCoordinator) {
        super.viewWillTransition(to: size, with: coordinator)
        coordinator.animate(alongsideTransition: { [weak self] _ in
            guard let self, let window = view.superview?.bounds.size, let screen = view.window?.windowScene?.screen.bounds.size else { return }
            // Beside the notch iOS can first leave only 45 pt free on each side. Most iPhones end up with 75, the largest with 117.
            let known = UserDefaults.standard.double(forKey: Self.widthKey)
            let width = window.width < screen.width ? min(window.width, known > 0 ? known : screen.width - 150) : window.width
            turning = window
            UIView.performWithoutAnimation {
                self.view.frame = CGRect(x: 0, y: 0, width: width, height: self.model.height)
                self.ground.backgroundColor = UIColor(Palette.ground)
                // While it turns, the window is still up to 117 pt away from the screen's edges.
                self.ground.frame = CGRect(x: -120, y: window.height, width: width + 240, height: max(0, self.model.height - window.height))
                self.view.insertSubview(self.ground, at: 0)
                self.view.layoutIfNeeded()
            }
        }, completion: { [weak self] _ in
            let window = self?.turning
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) {
                guard let self else { return }
                if window != nil, self.turning == window { self.fillWindow() }
                guard let screen = self.view.window?.windowScene?.screen.bounds.size, screen.width > screen.height else { return }
                UserDefaults.standard.set(Double(self.view.bounds.width), forKey: Self.widthKey)
            }
        })
    }

    /// The turn is over.
    private func fillWindow() {
        turning = nil
        ground.removeFromSuperview()
        if let window = view.superview?.bounds { view.frame = window }
    }

    /// iOS keeps the input view of a closed keyboard in memory for good, so it must not hold the keys: 2 to 3 MB each time.
    isolated deinit { viewIfLoaded?.subviews.forEach { $0.removeFromSuperview() } }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        visible = true
        // A keyboard shows only in an app that is in front, also when iOS did not say that it came back.
        hostActive = true
        model.needsGlobe = needsInputModeSwitchKey
        startRefreshing()
        heardText()
        readField()
        followText()
    }

    private func startRefreshing() {
        guard hostActive, visible else { return }
        do {
            if observation == nil {
                observation = try FlowSessionObservation { [weak self] in
                    Task { @MainActor in self?.refresh() }
                }
            }
            if levelObservation == nil {
                levelObservation = try FlowLevel.Observer { [weak self] level in
                    MainActor.assumeIsolated {
                        self?.model.level = level
                        self?.heardAt = ProcessInfo.processInfo.systemUptime
                    }
                }
            }
        } catch { model.pill = .notice(error.localizedDescription) }
        refresh()
    }

    @objc private func pauseHost() {
        hostActive = false
        watching.cancel()
        model.keys.cancelAll()
        if model.pill == .listening || model.pill == .transcribing { model.pill = .idle }
        observation = nil
        levelObservation = nil
    }

    @objc private func resumeHost() {
        signs.appCameToFront(paused: !hostActive)
        if !underStrip, let openedAt = signs.openedAt, model.metrics.hasStrip(openedAt: openedAt, loaded: signs.loaded) {
            underStrip = true
            view.setNeedsLayout()
        }
        hostActive = true
        if viewIfLoaded?.window != nil { startRefreshing() }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        // The strip's mic hint is our dictation control, so iOS must not draw its own below the keyboard. The flag
        // only reaches the system once the keyboard is attached to the field, so viewDidLoad is too early.
        hasDictationKey = true
        // iOS holds back touches near the edges of the screen for its own swipes, so Q, A and P would come late.
        view.window?.gestureRecognizers?.forEach { $0.delaysTouchesBegan = false }
        // UIKit promises the window here, not in viewWillAppear.
        refresh()
        if model.haptics != .off { motor.start() }
        touch()
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        visible = false
        // A field that is closed has no document any more. One that goes on with another keyboard has.
        if hostActive, document != nil { UserDefaults.standard.set(true, forKey: Self.switchedKey) }
        motor.stop()
        model.keys.cancelAll()
        model.open(.keys)
        model.emoji.forget()
        model.gifs.forget()
        suggesting?.cancel()
        refreshing?.cancel()
        watching.cancel()
        observation = nil
        levelObservation = nil
        history.clear()
        publishHistory()
    }

    override func textDidChange(_ textInput: (any UITextInput)?) {
        super.textDidChange(textInput)
        guard model.keys.trackpad == nil else { return }
        model.hasSelection = textDocumentProxy.selectedText?.isEmpty == false
        contextEvents += 1
        dropStaleHistory()
        refreshSoon()
        heardText()
        readField()
        followText()
    }

    override func selectionDidChange(_ textInput: (any UITextInput)?) {
        super.selectionDidChange(textInput)
        guard model.keys.trackpad == nil else { return }
        model.hasSelection = textDocumentProxy.selectedText?.isEmpty == false
        contextEvents += 1
        dropStaleHistory()
        refreshSoon()
        followText()
    }

    private var proxyContext: InsertionCheck.Context {
        InsertionCheck.Context(
            before: textDocumentProxy.documentContextBeforeInput,
            after: textDocumentProxy.documentContextAfterInput,
            selected: textDocumentProxy.selectedText
        )
    }

    private var context: String {
        FlowSessionStore.context(
            before: textDocumentProxy.documentContextBeforeInput,
            after: textDocumentProxy.documentContextAfterInput,
            selection: textDocumentProxy.selectedText
        )
    }

    private var document: UUID? {
        // UIKit can return nil for this required property while input fields change.
        (textDocumentProxy as? NSObject)?.value(forKey: "documentIdentifier") as? UUID
    }

    /// Reading the session and the settings takes files, and the host reports every key two or three times. It waits
    /// for a pause in the typing, so the keys never wait for it.
    private func refreshSoon() {
        refreshing?.cancel()
        refreshing = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            self?.refresh()
        }
    }

    /// The keyboard is in use, so the app keeps its microphone ready.
    private func touch() {
        let now = ProcessInfo.processInfo.systemUptime
        guard now - touchedAt > FlowTouch.pause, model.speech?.startsInPlace() == true else { return }
        touchedAt = now
        FlowTouch.post()
    }

    /// While a dictation runs, looks once a second: a notice can get lost, and iOS does not tell a keyboard that the
    /// app is gone.
    private func watch(_ id: UUID) {
        guard watching.id != id else { return }
        heardAt = ProcessInfo.processInfo.systemUptime
        watching.start(id) { [weak self] in
            guard let self, hostActive, visible, viewIfLoaded?.window != nil else { return }
            refresh()
            guard !Task.isCancelled, watching.id == id, hasFullAccess,
                  model.pill == .listening || model.pill == .transcribing else { return }
            if ProcessInfo.processInfo.systemUptime - heardAt > Self.silence { appIsGone(id) }
        }
    }

    /// The app sends a sign at least once a second. After this long without one it is gone.
    private static let silence: TimeInterval = 8

    private func appIsGone(_ id: UUID) {
        guard let next = try? store?.expireRecording(id: id) else { return }
        watching.cancel()
        forgetMicrophone()
        model.url = next.url
        showFailure("Hushpen was closed. Tap the microphone to start again.")
    }

    /// The app does not hold the microphone any more, so the next tap opens it.
    private func forgetMicrophone() {
        guard var speech = SpeechStatus.read() else { return }
        speech.readyUntil = nil
        speech.model = .idle
        speech.write()
        model.speech = speech
    }

    private func refresh() {
        // iOS does not tell a keyboard that its app died. Without a window it leaves the text to the next keyboard.
        guard hostActive, visible, viewIfLoaded?.window != nil else { return }
        shareStatus()
        model.fullAccess = hasFullAccess
        model.readSettings()
        var speech = SpeechStatus.read()
        if speech?.model == .ready, speech?.loaded() != true { speech?.model = .idle }
        if model.speech != speech { model.speech = speech }
        guard hasFullAccess else {
            watching.cancel()
            model.url = nil
            model.pill = .idle
            return
        }
        do {
            if store == nil { store = try FlowSessionStore() }
            guard let store else { return }
            var damaged = false
            var current: FlowSession?
            do { current = try store.current() } catch FlowSessionError.damaged { damaged = true }
            if current?.state != .recording { watching.cancel() }
            var expected = current
            if let current {
                switch current.state {
                case .recording:
                    rescued = nil
                    model.url = nil
                    if model.listeningSince != current.createdAt { model.listeningSince = current.createdAt }
                    model.pill = current.command == .stop ? .transcribing : .listening
                    watch(current.id)
                    return
                case .pending:
                    // An edit that never started must not take over the next dictation.
                    if let selection = current.selection, model.pill != .starting, textDocumentProxy.selectedText != selection {
                        guard let next = try store.begin(replacing: current) else { return refreshSoon() }
                        model.url = next.url
                        settle()
                        return
                    }
                    model.url = current.url
                    // The app was asked to start and has not answered yet.
                    if current.command != .record || model.pill != .starting { settle() }
                    return
                case .completed:
                    guard let text = try store.consume(id: current.id) else { return refreshSoon() }
                    deliver(text, replacing: current.selection)
                    expected?.state = .consumed
                    expected?.text = nil
                case .failed:
                    // The next session replaces the failed one, so the reason shows once.
                    guard let next = try store.begin(replacing: current) else { return refreshSoon() }
                    model.url = next.url
                    showFailure(current.message ?? "Dictation failed. Try again.")
                    return
                case .cancelled, .consumed:
                    break
                }
            }
            guard let next = try store.begin(replacing: expected) else { return refreshSoon() }
            model.url = next.url
            settle()
            if damaged { showFailure("The last dictation could not be read. Try again.") }
        } catch {
            model.url = nil
            model.pill = .notice(error.localizedDescription)
        }
    }

    /// iOS lets a keyboard reach its app only with Full Access.
    func explainAccess() { showFailure("To dictate: \(KeyboardSetting.accessPath).", for: 12) }

    /// A tap on the microphone while no session could be made.
    func retry() {
        refresh()
        if model.url == nil, model.pill == .idle { showFailure("The keyboard could not reach Hushpen. Close the keyboard and open it again.") }
    }

    /// Shows why a dictation made no text. The notice has no button, so it leaves by itself.
    private func showFailure(_ message: String, for seconds: Double = 6) {
        failure = message
        model.pill = .notice(message)
        expiry?.cancel()
        expiry = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled, let self, self.failure == message else { return }
            self.failure = nil
            if self.model.pill == .notice(message) { self.model.pill = .idle }
        }
    }

    /// Drops a pill that no longer matches the session. A failure stays until it is dismissed.
    private func settle() {
        switch model.pill {
        case .notice(let text) where text == failure: break
        case .starting, .listening, .notice: model.pill = .idle
        case .transcribing where !delivering: model.pill = .idle
        case .inserted where !undoAvailable: model.pill = .idle
        default: break
        }
    }

    private func shareStatus() {
        let value = KeyboardHeartbeat(seenAt: Date(), hasFullAccess: hasFullAccess)
        if let heartbeat, heartbeat.hasFullAccess == value.hasFullAccess,
           value.seenAt.timeIntervalSince(heartbeat.seenAt) < 5 { return }
        do {
            try value.write(root: KeyboardStatus.groupRoot)
            heartbeat = value
        } catch {
            // iOS denies shared-container writes while Full Access is off.
            if hasFullAccess { model.pill = .notice("The keyboard could not save its state. Close the keyboard and open it again.") }
        }
    }

    /// Inserts finished text at the cursor the field has now. The session is consumed first so a
    /// second refresh cannot insert it again.
    private func deliver(_ text: String, replacing selection: String?) {
        let proxy = textDocumentProxy
        // An edit goes over the text it was made from, or it is only copied.
        if let selection, proxy.selectedText != selection {
            rescued = text
            model.pill = .pasteFailed(copied: copyToPasteboard(text))
            return
        }
        let check = InsertionCheck(start: proxyContext)
        let replaced = proxy.selectedText ?? ""
        delivering = true
        model.pill = .transcribing
        proxy.insertText(text)
        Task { [weak self] in await self?.confirm(text, check: check, replaced: replaced) }
    }

    private func confirm(_ text: String, check: InsertionCheck, replaced: String) async {
        let landed = await didLand(check)
        delivering = false
        guard landed else {
            rescued = text
            model.pill = .pasteFailed(copied: copyToPasteboard(text))
            return
        }
        insertion = (document, text, context, replaced)
        record(added: text, removed: replaced, joining: false)
        model.pill = .inserted
        expiry?.cancel()
        expiry = Task { [weak self] in
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled, let self, self.model.pill == .inserted else { return }
            self.model.pill = .idle
            self.insertion = nil
        }
    }

    /// A host can report the new text late or not at all, so a miss is final only after a slow host
    /// had three seconds and a fresh reading still shows the old text.
    private func didLand(_ check: InsertionCheck) async -> Bool {
        if await changes(check, within: .seconds(1)) { return true }
        await refreshReading()
        return await changes(check, within: .seconds(2))
    }

    private func changes(_ check: InsertionCheck, within limit: Duration) async -> Bool {
        let end = ContinuousClock.now + limit
        while ContinuousClock.now < end {
            try? await Task.sleep(for: .milliseconds(100))
            if await stays(check) { return true }
        }
        return false
    }

    /// A host that refuses the text can show it for a moment and take it back, so a change counts
    /// only when it is still there a moment later.
    private func stays(_ check: InsertionCheck) async -> Bool {
        guard check.landed(now: proxyContext) else { return false }
        try? await Task.sleep(for: .milliseconds(300))
        return check.landed(now: proxyContext)
    }

    /// Messages edits the field without telling the keyboard, so the proxy keeps the old text until the
    /// cursor moves. Moving it one character left and back makes the host send its real text.
    private func refreshReading() async {
        let events = contextEvents
        textDocumentProxy.adjustTextPosition(byCharacterOffset: -1)
        try? await Task.sleep(for: .milliseconds(300))
        // No notice means the cursor could not move, so there is nothing to put back.
        guard contextEvents != events else { return }
        textDocumentProxy.adjustTextPosition(byCharacterOffset: 1)
        try? await Task.sleep(for: .milliseconds(300))
    }

    private func copyToPasteboard(_ text: String) -> Bool {
        let board = UIPasteboard.general
        let before = board.changeCount
        board.string = text
        return board.changeCount != before
    }

    func copyRescuedText() {
        guard let rescued else { return }
        if copyToPasteboard(rescued) { model.pill = .pasteFailed(copied: true) }
    }

    func dismissFailure() {
        rescued = nil
        model.pill = .idle
    }

    // MARK: Typing

    /// Types what a key stands for, with the small corrections of Apple's keyboard.
    func type(_ text: String) {
        let proxy = textDocumentProxy
        let before = proxy.documentContextBeforeInput
        let replaced = proxy.selectedText ?? ""
        let now = ProcessInfo.processInfo.systemUptime
        let wasOwnSpace = ownSpace, spaced = spacedAt
        ownSpace = false
        spacedAt = text == " " ? now : 0
        corrected = nil
        guard replaced.isEmpty else {
            proxy.insertText(text)
            record(added: text, removed: replaced)
            return typed()
        }
        if text == " ", now - spaced < 0.8, model.field == .text, TypingRules.endsSentence(before: before) {
            spacedAt = 0
            replace(" ", with: ". ")
        } else if wasOwnSpace, before?.last == " ", TypingRules.hugsWord(text) {
            replace(" ", with: text)
        } else if TypingRules.endsWord(text), let fix = correction(before: before) {
            replace(fix.typed, with: fix.fixed + text)
            corrected = (fix.typed, fix.fixed + text)
        } else {
            proxy.insertText(text)
            record(added: text, removed: "")
        }
        typed()
    }

    func enter() {
        readReturnKey()
        if model.returnKey.enabled { type("\n") }
    }

    func insertVerbatim(_ text: String) {
        guard visible, hostActive, hasFullAccess, !text.isEmpty, textDocumentProxy.isSecureTextEntry != true else { return }
        let replaced = textDocumentProxy.selectedText ?? ""
        textDocumentProxy.insertText(text)
        record(added: text, removed: replaced, joining: false)
        spacedAt = 0
        ownSpace = false
        corrected = nil
        typed()
        model.open(.keys)
    }

    func backspace() {
        let proxy = textDocumentProxy
        ownSpace = false
        spacedAt = 0
        if let last = corrected, proxy.documentContextBeforeInput?.hasSuffix(last.fixed) == true {
            corrected = nil
            kept.insert(last.typed)
            replace(last.fixed, with: last.typed)
        } else {
            corrected = nil
            let removed = proxy.selectedText ?? proxy.documentContextBeforeInput?.last.map(String.init) ?? ""
            proxy.deleteBackward()
            record(added: "", removed: removed)
            // A field that tells nothing still loses a character.
            if removed.isEmpty { edited(added: 0, removed: 1) }
        }
        typed()
        followText()
    }

    func deleteWord() {
        if textDocumentProxy.selectedText?.isEmpty == false { return backspace() }
        let before = textDocumentProxy.documentContextBeforeInput ?? ""
        let count = TypingRules.wordLength(before: before)
        for _ in 0..<count { textDocumentProxy.deleteBackward() }
        record(added: "", removed: String(before.suffix(count)))
        typed()
        followText()
    }

    /// A word from the bar takes the place of the one that is being typed, and brings its space.
    func pick(_ word: String) {
        let typedWord = TypingRules.word(before: textDocumentProxy.documentContextBeforeInput)
        if word == typedWord { kept.insert(word) }
        replace(typedWord, with: word + " ")
        ownSpace = true
        spacedAt = 0
        corrected = nil
        keyFeedback()
        typed()
        followText()
    }

    func trackpad(_ on: Bool) {
        if on {
            tick()
            suggesting?.cancel()
            refreshing?.cancel()
        } else if visible && hostActive {
            followed = nil
            model.hasSelection = textDocumentProxy.selectedText?.isEmpty == false
            dropStaleHistory()
            readField()
            followText()
            refreshSoon()
        }
    }

    func moveCursor(_ steps: Int) {
        ownSpace = false
        spacedAt = 0
        corrected = nil
        let text = steps < 0 ? textDocumentProxy.documentContextBeforeInput : textDocumentProxy.documentContextAfterInput
        textDocumentProxy.adjustTextPosition(byCharacterOffset: TypingRules.offset(steps, through: text))
    }

    /// One step for Undo, also when it swaps a word.
    private func replace(_ old: String, with new: String) {
        for _ in old { textDocumentProxy.deleteBackward() }
        textDocumentProxy.insertText(new)
        record(added: new, removed: old, joining: false)
    }

    /// The field decides which keys show and whether words are corrected.
    private func readField() {
        let proxy = textDocumentProxy
        let type = proxy.keyboardType ?? .default
        let field: KeyField = switch type {
        case .emailAddress: .email
        case .URL: .url
        case .webSearch: .web
        default: .text
        }
        if model.field != field { model.field = field }
        readReturnKey()
        guard keyboardType != type else { return }
        keyboardType = type
        model.setPage([.numbersAndPunctuation, .numberPad, .decimalPad, .asciiCapableNumberPad, .phonePad].contains(type) ? .numbers : .letters)
    }

    /// A search wants text before it can start. iOS does not report the keyboard's own typing in every app, so this runs
    /// after each edit too.
    private func readReturnKey() {
        let proxy = textDocumentProxy
        var key = ReturnKey(proxy.returnKeyType ?? .default)
        key.enabled = !(proxy.enablesReturnKeyAutomatically ?? false) || fieldText.hasText(told: proxy.hasText)
        if model.returnKey != key { model.returnKey = key }
    }

    private func heardText() { fieldText.heard(hasText: textDocumentProxy.hasText, in: document) }

    private func edited(added: Int, removed: Int) {
        fieldText.edited(added: added, removed: removed, in: document)
        readReturnKey()
    }

    private var checksWords: Bool {
        model.field == .text && textDocumentProxy.autocorrectionType != .no && textDocumentProxy.isSecureTextEntry != true
    }

    func refreshWords() {
        dictionary.language = model.language
        followed = nil
        followText()
    }

    private func correction(before: String?) -> (typed: String, fixed: String)? {
        guard model.corrects, checksWords else { return nil }
        let word = TypingRules.word(before: before)
        guard !word.isEmpty, !kept.contains(word) else { return nil }
        return WordSuggestions.make(for: word, corrects: true, from: dictionary).correction.map { (word, $0) }
    }

    /// Sets shift and the words of the bar for the text before the cursor. The host repeats its notices, so the same
    /// text counts once: a shift that the user set stays.
    func followText() {
        let before = textDocumentProxy.documentContextBeforeInput ?? ""
        guard model.query == nil, before != followed else { return }
        followed = before
        let mode: AutoCapitals = switch textDocumentProxy.autocapitalizationType ?? .sentences {
        case .none: .none
        case .words: .words
        case .allCharacters: .all
        default: .sentences
        }
        model.follow(capital: TypingRules.capital(before: before, mode))
        model.keys.next = [:]
        suggesting?.cancel()
        let word = TypingRules.word(before: before)
        guard model.suggests, checksWords, !word.isEmpty else {
            if model.words != .none { model.words = .none }
            return
        }
        // After the key is drawn. The next letter comes first.
        suggesting = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(30))
            guard !Task.isCancelled, let self else { return }
            let words = WordSuggestions.make(for: word, corrects: self.model.corrects && !self.kept.contains(word), from: self.dictionary)
            if self.model.words != words { self.model.words = words }
            self.model.keys.next = words.next
        }
    }

    /// Keeps the edit for the Undo and Redo buttons. Another field starts a new history.
    private func record(added: String, removed: String, joining: Bool = true) {
        dropStaleHistory()
        history.record(added: added, removed: removed, joining: joining)
        publishHistory()
        // Search, Go and Send start something and leave no text.
        edited(added: added == "\n" && model.returnKey.acts ? 0 : added.count, removed: removed.count)
    }

    /// The history belongs to one text field. When the field changes, the history goes.
    private func dropStaleHistory() {
        history.bind(to: document)
        publishHistory()
    }

    private var historyValid: Bool { history.allows(document: document) }

    private func publishHistory() {
        model.canUndoEdit = historyValid && history.canUndo
        model.canRedoEdit = historyValid && history.canRedo
    }

    /// An edit applies only in the same field and while the cursor still sits behind its text; if the user
    /// moved the cursor or the field changed, the history is stale and goes.
    private func apply(removing: String, inserting: String, take: () -> Void) {
        guard historyValid,
              textDocumentProxy.selectedText?.isEmpty != false,
              removing.isEmpty || textDocumentProxy.documentContextBeforeInput?.hasSuffix(removing) == true else {
            history.clear()
            publishHistory()
            return
        }
        take()
        for _ in removing { textDocumentProxy.deleteBackward() }
        if !inserting.isEmpty { textDocumentProxy.insertText(inserting) }
        edited(added: inserting.count, removed: removing.count)
        insertion = nil
        if model.pill == .inserted { model.pill = .idle }
        publishHistory()
        refresh()
        followText()
        // The tools stay up, so Undo can go on.
        suggesting?.cancel()
        model.words = .none
    }

    func undoEdit() {
        guard let edit = history.nextUndo else { return }
        apply(removing: edit.added, inserting: edit.removed) { _ = history.takeUndo() }
    }

    func redoEdit() {
        guard let edit = history.nextRedo else { return }
        apply(removing: edit.removed, inserting: edit.added) { _ = history.takeRedo() }
    }

    private func typed() {
        insertion = nil
        if model.pill == .inserted { model.pill = .idle }
        touch()
    }

    func undo() {
        guard undoAvailable, let insertion else { return }
        for _ in insertion.text { textDocumentProxy.deleteBackward() }
        if !insertion.replaced.isEmpty { textDocumentProxy.insertText(insertion.replaced) }
        history.discardLast(added: insertion.text)
        publishHistory()
        edited(added: insertion.replaced.count, removed: insertion.text.count)
        self.insertion = nil
        model.pill = .idle
        refresh()
    }

    func cancel() {
        do {
            if let session = try store?.current() {
                try store?.cancel(id: session.id)
            }
            refresh()
        } catch {
            model.pill = .notice(error.localizedDescription)
        }
    }

    /// Starts a dictation in the app, which still holds the microphone from the last one. The user stays where they are.
    /// iOS can have ended the app meanwhile. Then it does not answer, and the same tap opens it.
    func startInPlace(orOpen open: @escaping (URL) -> Void) {
        do {
            guard let store, model.pill != .starting else { return }
            var session = try store.current()
            if session?.state != .pending { session = try store.begin(replacing: session) }
            guard let session else { return refresh() }
            model.pill = .starting
            model.url = session.url
            try store.startInPlace(id: session.id)
            Task { [weak self] in
                try? await Task.sleep(for: .seconds(0.9))
                guard let self, self.model.pill == .starting else { return }
                // The answer is there, and only its notice got lost.
                guard let current = try? store.current(), current.id == session.id, current.state == .pending else { return self.refresh() }
                self.forgetMicrophone()
                self.model.pill = .idle
                open(session.url)
            }
        } catch { model.pill = .notice(error.localizedDescription) }
    }

    /// Starts a dictation whose words say how to change the selected text.
    func editByVoice(open: @escaping (URL) -> Void) {
        guard let selection = textDocumentProxy.selectedText, !selection.isEmpty else { return }
        do {
            guard let store, model.pill != .starting else { return }
            let current = try store.current()
            guard current?.command != .record, let session = try store.begin(replacing: current) else { return refresh() }
            try store.edit(id: session.id, selection: selection)
            model.url = session.url
            if model.speech?.startsInPlace() == true { startInPlace(orOpen: open) } else { open(session.url) }
        } catch FlowSessionError.invalidText {
            showFailure("The selected text is too long to edit.")
        } catch { model.pill = .notice(error.localizedDescription) }
    }

    /// The Finish button exists only while the strip listens, and it listens only while the host is
    /// active and the keyboard shows, so no host-state guard is needed. A missing session says so.
    func stop() {
        do {
            guard let session = try store?.current() else {
                model.pill = .notice("Dictation ended. Tap to dictate again.")
                return
            }
            if session.state == .recording { try store?.stop(id: session.id) }
            refresh()
        } catch { model.pill = .notice(error.localizedDescription) }
    }

    private var undoAvailable: Bool {
        guard let insertion else { return false }
        return insertion.document == document && insertion.context == context
            && textDocumentProxy.documentContextBeforeInput?.hasSuffix(insertion.text) == true
    }
}

private final class ClickingInputView: UIInputView, UIInputViewAudioFeedback {
    var enableInputClicksWhenVisible: Bool { true }
}
