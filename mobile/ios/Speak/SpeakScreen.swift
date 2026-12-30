import AVFoundation
import Observation
import SwiftUI

/// Speaks through iOS and not with the model itself: a Share extension gets too little memory for it. iOS runs the chosen
/// Hushpen voice in the voice extension.
@Observable @MainActor
final class SpeakModel: NSObject, AVSpeechSynthesizerDelegate {
    private(set) var text = ""
    private(set) var loaded = false
    private(set) var speaking = false
    private(set) var paused = false
    /// The Hushpen voice that reads. Nil when an iOS voice has to.
    private(set) var voice: SystemVoice?
    private(set) var notice = ""
    @ObservationIgnored private var synthesizer = AVSpeechSynthesizer()
    @ObservationIgnored private var started = false
    @ObservationIgnored private var check: Task<Void, Never>?

    func speak(_ shared: String) {
        text = shared.trimmingCharacters(in: .whitespacesAndNewlines)
        loaded = true
        play()
    }

    func play() {
        guard !text.isEmpty else { return }
        if paused {
            synthesizer.continueSpeaking()
            return
        }
        guard !speaking else { return }
        notice = ""
        synthesizer = AVSpeechSynthesizer()
        synthesizer.delegate = self
        do {
            try AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio)
            try AVAudioSession.sharedInstance().setActive(true)
        } catch {
            // iOS sometimes refuses the sound of an extension. It can still speak with a session of its own.
            synthesizer.usesApplicationAudioSession = false
        }
        let shared = SystemVoices.read(SystemVoices.root)
        let known = AVSpeechSynthesisVoice.speechVoices()
        let found = shared?.preferred.flatMap { voice in known.first { $0.identifier.hasSuffix(voice.identifier) } }
        voice = found == nil ? nil : shared?.preferred
        let utterance = AVSpeechUtterance(string: text)
        utterance.voice = found
        utterance.rate = min(AVSpeechUtteranceDefaultSpeechRate * Float(shared?.speed ?? 1), AVSpeechUtteranceMaximumSpeechRate)
        speaking = true
        started = false
        synthesizer.speak(utterance)
        check?.cancel()
        check = Task {
            try? await Task.sleep(for: .seconds(8))
            guard !Task.isCancelled, speaking, !started else { return }
            synthesizer.delegate = nil
            synthesizer.stopSpeaking(at: .immediate)
            over()
            notice = "The sound did not start. Try again."
        }
    }

    func pause() { synthesizer.pauseSpeaking(at: .immediate) }

    func stop() {
        check?.cancel()
        synthesizer.stopSpeaking(at: .immediate)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func over() {
        speaking = false
        paused = false
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didStart utterance: AVSpeechUtterance) { Task { @MainActor in started = true } }
    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) { Task { @MainActor in over() } }
    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) { Task { @MainActor in over() } }
    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didPause utterance: AVSpeechUtterance) { Task { @MainActor in paused = true } }
    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didContinue utterance: AVSpeechUtterance) { Task { @MainActor in paused = false } }
}

struct SpeakScreen: View {
    let model: SpeakModel
    let close: () -> Void

    private var plays: Bool { model.speaking && !model.paused }

    var body: some View {
        NavigationStack {
            List {
                if !model.loaded {
                    ProgressView().frame(maxWidth: .infinity).listRowBackground(Color.clear)
                } else if model.text.isEmpty {
                    Text("There is no text to read. Select text and share it again.").foregroundStyle(.secondary)
                } else {
                    Section {
                        Button { plays ? model.pause() : model.play() } label: {
                            Label(plays ? "Pause" : model.paused ? "Continue" : "Play", systemImage: plays ? "pause.fill" : "play.fill")
                        }
                        .accessibilityIdentifier("speak.play")
                    } footer: {
                        Text(source).accessibilityIdentifier("speak.source")
                    }
                    Section { Text(model.text).textSelection(.enabled) }
                }
            }
            .navigationTitle("Speak")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done", action: close).accessibilityIdentifier("speak.done") } }
        }
    }

    private var source: String {
        if !model.notice.isEmpty { return model.notice }
        if let voice = model.voice { return "Hushpen voice: \(voice.name). Choose another one in Hushpen under Settings > Read Aloud." }
        return "This is a voice of iOS. For a Hushpen voice, open Hushpen, go to Settings > Read Aloud and download Phonon."
    }
}
