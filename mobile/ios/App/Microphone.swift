import AVFoundation
import Foundation
import OSLog

/// One audio engine for the whole time that the microphone is open. A take only adds a file to it, so nothing has to
/// start or stop between two dictations: iOS lets no app open the microphone from the background, and suspends an
/// app there that stops recording.
@MainActor
final class Microphone {
    static let longest: TimeInterval = 5 * 60

    var failed: ((String) -> Void)?
    var finished: (() -> Void)?
    /// A call or a broken connection took the microphone while it was only held open.
    var lost: (() -> Void)?
    private var engine: AVAudioEngine?
    private var sessionActive = false
    private let tap: MicrophoneTap
    private var observers: [NSObjectProtocol] = []
    private var meterTimer: Timer?
    /// A test recording has no microphone to hold.
    private var fixtureHeld = false
    private static let log = Logger(subsystem: "com.mandalsuraj.hushpen", category: "Microphone")

    init(tap: MicrophoneTap = MicrophoneTap()) {
        self.tap = tap
        observe(AVAudioSession.interruptionNotification) { microphone, note in
            guard note == AVAudioSession.InterruptionType.began.rawValue, microphone.engine != nil else { return }
            Self.log.notice("The microphone was interrupted")
            microphone.drop()
        }
        // iOS stops the engine when the input changes, such as when headphones connect. The app must start it again.
        observe(.AVAudioEngineConfigurationChange) { microphone, _ in microphone.reconnect() }
        observe(AVAudioSession.mediaServicesWereResetNotification) { microphone, _ in microphone.reconnect() }
        tap.ended = { [weak self] whole in
            Task { @MainActor in
                guard let self, self.tap.recording else { return }
                if whole { self.finished?() } else { self.failed?("Microphone recording failed.") }
            }
        }
    }

    isolated deinit { observers.forEach(NotificationCenter.default.removeObserver) }

    private func observe(_ name: Notification.Name, _ act: @escaping @MainActor (Microphone, UInt?) -> Void) {
        observers.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] notification in
            let type = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            Task { @MainActor in if let self { act(self, type) } }
        })
    }

    /// Whether sound comes in now, for a take or while the app waits for the next one.
    var isOpen: Bool { engine?.isRunning == true || fixtureHeld }

    /// Opens the microphone, which works only while the app is in front. Free when it is open already.
    func open() throws {
        guard !isOpen else { return }
        try startEngine { try activateAndConnect() }
    }

    private func startEngine(_ start: () throws -> Void) throws {
        do { try start() } catch {
            // A reconnect still needs the file and its duration to finish the interrupted take.
            releaseEngine()
            throw error
        }
    }

    private func activateAndConnect() throws {
        guard AVAudioApplication.shared.recordPermission == .granted else {
            throw MobileError.Failed(detail: microphoneOffNotice)
        }
        let audio = AVAudioSession.sharedInstance()
        // Mixing keeps the app that is typed into from ending the session with its own sound. Headphones stay on A2DP:
        // their own microphone would turn music into call quality for as long as this one waits.
        try audio.setCategory(.playAndRecord, mode: .default, options: [.mixWithOthers, .defaultToSpeaker, .allowBluetoothA2DP])
        // Without this, iOS mutes the vibration of every keyboard on the phone while the microphone is open.
        do { try audio.setAllowHapticsAndSystemSoundsDuringRecording(true) }
        catch { Self.log.error("Vibration stays off while the microphone is open: \(error.localizedDescription, privacy: .public)") }
        try audio.setActive(true)
        sessionActive = true
        try connect()
    }

    private func connect() throws {
        disconnect()
        let next = AVAudioEngine()
        let input = next.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw MobileError.Failed(detail: "The microphone could not start.") }
        input.installTap(onBus: 0, bufferSize: 1_024, format: format, block: tap.block)
        next.prepare()
        do { try next.start() } catch {
            input.removeTap(onBus: 0)
            throw error
        }
        engine = next
    }

    private func disconnect() {
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        engine = nil
    }

    private func reconnect() {
        guard let engine, !engine.isRunning else { return }
        restoreInput { try activateAndConnect() }
    }

    func restoreInput(_ reopen: () throws -> Void) {
        disconnect()
        do {
            try startEngine(reopen)
            Self.log.notice("The microphone changed and goes on")
        } catch {
            Self.log.error("The microphone changed and did not start again: \(error.localizedDescription, privacy: .public)")
            drop()
        }
    }

    /// The microphone is gone. The words that were spoken until now still become text.
    private func drop() {
        disconnect()
        if !tap.recording { lost?() }
        else if tap.seconds > 0.5 { finished?() }
        else { failed?("Recording was interrupted. Start again from the keyboard.") }
    }

    func start(url: URL) throws {
        try open()
        try tap.begin(url: url, longest: Self.longest)
    }

    /// Ends the take and closes its file. The microphone stays open until `release()`.
    func stop() {
        meterTimer?.invalidate()
        meterTimer = nil
        tap.end()
    }

    /// Once a second during a dictation: tells the keyboard that the app still works on it, and looks after the engine.
    func beat() {
        if meterTimer == nil, !tap.recording { tap.level.set(0) }
        reconnect()
    }

    func release() {
        fixtureHeld = false
        stop()
        releaseEngine()
    }

    private func releaseEngine() {
        disconnect()
        guard sessionActive else { return }
        sessionActive = false
        do { try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }
        catch { Self.log.error("Audio session did not stop: \(error.localizedDescription, privacy: .public)") }
    }

    #if DEBUG
    /// A test recording has no live microphone, so its own loudness drives the level.
    func meter(fixture url: URL) {
        guard let levels = try? Recording.levels(url) else { return }
        fixtureHeld = true
        let begin = Date()
        meterTimer?.invalidate()
        meterTimer = Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                let index = Int(Date().timeIntervalSince(begin) / 0.1)
                self?.tap.level.set(index < levels.count ? FlowLevel.normalized(decibels: levels[index]) : 0)
            }
        }
    }
    #endif
}

/// What happens to the sound. It comes on a thread of the audio engine, so a lock guards the take.
final class MicrophoneTap: @unchecked Sendable {
    let level = FlowLevel.Publisher()
    /// Called on the audio thread: true when the take reached its longest time, false when it could not be written.
    var ended: (@Sendable (Bool) -> Void)?
    private let lock = NSLock()
    private var file: AVAudioFile?
    private var converter: AVAudioConverter?
    private var most: AVAudioFramePosition = 0
    private var loudest: Float = -100
    private var told: TimeInterval = 0

    var block: AVAudioNodeTapBlock { { [weak self] buffer, _ in self?.receive(buffer) } }
    var recording: Bool { lock.withLock { file != nil } }
    var seconds: Double { lock.withLock { file.map { Double($0.length) / $0.processingFormat.sampleRate } ?? 0 } }

    /// The speech engine reads 16 kHz, mono, 16 bits.
    func begin(url: URL, longest: TimeInterval) throws {
        let next = try AVAudioFile(forWriting: url, settings: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16_000, AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false,
        ], commonFormat: .pcmFormatFloat32, interleaved: false)
        lock.withLock {
            file = next
            converter = nil
            most = AVAudioFramePosition(longest * 16_000)
        }
    }

    func end() {
        let was = lock.withLock {
            defer { file = nil; converter = nil }
            file?.close()
            return file != nil
        }
        if was { level.set(0) }
    }

    /// While no take runs, the sound is thrown away unread.
    func receive(_ buffer: AVAudioPCMBuffer) {
        let (whole, reading): (Bool?, Float?) = lock.withLock {
            guard let file, buffer.frameLength > 0 else { return (nil, nil) }
            guard file.length < most else { return (true, nil) }
            do { try write(buffer, to: file) } catch { return (false, nil) }
            if let samples = buffer.floatChannelData?[0] {
                loudest = max(loudest, FlowLevel.decibels(UnsafeBufferPointer(start: samples, count: Int(buffer.frameLength))))
            }
            let now = ProcessInfo.processInfo.systemUptime
            guard now - told > 0.04 else { return (nil, nil) }
            told = now
            defer { loudest = -100 }
            return (nil, loudest)
        }
        if let whole { ended?(whole) }
        if let reading { level.set(FlowLevel.normalized(decibels: reading)) }
    }

    private func write(_ buffer: AVAudioPCMBuffer, to file: AVAudioFile) throws {
        // Other headphones can bring another format in the middle of a take.
        if converter?.inputFormat != buffer.format {
            converter = AVAudioConverter(from: buffer.format, to: file.processingFormat)
            converter?.downmix = true
        }
        let room = AVAudioFrameCount(Double(buffer.frameLength) * file.processingFormat.sampleRate / buffer.format.sampleRate) + 32
        guard let converter, let output = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: room) else { throw CocoaError(.fileWriteUnknown) }
        var given = false
        var problem: NSError?
        converter.convert(to: output, error: &problem) { _, status in
            status.pointee = given ? .noDataNow : .haveData
            defer { given = true }
            return given ? nil : buffer
        }
        if let problem { throw problem }
        if output.frameLength > 0 { try file.write(from: output) }
    }
}
