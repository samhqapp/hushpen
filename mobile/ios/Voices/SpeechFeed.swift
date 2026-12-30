import Foundation

/// Carries the sound from the core to the audio unit. iOS renders a voice offline, faster than it plays, so the reader waits
/// here for sound that is still being made and never fills a gap with silence.
final class SpeechFeed: @unchecked Sendable {
    /// 5 s of sound. The core waits while this much is ready.
    private static let ahead = 24_000 * 5
    private let state = NSCondition()
    private var samples: [Float] = []
    private var read = 0
    private var job = 0
    private var over = true

    /// Starts a new request. The sound of the one before is dropped.
    func begin() -> Int { state.withLock {
        job += 1
        samples = []
        read = 0
        over = false
        state.broadcast()
        return job
    } }

    func end(_ job: Int) { state.withLock {
        guard job == self.job else { return }
        over = true
        state.broadcast()
    } }

    func cancel() { state.withLock { stop() } }

    /// Called with `state` locked.
    private func stop() {
        job += 1
        samples = []
        read = 0
        over = true
        state.broadcast()
    }

    func isCurrent(_ job: Int) -> Bool { state.withLock { job == self.job } }

    /// False when the request is over, so the core stops. While no one reads, as when the speech is paused, the request waits
    /// for room. It gives way when `othersWait` says another request waits for the voice and nothing was read for `patience`.
    func add(_ more: [Float], to job: Int, patience: TimeInterval = 1, othersWait: () -> Bool = { false }) -> Bool { state.withLock {
        var seen = read, since = Date()
        while job == self.job, samples.count - read > Self.ahead {
            if read != seen { (seen, since) = (read, Date()) }
            if Date().timeIntervalSince(since) >= patience, othersWait() {
                stop()
                return false
            }
            state.wait(until: Date().addingTimeInterval(0.1))
        }
        guard job == self.job else { return false }
        samples.removeFirst(read)
        read = 0
        samples += more
        state.broadcast()
        return true
    } }

    /// Fills `buffer` and returns true once the last sound was handed out.
    func fill(_ buffer: UnsafeMutableBufferPointer<Float>) -> Bool { state.withLock {
        while !over, samples.count - read < buffer.count { state.wait() }
        let count = min(buffer.count, samples.count - read)
        for index in 0..<count { buffer[index] = samples[read + index] }
        for index in count..<buffer.count { buffer[index] = 0 }
        read += count
        // After a pause the core waits for room, so it has to hear that there is some again.
        state.broadcast()
        return over && read == samples.count
    } }
}
