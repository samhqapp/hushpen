import AVFoundation
import Darwin
import Foundation
import os
import XCTest
@testable import Hushpen

final class PhoneMeasurements: XCTestCase {
    func testSpeechMemory() async throws {
        guard ProcessInfo.processInfo.environment["HUSHPEN_SPEECH_MEMORY"] == "1" else {
            throw XCTSkip("Opt in on a physical device with downloaded speech models.")
        }
        let fixture = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "speech-short", withExtension: "wav"))
        try await Task.detached { try Self.memoryRun(fixture) }.value
    }

    private nonisolated static func memoryRun(_ fixture: URL) throws {
        let data = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                               appropriateFor: nil, create: false).appendingPathComponent("hushpen")
        let catalog = try ModelRepository.withMemory(data: data.path, physicalMemoryBytes: ProcessInfo.processInfo.physicalMemory)
        let models = catalog.models().filter { $0.kind == .speech && $0.status == .ready }
        XCTAssertFalse(models.isEmpty, "Install a speech model before measuring.")
        let engine = try Engine(dataDir: data.path)
        defer { engine.shutdown() }
        let wav = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".wav")
        defer { try? FileManager.default.removeItem(at: wav) }
        func writeClip(_ seconds: Int) throws {
            let source = try AVAudioFile(forReading: fixture)
            let dest = try AVAudioFile(forWriting: wav, settings: source.fileFormat.settings)
            let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: source.processingFormat, frameCapacity: 16000))
            var remaining = seconds * 16000
            while remaining > 0 {
                try source.read(into: buffer, frameCount: AVAudioFrameCount(min(remaining, 16000)))
                guard buffer.frameLength > 0 else { throw MobileError.Failed(detail: "Empty speech fixture.") }
                try dest.write(from: buffer)
                remaining -= Int(buffer.frameLength)
                if source.framePosition == source.length { source.framePosition = 0 }
            }
        }
        func measure(_ id: String, _ step: String) throws {
            Thread.sleep(forTimeInterval: 0.25)
            var info = task_vm_info_data_t()
            var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
            let result = withUnsafeMutablePointer(to: &info) { pointer in
                pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                    task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
                }
            }
            guard result == KERN_SUCCESS else { throw MobileError.Failed(detail: "Cannot read footprint.") }
            print("SPEECH_MEMORY model=\(id) stage=\(step) footprint=\(info.phys_footprint) rss=\(info.resident_size)")
        }
        let lengths = [5, 60, 1800] + Array(repeating: 15, count: 10) + Array(repeating: 5, count: 50)
        for model in models {
            try engine.load(modelId: model.id)
            try measure(model.id, "loaded")
            for (index, seconds) in lengths.enumerated() {
                if index == 0 || seconds != lengths[index - 1] { try writeClip(seconds) }
                _ = try engine.transcribe(wavPath: wav.path, language: nil)
                try measure(model.id, "\(seconds)s_\(index)")
                if index == 12 {
                    Thread.sleep(forTimeInterval: 60)
                    try measure(model.id, "rest")
                }
            }
        }
        if models.count > 1 {
            for index in 0..<10 {
                let model = models[index % models.count]
                try engine.load(modelId: model.id)
                try measure(model.id, "switch_\(index)")
            }
        }
    }

    func testS1MiniCleanupLatencyAndPeakMemory() throws {
        let root = try modelRoot(file: "models/llm/s1-mini.gguf")
        let catalog = try ModelRepository.withMemory(data: root.path, physicalMemoryBytes: 6_000_000_000)
        XCTAssertTrue(try catalog.verify(id: "s1-mini"))
        let local = try LocalCleanup(dataDir: root.path, physicalMemoryBytes: 6_000_000_000)
        defer { local.shutdown() }
        try local.setModel(modelId: "s1-mini")
        local.setMemoryBudget(bytes: 6_000_000_000)
        let system = SystemCleanup(system: MeasurementSystem())
        system.setLocal(local: local)
        XCTAssertFalse(system.available())
        print("PHONE_MEMORY_BEFORE s1-mini app_available_bytes=\(os_proc_available_memory()) capacity_override_bytes=6000000000 host_physical_bytes=\(ProcessInfo.processInfo.physicalMemory) ready=\(local.available())")
        let start = DispatchTime.now().uptimeNanoseconds
        let result = try system.clean(raw: "um the quick brown fox jumps over the lazy dog")
        let elapsed = Double(DispatchTime.now().uptimeNanoseconds - start) / 1_000_000
        XCTAssertEqual(result.outcome, "used")
        XCTAssertTrue(result.text.lowercased().contains("quick brown fox"))
        print("PHONE_MEASUREMENT s1-mini latency_ms=\(elapsed) peak_rss_bytes=\(try peakMemory()) outcome=\(result.outcome)")
    }

    func testQwenCleanupLatencyAndPeakMemory() throws {
        let root = try modelRoot(file: "models/llm/qwen3.5-2b.gguf")
        let catalog = try ModelRepository.withMemory(data: root.path, physicalMemoryBytes: 8_000_000_000)
        XCTAssertTrue(try catalog.verify(id: "qwen3.5-2b"))
        let local = try LocalCleanup(dataDir: root.path, physicalMemoryBytes: 8_000_000_000)
        defer { local.shutdown() }
        try local.setModel(modelId: "qwen3.5-2b")
        local.setMemoryBudget(bytes: 8_000_000_000)
        print("PHONE_MEMORY_BEFORE qwen3.5-2b app_available_bytes=\(os_proc_available_memory()) capacity_override_bytes=8000000000 host_physical_bytes=\(ProcessInfo.processInfo.physicalMemory) ready=\(local.available())")
        let start = DispatchTime.now().uptimeNanoseconds
        let result = try local.clean(raw: "um please send the meeting notes to the team tomorrow morning", profile: "general")
        let elapsed = Double(DispatchTime.now().uptimeNanoseconds - start) / 1_000_000
        XCTAssertEqual(result.outcome, "used")
        XCTAssertTrue(result.text.lowercased().contains("meeting notes"))
        print("PHONE_MEASUREMENT qwen3.5-2b capacity_override_bytes=8000000000 host_physical_bytes=\(ProcessInfo.processInfo.physicalMemory) latency_ms=\(elapsed) peak_rss_bytes=\(try peakMemory()) outcome=\(result.outcome)")
    }

    /// Speaks through iOS, so the voice extension does the work. Downloads the voices into the real app when they are missing.
    /// Run it with `TEST_RUNNER_HUSHPEN_SYSTEM_VOICES=1`. The extension writes its memory and its own times to the log of the phone.
    @MainActor
    func testSystemVoicesThroughIOS() async throws {
        guard ProcessInfo.processInfo.environment["HUSHPEN_SYSTEM_VOICES"] == "1" else { throw XCTSkip("Uses the voices of the installed app.") }
        let model = ReadAloudModel.shared
        await model.open()
        let phonon = try XCTUnwrap(model.models.first { $0.id == ReadAloudModel.systemModel })
        if !phonon.ready { await model.download([phonon]) }
        XCTAssertEqual(model.systemVoices, 30)
        let shared = try XCTUnwrap(SystemVoices.read(SystemVoices.root)), chosen = try XCTUnwrap(shared.preferred)

        // iOS reads the list again in its own time.
        var ours: [AVSpeechSynthesisVoice] = []
        for _ in 0..<60 where ours.isEmpty {
            try await Task.sleep(for: .seconds(1))
            ours = AVSpeechSynthesisVoice.speechVoices().filter { $0.identifier.contains(SystemVoices.prefix) }
        }
        print("PHONE_MEASUREMENT system-voices known_to_ios=\(ours.count) first=\(ours.first.map { "\($0.name) \($0.language) \($0.identifier)" } ?? "none")")
        XCTAssertEqual(ours.count, 30)
        let voice = try XCTUnwrap(ours.first { $0.identifier.hasSuffix(chosen.identifier) })

        let sentence = "The parcel came this morning, and the box was already open. "
        for (name, text) in [("cold", sentence), ("warm", sentence), ("long", String(repeating: sentence, count: 60))] {
            let utterance = AVSpeechUtterance(string: text)
            utterance.voice = voice
            let result = await SpokenFile().write(utterance)
            print("PHONE_MEASUREMENT system-voices \(name) first_ms=\(result.first) all_ms=\(result.all) audio_s=\(result.seconds) loudest=\(result.loudest) end=\(result.end)")
            XCTAssertGreaterThan(result.seconds, 1)
            XCTAssertGreaterThan(result.loudest, 0.01, "silence")
        }
    }

    /// iOS stops an app in the background that uses more than 48 s of CPU time within 60 s. This tells how much of it the
    /// speech models need for `Documents/PhoneMeasurements/dictation.wav`. Name the models, with commas between them, in
    /// `TEST_RUNNER_HUSHPEN_LONG_DICTATION`. One that is not on the phone is downloaded, and deleted again.
    func testLongDictationCPUTime() async throws {
        guard let ids = ProcessInfo.processInfo.environment["HUSHPEN_LONG_DICTATION"]?.split(separator: ",").map(String.init) else {
            throw XCTSkip("Uses the speech models of the installed app.")
        }
        let wav = try modelRoot(file: "dictation.wav").appendingPathComponent("dictation.wav")
        // iOS ends an app whose main thread does not answer.
        try await Task.detached { try Self.measure(ids, wav: wav) }.value
    }

    private nonisolated static func measure(_ ids: [String], wav: URL) throws {
        let data = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: false).appendingPathComponent("hushpen")
        let models = try ModelRepository.withMemory(data: data.path, physicalMemoryBytes: ProcessInfo.processInfo.physicalMemory)
        let engine = try Engine(dataDir: data.path)
        // As in the background: the models run on the CPU.
        setBackground(background: true)
        defer {
            setBackground(background: false)
            engine.shutdown()
        }
        for model in models.models() where ids.contains(model.id) {
            if model.status != .ready { _ = try models.download(id: model.id, progress: nil) }
            defer { if model.status != .ready { try? models.delete(id: model.id) } }
            try engine.load(modelId: model.id)
            let start = ContinuousClock.now, before = try cpuSeconds()
            var worst = 0.0
            let watch = DispatchSource.makeTimerSource(queue: .global())
            let window = OSAllocatedUnfairLock(initialState: [Double]())
            watch.schedule(deadline: .now(), repeating: 1)
            watch.setEventHandler { if let used = try? cpuSeconds() { window.withLock { $0.append(used) } } }
            watch.resume()
            defer { watch.cancel() }
            let result: Transcript
            do { result = try engine.transcribe(wavPath: wav.path, language: nil) } catch {
                print("PHONE_MEASUREMENT long-dictation \(model.id) failed after_ms=\(Int((ContinuousClock.now - start) / .milliseconds(1))) cpu_s=\(try cpuSeconds() - before): \(error)")
                continue
            }
            let used = try cpuSeconds(), seconds = window.withLock { $0 } + [used]
            for (index, value) in seconds.enumerated() { worst = max(worst, value - seconds[max(0, index - 60)]) }
            print("PHONE_MEASUREMENT long-dictation \(model.id) audio_s=\(result.audioMs / 1000) wall_ms=\(Int((ContinuousClock.now - start) / .milliseconds(1))) cpu_s=\(used - before) worst_minute_cpu_s=\(worst) characters=\(result.text.count)")
        }
    }

    private nonisolated static func cpuSeconds() throws -> Double {
        var usage = rusage()
        guard getrusage(RUSAGE_SELF, &usage) == 0 else { throw MobileError.Failed(detail: "CPU time could not be read.") }
        return Double(usage.ru_utime.tv_sec + usage.ru_stime.tv_sec) + Double(usage.ru_utime.tv_usec + usage.ru_stime.tv_usec) / 1_000_000
    }

    private func modelRoot(file: String) throws -> URL {
        let documents = try XCTUnwrap(FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first)
        let root = documents.appendingPathComponent("PhoneMeasurements", isDirectory: true)
        guard FileManager.default.fileExists(atPath: root.appendingPathComponent(file).path) else {
            throw XCTSkip("Place the pinned model in Documents/PhoneMeasurements/\(file) to run this measurement.")
        }
        return root
    }

    private func peakMemory() throws -> Int64 {
        var usage = rusage()
        guard getrusage(RUSAGE_SELF, &usage) == 0 else {
            throw MobileError.Failed(detail: "Peak memory could not be read.")
        }
        return Int64(usage.ru_maxrss)
    }
}

/// Takes the sound that iOS gets from a voice instead of playing it.
@MainActor
private final class SpokenFile: NSObject, AVSpeechSynthesizerDelegate {
    struct Result { var first = -1, all = -1, seconds = 0.0, loudest: Float = 0, end = "none" }
    private let synthesizer = AVSpeechSynthesizer()
    private var result = Result()
    private var done: CheckedContinuation<Result, Never>?

    func write(_ utterance: AVSpeechUtterance) async -> Result {
        let start = ContinuousClock.now
        began = start
        synthesizer.delegate = self
        // A voice that never answers must not hold the test run.
        let limit = Task {
            try await Task.sleep(for: .seconds(120))
            done?.resume(returning: result)
            done = nil
        }
        defer { limit.cancel() }
        return await withCheckedContinuation { continuation in
            done = continuation
            synthesizer.write(utterance) { buffer in
                let now = Int((ContinuousClock.now - start) / .milliseconds(1))
                guard let sound = buffer as? AVAudioPCMBuffer else { return }
                let frames = Int(sound.frameLength), seconds = Double(frames) / sound.format.sampleRate
                let loudest = sound.floatChannelData.map { data in (0..<frames).reduce(Float(0)) { max($0, abs(data[0][$1])) } } ?? 1
                Task { @MainActor in self.add(now: now, frames: frames, seconds: seconds, loudest: loudest) }
            }
        }
    }

    private var began = ContinuousClock.now

    private func finish(_ now: Int, _ how: String) {
        result.all = now
        result.end = how
        done?.resume(returning: result)
        done = nil
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        Task { @MainActor in finish(Int((ContinuousClock.now - began) / .milliseconds(1)), "didFinish") }
    }

    /// An empty buffer is the end too.
    private func add(now: Int, frames: Int, seconds: Double, loudest: Float) {
        guard frames > 0 else { return finish(now, "empty buffer") }
        if result.first < 0 { result.first = now }
        result.seconds += seconds
        result.loudest = max(result.loudest, loudest)
    }
}

private final class MeasurementSystem: SystemLlm, Sendable {
    func available() -> Bool { false }
    func cleanup(text: String, instructions: String) throws -> String {
        throw MobileError.Failed(detail: "This measurement has no native system model.")
    }
}
