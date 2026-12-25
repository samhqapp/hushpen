import AVFoundation
import Foundation

/// Cuts, copies and shrinks the recordings of notes.
enum Recording {
    /// Longer pieces would hide how far the work is, and shorter ones lose the context the speech model needs.
    static let longest = 60.0
    /// Below this loudness, in decibels of full scale, a piece holds nothing to read.
    private static let silence: Float = -55

    static func seconds(_ url: URL) throws -> Double {
        let file = try AVAudioFile(forReading: url)
        return Double(file.length) / file.processingFormat.sampleRate
    }

    /// Splits a recording into parts for the speech model: the turns of the speakers when they are known, and never
    /// longer than a minute. A long stretch is cut where it is quietest.
    static func parts(seconds: Double, turns: [(speaker: Int, start: Double, end: Double)], levels: [Float], step: Double) -> [Note.Part] {
        var stretches: [Note.Part] = []
        for turn in turns {
            if let last = stretches.last, last.speaker == turn.speaker, turn.start - last.end < 2 {
                stretches[stretches.count - 1].end = max(last.end, turn.end)
            } else { stretches.append(Note.Part(start: turn.start, end: turn.end, speaker: turn.speaker)) }
        }
        // The turns end on the last loud sound. A little more keeps the quiet end of a word, but never the next speaker.
        for index in stretches.indices {
            let before = index > 0 ? stretches[index - 1].end : 0
            let after = index + 1 < stretches.count ? stretches[index + 1].start : seconds
            stretches[index].start = max(min(before, stretches[index].start), stretches[index].start - 0.2)
            stretches[index].end = min(max(after, stretches[index].end), stretches[index].end + 0.2, seconds)
        }
        if turns.isEmpty { stretches = [Note.Part(start: 0, end: seconds)] }
        return stretches.flatMap { split($0, levels: levels, step: step) }
    }

    private static func split(_ part: Note.Part, levels: [Float], step: Double) -> [Note.Part] {
        var pieces: [Note.Part] = [], rest = part
        while rest.end - rest.start > longest {
            let from = Int((rest.start + longest / 2) / step), to = min(Int((rest.start + longest) / step), levels.count)
            let quiet = (from..<max(from, to)).min { levels[$0] < levels[$1] }
            let cut = quiet.map { (Double($0) + 0.5) * step } ?? rest.start + longest
            var piece = rest
            piece.end = cut
            pieces.append(piece)
            rest.start = cut
        }
        return pieces + [rest]
    }

    /// The loudness of every `step` seconds, in decibels of full scale.
    static func levels(_ url: URL, step: Double = 0.1) throws -> [Float] {
        let file = try AVAudioFile(forReading: url)
        let count = AVAudioFrameCount(file.processingFormat.sampleRate * step)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: count) else { throw CocoaError(.fileReadUnknown) }
        var levels: [Float] = []
        while file.framePosition < file.length {
            try file.read(into: buffer, frameCount: count)
            guard buffer.frameLength > 0, let samples = buffer.floatChannelData?[0] else { break }
            let sum = UnsafeBufferPointer(start: samples, count: Int(buffer.frameLength)).reduce(Float(0)) { $0 + $1 * $1 }
            levels.append(10 * log10(max(sum / Float(buffer.frameLength), 1e-10)))
        }
        return levels
    }

    /// Copies a stretch into a WAV file for the speech engine. False when there is nothing to hear in it.
    static func cut(_ url: URL, _ part: Note.Part, to target: URL) throws -> Bool {
        let source = try AVAudioFile(forReading: url)
        let rate = source.processingFormat.sampleRate
        let first = AVAudioFramePosition(part.start * rate), last = min(AVAudioFramePosition(part.end * rate), source.length)
        guard last > first else { return false }
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false,
        ]
        let output = try AVAudioFile(forWriting: target, settings: settings, commonFormat: source.processingFormat.commonFormat, interleaved: source.processingFormat.isInterleaved)
        source.framePosition = first
        var loudest: Float = -100
        try copy(source, to: output, frames: last - first) { loudest = max(loudest, $0) }
        output.close()
        return loudest > silence
    }

    /// Copies a short recording at 16 kHz, the only rate that the speech engine reads.
    static func forSpeech(_ url: URL, to target: URL) throws {
        let source = try AVAudioFile(forReading: url)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: source.processingFormat, frameCapacity: AVAudioFrameCount(source.length)) else { throw CocoaError(.fileReadUnknown) }
        try source.read(into: buffer)
        let tap = MicrophoneTap()
        try tap.begin(url: target, longest: longest)
        tap.receive(buffer)
        tap.end()
    }

    /// Writes the small copy that is kept: AAC, about 14 MB an hour.
    static func shrink(_ url: URL, to target: URL) throws {
        let source = try AVAudioFile(forReading: url)
        let draft = target.deletingLastPathComponent().appendingPathComponent("draft.m4a")
        if FileManager.default.fileExists(atPath: draft.path) { try FileManager.default.removeItem(at: draft) }
        let output = try AVAudioFile(forWriting: draft, settings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: source.processingFormat.sampleRate,
            AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 32_000,
        ], commonFormat: source.processingFormat.commonFormat, interleaved: source.processingFormat.isInterleaved)
        try copy(source, to: output, frames: source.length) { _ in }
        output.close()
        // The long original goes only when the copy holds all of it.
        guard abs(try seconds(draft) - Double(source.length) / source.processingFormat.sampleRate) < 1 else { throw CocoaError(.fileWriteUnknown) }
        if FileManager.default.fileExists(atPath: target.path) { try FileManager.default.removeItem(at: target) }
        try FileManager.default.moveItem(at: draft, to: target)
    }

    private static func copy(_ source: AVAudioFile, to output: AVAudioFile, frames: AVAudioFramePosition, level: (Float) -> Void) throws {
        let size: AVAudioFrameCount = 1_600
        guard let buffer = AVAudioPCMBuffer(pcmFormat: source.processingFormat, frameCapacity: size) else { throw CocoaError(.fileReadUnknown) }
        var left = frames
        while left > 0 {
            try source.read(into: buffer, frameCount: AVAudioFrameCount(min(AVAudioFramePosition(size), left)))
            guard buffer.frameLength > 0 else { return }
            if let samples = buffer.floatChannelData?[0] {
                let sum = UnsafeBufferPointer(start: samples, count: Int(buffer.frameLength)).reduce(Float(0)) { $0 + $1 * $1 }
                level(10 * log10(max(sum / Float(buffer.frameLength), 1e-10)))
            }
            try output.write(from: buffer)
            left -= AVAudioFramePosition(buffer.frameLength)
        }
    }
}
