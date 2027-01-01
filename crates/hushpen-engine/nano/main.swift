import Foundation
import Metal

// One model per process. EOF, a thrown error or a Metal failure lets the
// parent retry the window it still owns, including after a Swift trap.
guard let device = MTLCreateSystemDefaultDevice(), device.supportsFamily(.apple9),
      ["Apple M3","Apple M4","Apple M5"].contains(where: { device.name == $0 || device.name.hasPrefix($0+" ") })
else { exit(2) }

let model = URL(fileURLWithPath: CommandLine.arguments[1])
let session = try NanoSession(model: model, device: device)
let output = FileHandle.standardOutput
try output.write(contentsOf: Data("ready\n".utf8))
while true {
    try autoreleasepool {
        var header = [UInt8](repeating: 0, count: 8)
        guard fread(&header, 1, 8, stdin) == 8 else { exit(0) }
        let count = Int(header.withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) })
        guard count <= 16000*130 else { exit(3) }
        if count == 0 {
            try session.microphone(header[4])
            return
        }
        let language = String(decoding: header.dropFirst(4).prefix(while: { $0 != 0 }), as: UTF8.self)
        var pcm = [Float](repeating: 0, count: count)
        pcm.withUnsafeMutableBytes { buf in
            guard fread(buf.baseAddress!, 4, count, stdin) == count else { exit(4) }
        }
        let result = try session.transcribe(pcm, language)
        let words: [[String: Any]] = result.words.map { ["word": $0.text, "start": $0.start, "end": $0.end] }
        var response = try JSONSerialization.data(withJSONObject: ["text": result.text, "words": words])
        response.append(10)
        try output.write(contentsOf: response)
    }
}
