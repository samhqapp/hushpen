import AVFoundation
import OSLog
import os

private let logger = Logger(subsystem: "com.mandalsuraj.hushpen", category: "SystemVoice")

/// iOS makes the audio unit through this class.
final class SystemVoiceFactory: NSObject, AUAudioUnitFactory {
    func beginRequest(with context: NSExtensionContext) {}

    func createAudioUnit(with description: AudioComponentDescription) throws -> AUAudioUnit {
        try SystemVoiceUnit(componentDescription: description, options: [])
    }
}

/// Hushpen's voices for Speak Selection, Speak Screen, VoiceOver and every app that lets the user choose a voice.
final class SystemVoiceUnit: AVSpeechSynthesisProviderAudioUnit, @unchecked Sendable {
    private static let queue = DispatchQueue(label: "com.mandalsuraj.hushpen.system-voice", qos: .userInitiated)
    /// Requests that wait for `queue`. The one on it gives way to them when nobody reads its sound, as when its speech
    /// is paused: it would hold the voice for every app.
    private static let waiting = OSAllocatedUnfairLock(initialState: 0)
    /// One for the process: iOS can make several units, and the model takes most of the memory. Used on `queue` only.
    nonisolated(unsafe) private static var speaker: Speaker?

    private let bus: AUAudioUnitBus
    private let feed = SpeechFeed()
    private var busses: AUAudioUnitBusArray!

    override init(componentDescription: AudioComponentDescription, options: AudioComponentInstantiationOptions = []) throws {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: 24_000, channels: 1) else {
            throw NSError(domain: NSOSStatusErrorDomain, code: Int(kAudioUnitErr_FormatNotSupported))
        }
        bus = try AUAudioUnitBus(format: format)
        try super.init(componentDescription: componentDescription, options: options)
        busses = AUAudioUnitBusArray(audioUnit: self, busType: .output, busses: [bus])
    }

    override var outputBusses: AUAudioUnitBusArray { busses }
    override var channelCapabilities: [NSNumber] { [0, 1] }

    /// Empty until a voice model is downloaded in the app.
    override var speechVoices: [AVSpeechSynthesisProviderVoice] {
        get {
            guard let shared = SystemVoices.read(SystemVoices.root) else { return [] }
            return shared.voices.map { voice in
                let entry = AVSpeechSynthesisProviderVoice(name: voice.name, identifier: voice.identifier, primaryLanguages: [voice.language], supportedLanguages: [voice.language])
                entry.gender = voice.female ? .female : .male
                entry.voiceSize = shared.bytes
                return entry
            }
        }
        set {}
    }

    override func synthesizeSpeechRequest(_ request: AVSpeechSynthesisProviderRequest) {
        let job = feed.begin()
        let speech = SpeechText(ssml: request.ssmlRepresentation)
        let voice = String(request.voice.identifier.dropFirst(SystemVoices.prefix.count))
        Self.waiting.withLock { $0 += 1 }
        Self.queue.async { [feed] in
            Self.waiting.withLock { $0 -= 1 }
            defer { feed.end(job) }
            guard feed.isCurrent(job) else { return }
            do { try Self.speak(speech, voice: voice, sink: Sink(feed: feed, job: job)) }
            catch { logger.error("The voice failed: \(error.localizedDescription, privacy: .public)") }
        }
    }

    override func cancelSpeechRequest() { feed.cancel() }

    /// Without a reader the request would wait for room for good, and hold the voice of every unit.
    override func deallocateRenderResources() {
        feed.cancel()
        super.deallocateRenderResources()
    }

    deinit { feed.cancel() }

    override var internalRenderBlock: AUInternalRenderBlock {
        { [feed] flags, _, frames, _, output, _, _ in
            guard let data = UnsafeMutableAudioBufferListPointer(output).first?.mData else { return kAudioUnitErr_NoConnection }
            let buffer = UnsafeMutableBufferPointer(start: data.assumingMemoryBound(to: Float.self), count: Int(frames))
            if feed.fill(buffer) { flags.pointee = .offlineUnitRenderAction_Complete }
            return noErr
        }
    }

    private static func speak(_ speech: SpeechText, voice: String, sink: Sink) throws {
        guard let root = SystemVoices.root, let shared = SystemVoices.read(root) else { throw MobileError.Failed(detail: "No voice model is shared.") }
        let speaker = try speaker ?? Speaker.withMemory(dataDir: folder(root).path, physicalMemoryBytes: ProcessInfo.processInfo.physicalMemory)
        self.speaker = speaker
        let start = ContinuousClock.now
        for part in speech.parts {
            guard sink.isCurrent else { return }
            try speaker.speak(modelId: shared.model, text: part, voice: voice, speed: Float(speech.speed), sink: sink)
        }
        let report = "Spoke \(speech.text.count) characters: first sound after \(sink.first.map { ms($0 - start) } ?? -1) ms, all after \(ms(ContinuousClock.now - start)) ms, memory \(memory()) MB, \(os_proc_available_memory() / 1_048_576) MB left"
        logger.notice("\(report, privacy: .public)")
        #if DEBUG
        // The iPhone's log drops lines, so a measurement reads this file.
        let file = try folder(root).appendingPathComponent("report.txt")
        let before = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        try (before + report + "\n").write(to: file, atomically: true, encoding: .utf8)
        #endif
    }

    /// iOS lets this extension read the App Group but not write there, and the core keeps a log beside its models. So the core
    /// gets a folder of this extension, with a link to the shared models in it.
    private static func folder(_ root: URL) throws -> URL {
        let files = FileManager.default
        let own = try files.url(for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true).appendingPathComponent("voices", isDirectory: true)
        let link = own.appendingPathComponent("models"), models = root.appendingPathComponent("models")
        if (try? files.destinationOfSymbolicLink(atPath: link.path)) != models.path {
            try files.createDirectory(at: own, withIntermediateDirectories: true)
            try? files.removeItem(at: link)
            try files.createSymbolicLink(at: link, withDestinationURL: models)
        }
        return own
    }

    private static func ms(_ time: Duration) -> Int64 { time.components.seconds * 1000 + time.components.attoseconds / 1_000_000_000_000_000 }

    /// The most memory this process ever used, as iOS counts it against the limit.
    private static func memory() -> Int64 {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
        }
        return result == KERN_SUCCESS ? info.ledger_phys_footprint_peak / 1_048_576 : -1
    }

    private final class Sink: SpeechSink, @unchecked Sendable {
        private let feed: SpeechFeed
        private let job: Int
        /// Written on the thread that `speak` runs on.
        private(set) var first: ContinuousClock.Instant?

        init(feed: SpeechFeed, job: Int) {
            self.feed = feed
            self.job = job
        }

        var isCurrent: Bool { feed.isCurrent(job) }

        func audio(sampleRate: UInt32, pcm: Data) -> Bool {
            if first == nil { first = .now }
            let samples = pcm.withUnsafeBytes { bytes in
                (0..<bytes.count / 2).map { Float(Int16(littleEndian: bytes.loadUnaligned(fromByteOffset: $0 * 2, as: Int16.self))) / 32_768 }
            }
            return feed.add(samples, to: job) { SystemVoiceUnit.waiting.withLock { $0 > 0 } }
        }
    }
}
