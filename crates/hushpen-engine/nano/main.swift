import Foundation
import Metal

#if NANO_METALLIB
import MachO

func nanoLibrary() throws -> DispatchData {
    var size: UInt = 0
    let header = UnsafeRawPointer(_dyld_get_image_header(0)!).assumingMemoryBound(to: mach_header_64.self)
    guard let bytes = getsectiondata(header, "__TEXT", "__nano_metal", &size) else {
        throw EngineError.badModel("missing Metal library")
    }
    return DispatchData(bytes: UnsafeRawBufferPointer(start: bytes, count: Int(size)))
}
#endif

// EOF is only observed between requests. Also exit during startup or inference
// if the host crashes, including before the exit observer is installed.
guard CommandLine.arguments.count == 4, let parent = pid_t(CommandLine.arguments[3]) else { exit(2) }
let watcher = DispatchSource.makeProcessSource(identifier: parent, eventMask: .exit, queue: .global())
watcher.setEventHandler { _exit(0) }
watcher.resume()
guard getppid() == parent else { exit(2) }

// Models unlinks the GGUF, then waits for this lock before clearing the
// cache. Register first and check the inode again to cover startup races.
let modelFD = open(CommandLine.arguments[1], O_RDONLY)
guard modelFD >= 0, flock(modelFD, LOCK_SH) == 0 else { exit(2) }
let removal = DispatchSource.makeFileSystemObjectSource(fileDescriptor: modelFD,
    eventMask: .delete, queue: .global())
removal.setEventHandler { _exit(0) }
removal.resume()
var modelStat = stat()
guard fstat(modelFD, &modelStat) == 0, modelStat.st_nlink > 0 else { exit(2) }

let started = ProcessInfo.processInfo.systemUptime
func profileLoad(_ phase: String) {
    #if DEBUG
    if ProcessInfo.processInfo.environment["HUSHPEN_NANO_PROFILE"] != nil {
        fputs("Nano \(phase) \(Int((ProcessInfo.processInfo.systemUptime - started)*1000)) ms\n", stderr)
    }
    #endif
}

// One model per process. EOF, a thrown error or a Metal failure lets the
// parent retry the window it still owns, including after a Swift trap.
guard let device = MTLCreateSystemDefaultDevice(), device.supportsFamily(.apple9),
      ["Apple M3","Apple M4","Apple M5"].contains(where: { device.name == $0 || device.name.hasPrefix($0+" ") })
else { exit(2) }

let engine = try autoreleasepool {
    let engine = try Engine(folder: URL(fileURLWithPath: CommandLine.arguments[1]))
    try engine.keepWarm()
    return engine
}
malloc_zone_pressure_relief(nil, 0)
profileLoad("gpu bytes \(device.currentAllocatedSize)")
profileLoad("ready")
let output = FileHandle.standardOutput
// Keep the pipe as the only source of unread frames when checking for idle time.
setbuf(stdin, nil)
try output.write(contentsOf: Data("ready\n".utf8))
while true {
    try autoreleasepool {
        var input = pollfd(fd: STDIN_FILENO, events: Int16(POLLIN), revents: 0)
        let idle = poll(&input, 1, 2000) == 0
        if idle {
            engine.retainWorkspace(false)
            malloc_zone_pressure_relief(nil, 0)
        }
        var header = [UInt8](repeating: 0, count: 8)
        guard fread(&header, 1, 8, stdin) == 8 else { exit(0) }
        if idle { engine.retainWorkspace(true) }
        let count = Int(header.withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) })
        guard count <= 16000*130 else { exit(3) }
        if count == 0 {
            try engine.keepWarm()
            return
        }
        let language = String(decoding: header.dropFirst(4).prefix(while: { $0 != 0 }), as: UTF8.self)
        var pcm = [Float](repeating: 0, count: count)
        pcm.withUnsafeMutableBytes { buf in
            guard fread(buf.baseAddress!, 4, count, stdin) == count else { exit(4) }
        }
        guard pcm.allSatisfy(\.isFinite) else { exit(5) }
        let result = try engine.transcribe(pcm, mode: .verbatim, language: language, timestamps: true)
        let words: [[String: Any]] = result.words.map { [($0.wholeChunk ? "chunk" : "word"): $0.text, "start": $0.start, "end": $0.end] }
        let compact = WordTimes.isTimedByToken(result.text, language: language)
        var response = try JSONSerialization.data(withJSONObject: ["text": result.text, "words": words, "compact": compact])
        response.append(10)
        try output.write(contentsOf: response)
    }
}
