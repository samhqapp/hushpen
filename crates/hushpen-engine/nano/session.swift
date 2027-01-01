import Foundation
import Metal

/// The decoder and both encoders share buffers. Only one call may use them.
/// Core ML preparation runs outside that lock, including the first compilation.
final class NanoSession {
    private let engine: Engine
    private let lock = NSLock()
    private var recording = false
    private var prepared = false
    private var scheduled = false
    private var measurements = [[Double](), [Double]()]
    private let choice: URL

    init(model: URL, device: MTLDevice) throws {
        let folder = model.deletingLastPathComponent()
        let chip = device.name.replacingOccurrences(of: " ", with: "_")
        let system = ProcessInfo.processInfo.operatingSystemVersion.majorVersion
        choice = folder.appendingPathComponent(".nano_v1_\(chip)_\(system)")
        let installed = folder.appendingPathComponent("cohere_transcribe_2_nano.mlmodelc")
        let candidate = FileManager.default.fileExists(atPath: installed.path)
            && (try? String(contentsOf: choice, encoding: .utf8)) != "gpu"
        engine = try Engine(folder: model, encoder: candidate ? .neuralEngine : .gpu)
        if candidate {
            DispatchQueue.global(qos: .utility).async { [self] in
                do {
                    try engine.waitForNeuralEngine()
                    lock.withLock {
                        prepared = true
                        selectWhenIdle()
                    }
                } catch {
                    log("Nano encoder preparation failed. Continuing on GPU.")
                }
            }
        }
    }

    private func log(_ message: String) {
        FileHandle.standardError.write(Data("engine: \(message)\n".utf8))
    }

    // The caller holds the session lock. A new microphone session freezes
    // the choice through its last partial, including pauses between words.
    private func selectWhenIdle() {
        guard prepared && !recording && !scheduled else { return }
        if (try? String(contentsOf: choice, encoding: .utf8)) == "neural" {
            prepared = false
            engine.useNeural = true
            log("Nano Neural Engine ready.")
            return
        }
        scheduled = true
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + .milliseconds(100)) { [self] in
            lock.withLock {
                scheduled = false
                guard prepared && !recording else { return }
                // Alternate devices and discard each device's first pass.
                let index = measurements[0].count == measurements[1].count ? 0 : 1
                let sound = (0..<80000).map { Float($0 % 73) * 0.001 - 0.036 }
                engine.useNeural = index == 1
                do {
                    let start = DispatchTime.now().uptimeNanoseconds
                    _ = try engine.transcribe(sound, mode: .verbatim, language: "auto", timestamps: true)
                    let elapsed = DispatchTime.now().uptimeNanoseconds - start
                    measurements[index].append(Double(elapsed))
                    engine.useNeural = false
                    if measurements[1].count < 4 {
                        selectWhenIdle()
                        return
                    }
                    let median = measurements.map { $0.dropFirst().sorted()[1] }
                    engine.useNeural = median[1] < median[0]
                    let pick = engine.useNeural ? "neural" : "gpu"
                    try? pick.write(to: choice, atomically: true, encoding: .utf8)
                    log("Nano selected \(pick).")
                } catch {
                    engine.useNeural = false
                    log("Nano comparison failed. Continuing on GPU.")
                }
                prepared = false
            }
        }
    }

    private func run<T>(_ work: () throws -> T) throws -> T {
        do { return try work() }
        catch where engine.useNeural {
            engine.useNeural = false
            try? FileManager.default.removeItem(at: choice)
            log("Nano prediction failed. Retrying on GPU.")
            return try work()
        }
    }

    func microphone(_ event: UInt8) throws {
        try lock.withLock {
            switch event {
            case 1: recording = true
            case 2:
                recording = false
                selectWhenIdle()
            default:
                if recording { try run { try engine.keepWarm() } }
            }
        }
    }

    func transcribe(_ pcm: [Float], _ language: String) throws -> Engine.Transcript {
        try lock.withLock {
            try run { try engine.transcribe(pcm, mode: .verbatim, language: language, timestamps: true) }
        }
    }
}
