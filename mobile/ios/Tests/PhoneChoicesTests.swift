import Foundation
import XCTest
@testable import Hushpen

final class PhoneChoicesTests: XCTestCase {
    private let builtIns = [Preset(id: "general", name: "General", prompt: "Tidy"), Preset(id: "email", name: "Email", prompt: "Mail")]

    func testSettingsFromTheFirstReleaseStillRead() throws {
        let old = Data(#"{"speechModel":"base-q5_1","cleanup":true}"#.utf8)
        let settings = try JSONDecoder().decode(PhoneSettings.self, from: old)
        XCTAssertEqual(settings.speechModel, "base-q5_1")
        XCTAssertEqual(settings.presetID, "general")
        XCTAssertNil(settings.server)
        XCTAssertNil(settings.computer)
    }

    func testPresetsKeepChangesAndAPresetOfOnesOwnRunsAsGeneral() throws {
        var settings = PhoneSettings()
        let valid: (String) -> Bool = { !$0.isEmpty }
        try settings.keep(Preset(id: "email", name: "Email", prompt: " Short mail "), builtIns: builtIns, valid: valid)
        settings.preset = "email"
        XCTAssertEqual(settings.plan(builtIns: builtIns).profile, "email")
        XCTAssertEqual(settings.plan(builtIns: builtIns).prompt, "Short mail")

        try settings.keep(Preset(id: "", name: "Replies", prompt: "Be brief"), builtIns: builtIns, valid: valid)
        let own = try XCTUnwrap(settings.ownPresets?.first)
        settings.preset = own.id
        XCTAssertEqual(settings.plan(builtIns: builtIns).profile, "general")
        XCTAssertEqual(settings.plan(builtIns: builtIns).prompt, "Be brief")
        XCTAssertEqual(settings.presets(builtIns: builtIns).map(\.name), ["General", "Email", "Replies"])

        XCTAssertThrowsError(try settings.keep(Preset(id: "", name: " ", prompt: "x"), builtIns: builtIns, valid: valid))
        XCTAssertThrowsError(try settings.keep(Preset(id: "", name: "Empty", prompt: "  "), builtIns: builtIns, valid: valid))

        settings.drop(preset: own.id)
        XCTAssertEqual(settings.presetID, "general")
        settings.drop(preset: "email")
        XCTAssertEqual(settings.presets(builtIns: builtIns)[1].prompt, "Mail")
    }

    func testAServerWorksOnlyWhenSwitchedOnAndComplete() {
        var server = ServerChoice(url: " https://example.com/v1 ", speechModel: " whisper ", usesSpeech: true).trimmed
        XCTAssertEqual(server.url, "https://example.com/v1")
        XCTAssertEqual(server.speech, "whisper")
        XCTAssertNil(server.cleanup)
        server.usesSpeech = false
        XCTAssertNil(server.speech)
    }

    func testTheRecordingOfAVoiceStaysOnThePhone() {
        var settings = PhoneSettings()
        settings.speechModel = "base-q5_1"
        settings.server = ServerChoice(url: "https://example.com/v1", speechModel: "whisper", usesSpeech: true)
        settings.computer = ComputerChoice(speech: "a", cleanup: nil)
        XCTAssertNil(settings.onThisPhone.server)
        XCTAssertNil(settings.onThisPhone.computer)
        XCTAssertEqual(settings.onThisPhone.speechModel, "base-q5_1")
    }

    func testForgettingAComputerTakesItOutOfBothParts() {
        let choice = ComputerChoice(speech: "a", cleanup: "b")
        XCTAssertEqual(choice.without("a"), ComputerChoice(speech: nil, cleanup: "b"))
        XCTAssertEqual(choice.without("b"), ComputerChoice(speech: "a", cleanup: nil))
    }
}
