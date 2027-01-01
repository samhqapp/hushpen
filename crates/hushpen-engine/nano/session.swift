import Foundation
import Metal

// Preparing the optional function never locks the microphone or decoder.
final class NanoSession {
    private let engine: Engine
    private var recording = false
    private var failed = false

    init(model: URL, device: MTLDevice) throws {
        let system = ProcessInfo.processInfo
        var candidate = device.name == "Apple M4 Pro"
            && system.physicalMemory >= 24 << 30
            && system.isOperatingSystemAtLeast(.init(majorVersion: 27, minorVersion: 3, patchVersion: 1))
        #if DEBUG
        if system.environment["HUSHPEN_NANO_GPU_ONLY"] == "1" { candidate = false }
        #endif
        engine = try Engine(folder: model, encoder: candidate ? .neuralEngine : .gpu)
    }

    func microphone(_ event: UInt8) throws {
        switch event {
        case 1: recording = true
        case 2: recording = false
        default: if recording { try engine.keepWarm() }
        }
    }

    func transcribe(_ pcm: [Float], _ language: String) throws -> Engine.Transcript {
        func decode() throws -> Engine.Transcript {
            try engine.transcribe(pcm, mode: .verbatim, language: language, timestamps: true)
        }
        engine.useNeural = !failed && !recording && pcm.count >= 30 * 16000
            && memoryAvailable() && engine.neuralReady
        if engine.useNeural { profileLoad("neural window") }
        defer { engine.useNeural = false }
        do { return try decode() }
        catch where engine.useNeural {
            failed = true
            engine.useNeural = false
            fputs("engine: Nano prediction failed. Retrying on GPU.\n", stderr)
            return try decode()
        }
    }
}

func memoryAvailable() -> Bool {
    func read(_ key: String) -> Int32? {
        var value: Int32 = 0
        var size = MemoryLayout.size(ofValue: value)
        return sysctlbyname(key, &value, &size, nil, 0) == 0 ? value : nil
    }
    // A warning can persist with over 40% available. Require at least
    // 8 GiB of headroom then, and always stop on critical or unknown levels.
    guard let free = read("kern.memorystatus_level"), (0...100).contains(free) else { return false }
    switch read("kern.memorystatus_vm_pressure_level") {
    case 1: return free >= 25
    case 2: return free >= 35
    default: return false
    }
}

// Only the background cache writer waits. A transient warning while saving
// the packed copy should not discard hundreds of megabytes of completed work.
func waitForMemory() throws {
    guard !memoryAvailable() else { return }
    let deadline = DispatchTime.now() + 90
    while !memoryAvailable() && DispatchTime.now() < deadline {
        Thread.sleep(forTimeInterval: 1)
    }
    guard memoryAvailable() else { throw EngineError.badModel("memory pressure") }
}
