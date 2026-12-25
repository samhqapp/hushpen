import AVFoundation
import Foundation
import Observation

/// Records a voice note, a meeting or a sentence to clone a voice from. It goes on in the background and while the phone is locked.
@Observable @MainActor
final class VoiceRecorder: NSObject, AVAudioRecorderDelegate {
    static let barCount = 56
    /// The engine takes recordings of up to two hours at a time, and nobody forgets a running recording for longer.
    static let longest: TimeInterval = 3 * 3600

    private(set) var seconds = 0.0
    private(set) var paused = false
    /// The last loudness readings from 0 to 1, oldest first.
    private(set) var levels = [Double](repeating: 0, count: VoiceRecorder.barCount)
    @ObservationIgnored var changed: (() -> Void)?
    @ObservationIgnored var ended: ((String?) -> Void)?
    @ObservationIgnored private var recorder: AVAudioRecorder?
    @ObservationIgnored private var timer: Timer?
    @ObservationIgnored private var interruption: NSObjectProtocol?
    #if DEBUG
    /// Tests have no microphone. The file stands in for it.
    @ObservationIgnored private var fixture: (levels: [Float], began: Date, before: Double)?
    #endif
    @ObservationIgnored private let longest: TimeInterval

    init(longest: TimeInterval = VoiceRecorder.longest) {
        self.longest = longest
        super.init()
    }

    func start(url: URL) async throws {
        #if DEBUG
        let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        let file = documents.appendingPathComponent("meeting-test.wav").existing ?? documents.appendingPathComponent("flow-test.wav").existing
        if let file {
            try FileManager.default.copyItem(at: file, to: url)
            fixture = (try Recording.levels(file), Date(), 0)
            startTimer()
            return
        }
        #endif
        guard await AVAudioApplication.requestRecordPermission() else {
            throw MobileError.Failed(detail: microphoneOffNotice)
        }
        let audio = AVAudioSession.sharedInstance()
        try audio.setCategory(.record, mode: .default)
        // Without this, iOS mutes the vibration of every keyboard on the phone while it records.
        try? audio.setAllowHapticsAndSystemSoundsDuringRecording(true)
        try audio.setActive(true)
        do {
            let next = try AVAudioRecorder(url: url, settings: [
                AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16_000, AVNumberOfChannelsKey: 1,
                AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false,
            ])
            next.delegate = self
            next.isMeteringEnabled = true
            guard next.record(forDuration: longest) else { throw MobileError.Failed(detail: "The microphone could not start.") }
            recorder = next
        } catch {
            try? audio.setActive(false, options: .notifyOthersOnDeactivation)
            throw error
        }
        interruption = NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] notification in
            let info = notification.userInfo
            let began = info?[AVAudioSessionInterruptionTypeKey] as? UInt == AVAudioSession.InterruptionType.began.rawValue
            let options = AVAudioSession.InterruptionOptions(rawValue: info?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
            MainActor.assumeIsolated {
                // A phone call pauses the recording, and it goes on by itself after the call when iOS allows it.
                if began { self?.pause() } else if options.contains(.shouldResume) { self?.resume() }
            }
        }
        startTimer()
    }

    func pause() {
        guard !paused, timer != nil else { return }
        read()
        paused = true
        recorder?.pause()
        #if DEBUG
        fixture?.before = seconds
        #endif
        changed?()
    }

    func resume() {
        guard paused else { return }
        #if DEBUG
        if fixture != nil { fixture?.began = Date(); paused = false; changed?(); return }
        #endif
        do {
            try AVAudioSession.sharedInstance().setActive(true)
            guard recorder?.record(forDuration: max(1, longest - seconds)) == true else { throw MobileError.Failed(detail: "") }
            paused = false
            changed?()
        } catch { finish("The microphone is in use by another app. What was recorded is kept.") }
    }

    /// Closes the file.
    func stop() {
        guard timer != nil else { return }
        read()
        timer?.invalidate()
        timer = nil
        if let interruption { NotificationCenter.default.removeObserver(interruption) }
        interruption = nil
        guard let recorder else { return }
        recorder.delegate = nil
        recorder.stop()
        self.recorder = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func finish(_ message: String?) {
        guard timer != nil else { return }
        stop()
        ended?(message)
    }

    private func startTimer() {
        timer = Timer.scheduledTimer(withTimeInterval: 0.07, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.read() }
        }
    }

    private func read() {
        guard !paused else { return }
        var level = 0.0
        if let recorder {
            seconds = recorder.currentTime
            recorder.updateMeters()
            level = FlowLevel.normalized(decibels: recorder.averagePower(forChannel: 0))
        }
        #if DEBUG
        if let fixture {
            seconds = fixture.before + Date().timeIntervalSince(fixture.began)
            let index = Int(seconds / 0.1)
            level = fixture.levels.isEmpty ? 0 : FlowLevel.normalized(decibels: fixture.levels[index % fixture.levels.count])
        }
        #endif
        levels.removeFirst()
        levels.append(level)
    }

    nonisolated func audioRecorderEncodeErrorDidOccur(_: AVAudioRecorder, error: Error?) {
        Task { @MainActor in self.finish("The recording stopped. What was recorded is kept.") }
    }

    nonisolated func audioRecorderDidFinishRecording(_: AVAudioRecorder, successfully flag: Bool) {
        Task { @MainActor in self.finish(flag ? nil : "The recording stopped. What was recorded is kept.") }
    }
}

private extension URL {
    var existing: URL? { FileManager.default.fileExists(atPath: path) ? self : nil }
}
