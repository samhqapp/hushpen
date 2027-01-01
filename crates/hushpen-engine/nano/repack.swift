import Accelerate
import CryptoKit
import Foundation
import Metal

// Only the catalog revision has this tensor directory and these tokenizer IDs.
// Check the entire file before using its fixed offsets or interpreting any shape.
private func verifiedDirectory(_ file: FileHandle) throws -> Data {
    guard try file.seekToEnd() == 504498240 else { throw EngineError.badModel("unknown Nano GGUF") }
    try file.seek(toOffset: 0)
    var digest = SHA256()
    let directory = try file.read(upToCount: 2 << 20) ?? Data()
    guard directory.count == 2 << 20 else { throw EngineError.badModel("missing Nano directory") }
    digest.update(data: directory)
    var block = [UInt8](repeating: 0, count: 1 << 20)
    try block.withUnsafeMutableBytes { bytes in
        while true {
            let count = read(file.fileDescriptor, bytes.baseAddress!, bytes.count)
            guard count >= 0 else { throw EngineError.badModel("cannot read Nano weights") }
            if count == 0 { break }
            digest.update(bufferPointer: UnsafeRawBufferPointer(start: bytes.baseAddress, count: count))
        }
    }
    guard digest.finalize().map({ String(format: "%02x", $0) }).joined() ==
          "190d17c4cc5eb57cea55d4b8dae41ec1c033c6f7e8a7bd1efcd526d0cc4e9037"
    else { throw EngineError.badModel("unknown Nano GGUF") }
    profileLoad("GGUF verified")
    return directory
}

func loadWeights(_ url: URL, _ entries: [String: Model.Entry], _ buffer: MTLBuffer, _ length: Int) throws {
    let output = buffer.contents()
    profileLoad("weights start")
    let source = try FileHandle(forReadingFrom: url)
    defer { try? source.close() }
    let directory = try verifiedDirectory(source)
    let cache = URL(fileURLWithPath: CommandLine.arguments[2])
    if let file = fopen(cache.path, "rb") {
        defer { fclose(file) }
        if fread(output, 1, length + 32, file) == length + 32, fgetc(file) == EOF,
           ferror(file) == 0,
           UnsafeRawBufferPointer(start: output + length, count: 32).elementsEqual(
            SHA256.hash(data: Data(bytesNoCopy: output, count: length, deallocator: .none))) {
            profileLoad("cache verified")
            return
        }
        memset(output, 0, length)
    }
    try repack(source, directory, entries, output)
    profileLoad("repacked")
    // Keep the shared buffer alive while saving. Inference only reads these weights.
    DispatchQueue.global(qos: .utility).async {
        withExtendedLifetime(buffer) { saveWeights(cache, buffer.contents(), length) }
    }
}

private func saveWeights(_ cache: URL, _ output: UnsafeMutableRawPointer, _ length: Int) {
    let directory = cache.deletingLastPathComponent()
    let files = FileManager.default
    let packed = Data(bytesNoCopy: output, count: length, deallocator: .none)
    do {
        try files.createDirectory(at: directory, withIntermediateDirectories: true)
        // A cancelled helper can leave an incomplete file. Other instances may still be writing.
        for old in try files.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)
            where old.pathExtension == "partial" {
            if let pid = pid_t(old.deletingPathExtension().lastPathComponent), pid > 0,
               kill(pid, 0) != 0 && errno == ESRCH { try? files.removeItem(at: old) }
        }
        let temp = directory.appendingPathComponent("\(getpid()).partial")
        defer { try? files.removeItem(at: temp) }
        SHA256.hash(data: packed).withUnsafeBytes { (output + length).copyMemory(from: $0.baseAddress!, byteCount: 32) }
        try Data(bytesNoCopy: output, count: length + 32, deallocator: .none).write(to: temp, options: .withoutOverwriting)
        guard rename(temp.path, cache.path) == 0 else { throw EngineError.badModel("cache rename") }
        for old in try files.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)
            where old.lastPathComponent.hasPrefix("nano_v") && old.pathExtension == "packed" && old != cache {
            try? files.removeItem(at: old)
        }
    } catch {
        fputs("engine: could not cache Nano weights: \(error)\n", stderr)
    }
    profileLoad("cache written")
}

private func repack(_ source: FileHandle, _ data: Data, _ entries: [String: Model.Entry], _ output: UnsafeMutableRawPointer) throws {
    try data.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) in
        var pos = data.range(of: Data("fe.mel_fb".utf8))!.lowerBound - 8
        func read<T>(_ type: T.Type) -> Int where T: FixedWidthInteger {
            defer { pos += MemoryLayout<T>.size }
            return Int(bytes.loadUnaligned(fromByteOffset: pos, as: type))
        }
        var tensors = [String: (Int, Int, Int)]()
        for _ in 0..<Int(bytes.load(fromByteOffset: 8, as: UInt64.self)) {
            let n = read(UInt64.self)
            let name = String(decoding: bytes[pos..<pos+n], as: UTF8.self)
            pos += n
            var size = 1
            for _ in 0..<read(UInt32.self) { size *= read(UInt64.self) }
            tensors[name] = (size, read(UInt32.self), read(UInt64.self))
        }
        let start = (pos + 31) & ~31
        func tensor(_ name: String) throws -> [Float] {
            let (count, type, offset) = tensors[name]!
            let size = type == 0 ? count * 4 : type == 1 ? count * 2 : count / 32 * 34
            let src = UnsafeMutableRawPointer.allocate(byteCount: size, alignment: 16)
            defer { src.deallocate() }
            guard pread(source.fileDescriptor, src, size, off_t(start + offset)) == size else {
                throw EngineError.badModel("incomplete Nano tensor")
            }
            if type == 0 {
                return Array(UnsafeBufferPointer(start: src.assumingMemoryBound(to: Float.self), count: count))
            }
            if type == 1 {
                return UnsafeBufferPointer(start: src.assumingMemoryBound(to: Float16.self), count: count).map(Float.init)
            }
            precondition(type == 8)
            return [Float](unsafeUninitializedCapacity: count) { values, initialized in
                for i in 0..<count/32 {
                    let block = src + 34*i
                    let scale = Float(block.load(as: Float16.self))
                    let q = (block + 2).assumingMemoryBound(to: Int8.self)
                    for j in 0..<32 { values[32*i+j] = scale * Float(q[j]) }
                }
                initialized = count
            }
        }

        var remaining = Set(entries.keys)
        func put(_ name: String, _ values: [Float]) {
            let entry = entries[name]!
            precondition(remaining.remove(name) != nil && values.count == entry.shape.reduce(1, *))
            let dest = output + entry.offset
            switch entry.dtype {
            case "f32":
                values.withUnsafeBytes { dest.copyMemory(from: $0.baseAddress!, byteCount: $0.count) }
            case "f16":
                let dst = dest.assumingMemoryBound(to: Float16.self)
                for i in values.indices { dst[i] = Float16(values[i]) }
            case "i8":
                let width = entry.shape[1]
                let dst = dest.assumingMemoryBound(to: Int8.self)
                var scales = [Float]()
                for row in 0..<entry.shape[0] {
                    let base = row * width
                    var peak: Float = 0
                    for i in base..<base+width { peak = max(peak, abs(values[i])) }
                    scales.append(peak / 127)
                    let inv: Float = peak == 0 ? 0 : 127 / peak
                    for i in base..<base+width { dst[i] = Int8((values[i]*inv).rounded(.toNearestOrEven)) }
                }
                put(name + ".s", scales)
            case "q4":
                var scales = [Float]()
                let dst = dest.assumingMemoryBound(to: UInt8.self)
                for base in stride(from: 0, to: values.count, by: 32) {
                    let group = values[base..<base+32]
                    let low = group.min()!
                    let scale = Float(Float16((group.max()! - low)/15))
                    let bias = Float(Float16(low))
                    scales.append(scale)
                    scales.append(bias)
                    let inv: Float = scale == 0 ? 0 : 1 / scale
                    func nibble(_ i: Int) -> UInt8 {
                        UInt8(min(15, max(0, ((values[i] - bias)*inv).rounded(.toNearestOrEven))))
                    }
                    for j in 0..<16 { dst[base/2+j] = nibble(base+j) | (nibble(base+j+16) << 4) }
                }
                put(name + ".s", scales)
            default: preconditionFailure("unexpected Nano tensor format")
            }
        }
        func copy(_ dst: String, _ src: String) throws { put(dst, try tensor(src)) }
        func pair(_ dst: String, _ src: String) throws {
            try copy(dst + ".w", src + ".weight")
            try copy(dst + ".b", src + ".bias")
        }
        func transpose(_ name: String, _ width: Int, _ depth: Int) throws -> [Float] {
            let src = try tensor(name)
            var out = src
            for i in src.indices {
                let k = i % (width * depth)
                out[i-k + (k % depth)*width + k/depth] = src[i]
            }
            return out
        }
        try copy("mel.filters", "fe.mel_fb")
        try copy("mel.window", "fe.window")
        for (i, name) in [(0,"conv0"), (2,"dw1"), (3,"pw1"), (5,"dw2"), (6,"pw2")] {
            try pair("sub."+name, "enc.pre.conv.\(i)")
        }
        put("sub.out.w", try transpose("enc.pre.out.weight", 256, 16))
        try copy("sub.out.b", "enc.pre.out.bias")
        for i in 0..<24 {
            let d = "enc.\(i).", s = "enc.blk.\(i)."
            for j in 1...2 {
                let ff = "ff\(j)."
                try copy(d+"norm_feed_forward\(j)", s+ff+"norm.weight")
                for (suffix, key) in [("w","weight"), ("b","bias")] {
                    put(d+ff+"gu."+suffix, try tensor(s+ff+"gate."+key) + tensor(s+ff+"up."+key))
                }
                try pair(d+ff+"down", s+ff+"down")
            }
            try copy(d+"norm_self_att", s+"attn.norm.weight")
            put(d+"attn.qkv.w", try ["q","k","v"].flatMap { try tensor(s+"attn."+$0+".weight") })
            try pair(d+"attn.o", s+"attn.out")
            for k in ["q","k"] { try copy(d+"attn."+k+"n", s+"attn."+k+"_norm.weight") }
            try copy(d+"norm_conv", s+"conv.norm.weight")
            for k in ["pw1","pw2"] { try pair(d+"conv."+k, s+"conv."+k) }
            var w = try tensor(s+"conv.dw.weight"), b = try tensor(s+"conv.dw.bias")
            let gamma = try tensor(s+"conv.bn.weight"), beta = try tensor(s+"conv.bn.bias")
            let mean = try tensor(s+"conv.bn.mean"), variance = try tensor(s+"conv.bn.var")
            for c in b.indices {
                let scale = gamma[c] / sqrt(variance[c] + 1e-5)
                b[c] = (b[c] - mean[c])*scale + beta[c]
                for j in 0..<9 { w[c*9+j] *= scale }
            }
            put(d+"conv.dw.w", w)
            put(d+"conv.dw.b", b)
        }
        try copy("enc.out_norm", "enc.out_norm.weight")
        let bridge = try tensor("enc.bridge.weight")
        let embedding = try tensor("dec.emb.weight")
        put("dec.embed", embedding)
        put("dec.head.w", embedding)
        for i in 0..<4 {
            let d = "dec.\(i).", s = "dec.blk.\(i)."
            let kv = try tensor(s+"cross_k.weight") + tensor(s+"cross_v.weight")
            var projected = [Float](repeating: 0, count: 2048*768)
            vDSP_mmul(kv, 1, bridge, 1, &projected, 1, 2048, 768, 1024)
            put(d+"cross.kv.w", projected)
            put(d+"self.qkv.w", try ["q","k","v"].flatMap { try tensor(s+"attn_"+$0+".weight") })
            try copy(d+"cross.q.w", s+"cross_q.weight")
            for (dst,src) in [("self.","attn_"),("cross.","cross_")] {
                try copy(d+dst+"o.w", s+src+"o.weight")
                for k in ["q","k"] { try copy(d+dst+k+"n", s+src+k+"_norm.weight") }
            }
            put(d+"mlp.gu.w", try tensor(s+"ffn_gate.weight") + tensor(s+"ffn_up.weight"))
            try copy(d+"mlp.down.w", s+"ffn_down.weight")
            try copy(d+"input_layernorm", s+"attn_norm.weight")
            try copy(d+"post_attention_layernorm", s+"cross_norm.weight")
            try copy(d+"final_layernorm", s+"ffn_norm.weight")
        }
        try copy("dec.norm", "dec.out_norm.weight")
        try pair("align.ctc", "ctc")
        try pair("align.proj.enc", "wb.enc_proj")
        try copy("align.proj.sub", "wb.sub")
        put("align.proj.mel.w", try transpose("wb.mel_proj.weight", 128, 5))
        try copy("align.proj.mel.b", "wb.mel_proj.bias")
        for i in 0..<4 {
            let d = "align.wb.\(i).", s = "wb.blk.\(i)."
            try pair(d+"norm", s+"norm")
            try pair(d+"pw", s+"pw")
            put(d+"conv.w", try transpose(s+"conv.weight", 256, 5))
            try copy(d+"conv.b", s+"conv.bias")
        }
        try pair("align.cls", "wb.out")
        guard remaining.isEmpty else { throw EngineError.badModel("incomplete Nano weights") }
    }
}
