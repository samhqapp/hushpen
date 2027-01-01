import SwiftUI
import UIKit
#if DEBUG
import os
#endif

final class KeyboardController: UIInputViewController {
    #if DEBUG
    private func sampleMemory(_ stage: String) {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return }
        let log = Logger(subsystem: "com.mandalsuraj.hushpen", category: "KeyboardMemory")
        log.debug("\(stage, privacy: .public) footprint=\(info.phys_footprint) peak=\(info.ledger_phys_footprint_peak) available=\(os_proc_available_memory())")
    }
    #endif

    private let model = KeyboardModel()
    private var store: FlowSessionStore?
    private var observation: FlowSessionObservation?
    private var levelObservation: FlowLevel.Observer?
    private var history = EditHistory()
    private var visible = false
    private var hostActive = true
    private var delivering = false
    /// The keyboard reads the selected text with the cursor, or swaps a text. Keys would get in between.
    private var reading = false {
        didSet { view.isUserInteractionEnabled = !reading }
    }
    private var insertion: (document: UUID?, text: String, context: String, replaced: String, before: String?)?
    private var rescued: String?
    private var expiry: Task<Void, Never>?
    /// The reason the last dictation failed, while its notice shows.
    private var failure: String?
    private var heartbeat: KeyboardHeartbeat?
    /// Counts the host's text and cursor notices, so a cursor move shows whether the host answered.
    private var contextEvents = 0
    /// After an Undo or a Redo the tools stay up instead of the words, so the next one can follow. Typing ends it.
    private var toolsStay = false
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
        let load = PhoneTrace.points.beginInterval("Keyboard load")
        defer { PhoneTrace.points.endInterval("Keyboard load", load) }
        super.viewDidLoad()
        model.controller = self
        shareStatus()
        NotificationCenter.default.addObserver(self, selector: #selector(pauseHost), name: .NSExtensionHostWillResignActive, object: extensionContext)
        NotificationCenter.default.addObserver(self, selector: #selector(pauseHost), name: .NSExtensionHostDidEnterBackground, object: extensionContext)
        NotificationCenter.default.addObserver(self, selector: #selector(resumeHost), name: .NSExtensionHostDidBecomeActive, object: extensionContext)
        let hosting = PhoneTrace.points.beginInterval("Create keyboard host")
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
        PhoneTrace.points.endInterval("Create keyboard host", hosting)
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
        model.metrics = KeyMetrics.of(width: view.bounds.width, landscape: screen.width > screen.height, pad: pad)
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
        let appearance = PhoneTrace.points.beginInterval("Keyboard will appear")
        defer { PhoneTrace.points.endInterval("Keyboard will appear", appearance) }
        super.viewWillAppear(animated)
        visible = true
        // A keyboard shows only in an app that is in front, also when iOS did not say that it came back.
        hostActive = true
        model.needsGlobe = needsInputModeSwitchKey
        startRefreshing()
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
        if model.pill == .listening || model.pill == .transcribing || model.pill == .cleaning { model.pill = .idle }
        observation = nil
        levelObservation = nil
    }

    @objc private func resumeHost() {
        hostActive = true
        if viewIfLoaded?.window != nil { startRefreshing() }
    }

    override func viewDidAppear(_ animated: Bool) {
        PhoneTrace.points.emitEvent("Keyboard did appear")
        super.viewDidAppear(animated)
        #if DEBUG
        sampleMemory("open")
        #endif
        // The strip's mic hint is our dictation control, so iOS must not draw its own below the keyboard. The flag
        // only reaches the system once the keyboard is attached to the field, so viewDidLoad is too early.
        hasDictationKey = true
        // iOS holds back touches near the edges of the screen for its own swipes, so Q, A and P would come late.
        view.window?.gestureRecognizers?.forEach { $0.delaysTouchesBegan = false }
        // UIKit promises the window here, not in viewWillAppear.
        refresh()
        if model.haptics != .off {
            let haptics = PhoneTrace.points.beginInterval("Start haptics")
            motor.start()
            PhoneTrace.points.endInterval("Start haptics", haptics)
        }
        touch()
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        visible = false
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
        #if DEBUG
        sampleMemory("closed")
        #endif
    }

    override func textDidChange(_ textInput: (any UITextInput)?) {
        super.textDidChange(textInput)
        contextEvents += 1
        guard model.keys.trackpad == nil, !reading else { return }
        model.hasSelection = textDocumentProxy.selectedText?.isEmpty == false
        dropStaleHistory()
        refreshSoon()
        readField()
        followText()
    }

    override func selectionDidChange(_ textInput: (any UITextInput)?) {
        super.selectionDidChange(textInput)
        contextEvents += 1
        guard model.keys.trackpad == nil, !reading else { return }
        model.hasSelection = textDocumentProxy.selectedText?.isEmpty == false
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
                  model.pill == .listening || model.pill == .transcribing || model.pill == .cleaning else { return }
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
        let refreshInterval = PhoneTrace.points.beginInterval("Keyboard refresh")
        defer { PhoneTrace.points.endInterval("Keyboard refresh", refreshInterval) }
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
                    model.pill = current.cleansSelection ? .cleaning : current.command == .stop ? .transcribing : .listening
                    watch(current.id)
                    return
                case .pending:
                    // An edit that never started must not take over the next dictation.
                    if current.selection != nil, model.pill != .starting, !holds(current) {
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
                    deliver(text, for: current)
                    expected?.state = .consumed
                    expected?.forget()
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
        case .transcribing where !delivering, .cleaning where !delivering: model.pill = .idle
        case .inserted where !undoAvailable: model.pill = .idle
        default: break
        }
    }

    private func shareStatus() {
        let status = PhoneTrace.points.beginInterval("Share keyboard status")
        defer { PhoneTrace.points.endInterval("Share keyboard status", status) }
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
    private func deliver(_ text: String, for session: FlowSession) {
        let proxy = textDocumentProxy
        // An edit goes over the text it was made from, or it is only copied.
        if session.selection != nil, !holds(session) {
            rescued = text
            model.pill = .pasteFailed(copied: copyToPasteboard(text))
            return
        }
        let check = InsertionCheck(start: proxyContext)
        let replaced = session.selection ?? proxy.selectedText ?? ""
        let before = session.place == nil ? proxy.documentContextBeforeInput ?? "" : session.before
        let known = session.selection != nil || !SelectedText.isCut(replaced)
        delivering = true
        model.pill = session.cleansSelection ? .cleaning : .transcribing
        guard session.place != nil else {
            proxy.insertText(text)
            Task { [weak self] in await self?.confirm(text, check: check, replaced: replaced, before: before, known: known) }
            return
        }
        // The old text stands before the cursor. iOS shows only the end of a long one, and a new text that ends the same
        // way looks unchanged. So the check starts from the field without the old text.
        reading = true
        Task { [weak self] in
            guard let self else { return }
            await erase(replaced, until: before)
            await quiet()
            let check = InsertionCheck(start: proxyContext)
            textDocumentProxy.insertText(text)
            reading = false
            await confirm(text, check: check, replaced: replaced, before: before, known: known)
        }
    }

    /// `known` is false when iOS did not show all of the text that was replaced. Then there is no Undo: it would bring
    /// back only a part.
    private func confirm(_ text: String, check: InsertionCheck, replaced: String, before: String?, known: Bool) async {
        let landed = await didLand(check)
        delivering = false
        guard landed else {
            rescued = text
            model.pill = .pasteFailed(copied: copyToPasteboard(text))
            return
        }
        insertion = known ? (document, text, context, replaced, before) : nil
        followText()
        record(added: text, removed: replaced, joining: false, known: known)
        model.pill = known ? .inserted : .idle
        #if DEBUG
        sampleMemory("dictated")
        #endif
        expiry?.cancel()
        expiry = Task { [weak self] in
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled, let self, self.model.pill == .inserted else { return }
            // The insertion stays known: Undo in the tools also takes back a text longer than iOS shows a keyboard.
            self.model.pill = .idle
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
    /// A word the person selected meanwhile stays selected: a move would take the selection away, and the selection already
    /// made the host send its real text.
    private func refreshReading() async {
        guard !hasSelectedText else { return }
        let events = contextEvents
        textDocumentProxy.adjustTextPosition(byCharacterOffset: -1)
        try? await Task.sleep(for: .milliseconds(300))
        // No notice means the cursor could not move, so there is nothing to put back.
        guard contextEvents != events, !hasSelectedText else { return }
        textDocumentProxy.adjustTextPosition(byCharacterOffset: 1)
        try? await Task.sleep(for: .milliseconds(300))
    }

    private var hasSelectedText: Bool { textDocumentProxy.selectedText?.isEmpty == false }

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
            record(added: text, removed: replaced, known: !SelectedText.isCut(replaced))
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
        record(added: text, removed: replaced, joining: false, known: !SelectedText.isCut(replaced))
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
            record(added: "", removed: removed, known: !SelectedText.isCut(removed))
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

    /// A search wants text before it can start. iOS knows at once about the text that the keyboard types, but calls
    /// `textDidChange` only for changes by the app, so this runs after each edit too.
    private func readReturnKey() {
        let proxy = textDocumentProxy
        var key = ReturnKey(proxy.returnKeyType ?? .default)
        key.enabled = !(proxy.enablesReturnKeyAutomatically ?? false) || proxy.hasText
        if model.returnKey != key { model.returnKey = key }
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
        guard model.suggests, checksWords, !word.isEmpty, !toolsStay else {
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

    /// Keeps the edit for the Undo and Redo buttons. Another field starts a new history, and so does an edit over a text
    /// that iOS did not show in full: an Undo would bring back only a part of it.
    private func record(added: String, removed: String, joining: Bool = true, known: Bool = true) {
        dropStaleHistory()
        if known { history.record(added: added, removed: removed, joining: joining) } else { history.clear() }
        publishHistory()
        readReturnKey()
    }

    /// The history belongs to one text field. When the field changes, the history goes.
    private func dropStaleHistory() {
        history.bind(to: document)
        publishHistory()
        if !model.canUndoEdit, !model.canRedoEdit { toolsStay = false }
    }

    private var historyValid: Bool { history.allows(document: document) }

    private func publishHistory() {
        model.canUndoEdit = historyValid && history.canUndo
        model.canRedoEdit = historyValid && history.canRedo
    }

    /// An edit applies only in the same field and while the cursor still sits behind its text; if the user
    /// moved the cursor or the field changed, the history is stale and goes.
    private func apply(removing: String, inserting: String, take: () -> Void) {
        // An Undo or Redo that still runs: the history and where its text stands are known again once it ends.
        guard !reading else { return }
        guard historyValid,
              textDocumentProxy.selectedText?.isEmpty != false,
              removing.isEmpty || textDocumentProxy.documentContextBeforeInput?.hasSuffix(removing) == true
                || undoAvailable && insertion?.text == removing else {
            history.clear()
            publishHistory()
            return
        }
        take()
        toolsStay = true
        if insertion?.text == removing || removing.unicodeScalars.count > removing.count {
            exchange(removing, for: inserting)
        } else {
            for _ in removing { textDocumentProxy.deleteBackward() }
            if !inserting.isEmpty { textDocumentProxy.insertText(inserting) }
        }
        readReturnKey()
        insertion = nil
        if model.pill == .inserted { model.pill = .idle }
        publishHistory()
        refresh()
        followText()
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
        toolsStay = false
        if model.pill == .inserted { model.pill = .idle }
        touch()
    }

    func undo() {
        guard !reading, undoAvailable, let insertion else { return }
        exchange(insertion.text, for: insertion.replaced)
        history.discardLast(added: insertion.text)
        publishHistory()
        readReturnKey()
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
    func editByVoice(open: @escaping (URL) -> Void) { edit(cleanup: false, open: open) }

    /// Cleans up the selected text, also while Text Cleanup is off. The app does it, because a keyboard has too little
    /// memory for the model. An app that iOS keeps awake for the microphone does it in place; another one opens.
    func cleanSelection(open: @escaping (URL) -> Void) { edit(cleanup: true, open: open) }

    private func edit(cleanup: Bool, open: @escaping (URL) -> Void) {
        guard hasSelectedText, !reading, model.pill != .starting else { return }
        Task { [weak self] in
            guard let self else { return }
            guard let selection = await readSelection() else {
                return showFailure("Could not read all of the text. Select a shorter part and try again.")
            }
            edit(selection, cleanup: cleanup, open: open)
        }
    }

    private func edit(_ selection: Selection, cleanup: Bool, open: @escaping (URL) -> Void) {
        do {
            guard let store, model.pill != .starting else { return }
            let current = try store.current()
            guard current?.command != .record, let session = try store.begin(replacing: current) else { return refresh() }
            try store.edit(id: session.id, selection: selection.text, cleanup: cleanup, place: selection.place, before: selection.before)
            model.url = session.url
            // A cleanup needs no speech model.
            let awake = cleanup ? model.speech?.readyUntil.map { $0 > Date() } == true : model.speech?.startsInPlace() == true
            if awake { startInPlace(orOpen: open) } else { open(session.url) }
        } catch FlowSessionError.invalidText {
            showFailure(cleanup ? "The selected text is too long to clean up. Select less." : "The selected text is too long to edit.")
        } catch { model.pill = .notice(error.localizedDescription) }
    }

    // MARK: Reading a selection

    /// The selected text without a gap, and where it stands. Nil when the keyboard could not read all of it.
    private struct Selection {
        let text: String
        /// Nil while the text is still selected.
        var place: String?
        var before: String?
    }

    /// The text around the cursor, as a hash. Nothing is selected.
    private var place: String {
        FlowSessionStore.context(before: textDocumentProxy.documentContextBeforeInput ?? "", after: textDocumentProxy.documentContextAfterInput ?? "", selection: nil)
    }

    /// Whether the text of an edit is where the edit found it.
    private func holds(_ session: FlowSession) -> Bool {
        if let place = session.place { return !hasSelectedText && place == self.place }
        return textDocumentProxy.selectedText == session.selection
    }

    /// Reads the whole selection. iOS leaves the middle of a longer one out, so the cursor walks through it and ends
    /// behind it. Nothing is selected then.
    private func readSelection() async -> Selection? {
        let proxy = textDocumentProxy
        guard let excerpt = proxy.selectedText, !excerpt.isEmpty else { return nil }
        if SelectedText.isWhole(excerpt) { return Selection(text: excerpt) }
        reading = true
        defer {
            reading = false
            model.hasSelection = hasSelectedText
        }
        let found = SelectedText(excerpt: excerpt, before: proxy.documentContextBeforeInput)
        // A move takes the selection away and counts from its end. At the end of the document there is no step ahead.
        await move(1)
        for _ in 0..<2 {
            if !found.ends(proxy.documentContextBeforeInput) { await move(-1) }
            guard found.ends(proxy.documentContextBeforeInput) else { continue }
            if let selection = await walk(found) { return selection }
        }
        return nil
    }

    /// Reads back from the end of the selection to its start, and returns to the end.
    private func walk(_ selection: SelectedText) async -> Selection? {
        let proxy = textDocumentProxy
        var found = selection, walked = 0, whole: String?
        while whole == nil {
            let piece = proxy.documentContextBeforeInput ?? ""
            found.add(piece)
            whole = found.whole(atStart: piece.isEmpty)
            guard whole == nil else { break }
            // The text before the selection has to be read too, to know where it starts.
            let ends = piece.isEmpty || found.read.count > FlowSessionStore.cleanupLimit + 1000
            let moved = ends ? false : await move(-piece.utf16.count)
            if moved { walked += piece.utf16.count }
            guard moved, follows(piece) else {
                await move(walked)
                return nil
            }
        }
        guard let text = whole else { return nil }
        await move(walked - text.utf16.count)
        // As many steps back as the text is long must end at its start, or something was read twice or not at all.
        let before = proxy.documentContextBeforeInput ?? ""
        let starts = found.begins(after: before) && follows(text)
        await move(text.utf16.count)
        guard starts, found.ends(proxy.documentContextBeforeInput) else { return nil }
        return Selection(text: text, place: place, before: before)
    }

    /// Whether the text after the cursor is `piece`, which was before it until the last move. After a line break iOS
    /// shows nothing.
    private func follows(_ piece: String) -> Bool {
        guard let after = textDocumentProxy.documentContextAfterInput, !after.isEmpty, piece.first?.isNewline == false else { return true }
        return zip(after, piece).allSatisfy { $0 == $1 }
    }

    /// Moves the cursor and waits until the host says where it is.
    @discardableResult
    private func move(_ offset: Int) async -> Bool {
        guard offset != 0 else { return true }
        var events = contextEvents
        let end = ContinuousClock.now + .milliseconds(600)
        textDocumentProxy.adjustTextPosition(byCharacterOffset: offset)
        // Until the host answers, iOS works the text around the cursor out from what it showed before, and that can lack
        // whole lines. The answer is a notice, and a move that also takes a selection away brings two.
        while contextEvents == events {
            guard ContinuousClock.now < end else { return false }
            try? await Task.sleep(for: .milliseconds(10))
        }
        while contextEvents != events, ContinuousClock.now < end {
            events = contextEvents
            try? await Task.sleep(for: .milliseconds(50))
        }
        return true
    }

    /// Undo and Redo of an inserted text. It can be longer than what iOS shows, so where it stands stays known.
    private func exchange(_ text: String, for other: String) {
        let shown = textDocumentProxy.documentContextBeforeInput ?? ""
        let before = insertion?.text == text ? insertion?.before : SelectedText.before(text, in: shown)
        // Keys, Undo and Redo wait until the host shows the new text and where it stands is known again.
        reading = true
        Task { [weak self] in
            guard let self else { return }
            await swap(text, for: other, before: before)
            await quiet()
            insertion = other.isEmpty ? nil : (document, other, context, text, before)
            reading = false
            model.hasSelection = hasSelectedText
            followText()
        }
    }

    /// Puts `new` in the place of `old`, which stands before the cursor.
    private func swap(_ old: String, for new: String, before: String?) async {
        await erase(old, until: before)
        if !new.isEmpty { textDocumentProxy.insertText(new) }
    }

    /// Deletes `text`, which stands before the cursor, until the text before it is `before` again.
    private func erase(_ text: String, until before: String?) async {
        for _ in text { textDocumentProxy.deleteBackward() }
        // One delete can take only a part of a letter with several signs, as in Hindi. Then something is left: at most one
        // sign for each sign beyond the letters. iOS shows only one line of it, so every line takes a round of its own.
        guard let before else { return }
        var most = text.unicodeScalars.count - text.count
        var last: (Int, String?) = (-1, nil)
        while most > 0 {
            await quiet()
            let shown = (contextEvents, textDocumentProxy.documentContextBeforeInput)
            // A host that took none of the last deletes takes no more.
            guard shown != last else { return }
            last = shown
            let left = min(SelectedText.left(of: text, in: shown.1, after: before), most)
            guard left > 0 else { return }
            for _ in 0..<left { textDocumentProxy.deleteBackward() }
            most -= left
        }
    }

    /// Waits until the host has nothing more to say about the text.
    private func quiet() async {
        let end = ContinuousClock.now + .seconds(5)
        var last: (Int, String?) = (-1, nil)
        while last != (contextEvents, textDocumentProxy.documentContextBeforeInput), ContinuousClock.now < end {
            last = (contextEvents, textDocumentProxy.documentContextBeforeInput)
            try? await Task.sleep(for: .milliseconds(300))
        }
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
        guard let insertion, let before = textDocumentProxy.documentContextBeforeInput, !before.isEmpty else { return false }
        // iOS shows a keyboard only the last part of a long text. Nothing around the cursor changed since it went in.
        return insertion.document == document && insertion.context == context
            && (before.hasSuffix(insertion.text) || insertion.text.hasSuffix(before))
    }
}

private final class ClickingInputView: UIInputView, UIInputViewAudioFeedback {
    var enableInputClicksWhenVisible: Bool { true }
}
