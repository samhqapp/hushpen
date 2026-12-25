import AVFoundation
import XCTest
@testable import Hushpen

final class ReadAloudTests: XCTestCase {
    func testTheCoresSamplesBecomeAPlayableBuffer() throws {
        let format = try XCTUnwrap(AVAudioFormat(standardFormatWithSampleRate: 24_000, channels: 1))
        // 0, 16384, -32768 as little-endian pairs, and half a sample that is left out.
        let buffer = try XCTUnwrap(speechBuffer(pcm: Data([0x00, 0x00, 0x00, 0x40, 0x00, 0x80, 0x01]), format: format))
        XCTAssertEqual(buffer.frameLength, 3)
        let samples = try XCTUnwrap(buffer.floatChannelData)[0]
        XCTAssertEqual([samples[0], samples[1], samples[2]], [0, 0.5, -1])
        XCTAssertNil(speechBuffer(pcm: Data(), format: format))
    }

    func testAStoppedOutputTakesNoMoreSound() throws {
        let output = SpeechOutput { XCTFail("Nothing may play.") }
        output.stop()
        XCTAssertFalse(output.audio(sampleRate: 24_000, pcm: Data([0, 0])))
        try output.finish()
    }
}
