import FluidAudio
import Foundation

/// One stretch of a recording in which one person speaks.
public struct SpeakerTurn: Equatable, Sendable {
    /// Counts from 0 in the order the people first speak.
    public let speaker: Int
    public let start: Double
    public let end: Double

    public init(speaker: Int, start: Double, end: Double) {
        self.speaker = speaker
        self.start = start
        self.end = end
    }
}

/// Finds who speaks when, on the phone. The model is pyannote Community-1, converted to Core ML, at a fixed revision.
public struct SpeakerModel: Sendable {
    public static let bytes: UInt64 = 21_599_417
    private static let files = ["Segmentation.mlmodelc", "FBank.mlmodelc", "Embedding.mlmodelc", "PldaRho.mlmodelc", "plda-parameters.json"]

    private let directory: URL
    private var folder: URL { directory.appendingPathComponent("speaker-diarization-coreml", isDirectory: true) }
    /// Written after a complete load, so a download that broke off does not count.
    private var mark: URL { directory.appendingPathComponent("ready") }

    public init(directory: URL) { self.directory = directory }

    public var ready: Bool {
        FileManager.default.fileExists(atPath: mark.path)
            && Self.files.allSatisfy { FileManager.default.fileExists(atPath: folder.appendingPathComponent($0).path) }
    }

    /// Downloads what is missing and loads it once, so the first meeting does not wait for Core ML.
    public func download(progress: @escaping @Sendable (Double) -> Void) async throws {
        _ = try await OfflineDiarizerModels.load(from: directory) { progress($0.fractionCompleted) }
        try Data().write(to: mark)
    }

    public func delete() throws {
        if FileManager.default.fileExists(atPath: directory.path) { try FileManager.default.removeItem(at: directory) }
    }

    /// The turns of a recording in the order of time. They do not overlap.
    public func turns(in recording: URL) async throws -> [SpeakerTurn] {
        var config = OfflineDiarizerConfig.default
        config.postProcessing.exclusiveSegments = true
        let manager = OfflineDiarizerManager(config: config)
        manager.initialize(models: try await OfflineDiarizerModels.load(from: directory))
        let found = try await manager.process(recording).segments.sorted { $0.startTimeSeconds < $1.startTimeSeconds }
        var order: [String: Int] = [:]
        return found.map { segment in
            let speaker = order[segment.speakerId] ?? order.count
            order[segment.speakerId] = speaker
            return SpeakerTurn(speaker: speaker, start: Double(segment.startTimeSeconds), end: Double(segment.endTimeSeconds))
        }
    }
}
