import SwiftUI

/// The first steps: the microphone, the keyboard, a speech model, and a first dictation. Every step can wait.
struct OnboardingScreen: View {
    enum Step: Int, CaseIterable { case welcome, microphone, keyboard, model, practice }

    let onboarding: OnboardingModel
    let models: ModelsModel
    let finish: () -> Void
    @State private var step = Step.welcome
    @State private var text = ""
    @FocusState private var typing: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var phase

    private var speech: Model? {
        let all = models.models.filter { $0.kind == .speech }
        return all.first { $0.id == models.selectedModel && $0.status == .ready } ?? all.first(where: \.recommended)
    }
    private var downloading: Bool { models.downloading != nil }
    private var canPractice: Bool { onboarding.setupDone && models.speechReady }

    var body: some View {
        VStack(spacing: 0) {
            top
            ScrollView {
                page
                    .padding(.horizontal, 28)
                    .padding(.top, step == .practice ? 12 : 48)
                    .padding(.bottom, 24)
                    .frame(maxWidth: 520)
                    .frame(maxWidth: .infinity)
                    .id(step)
                    .transition(reduceMotion ? .opacity : .asymmetric(insertion: .offset(x: 40).combined(with: .opacity), removal: .offset(x: -40).combined(with: .opacity)))
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollDismissesKeyboard(.never)
            buttons
        }
        .background(Color(.systemBackground))
        .onChange(of: phase) { _, phase in if phase == .active { onboarding.refresh() } }
        .task { await models.refresh() }
    }

    /// How far along, and the way back.
    private var top: some View {
        HStack {
            ZStack {
                if step != .welcome {
                    Button { go(-1) } label: { Image(systemName: "chevron.left").font(.headline).frame(width: 44, height: 44).contentShape(Rectangle()) }
                        .accessibilityLabel("Back")
                }
            }
            .frame(width: 44, height: 44)
            Spacer()
            HStack(spacing: 6) {
                ForEach(Step.allCases, id: \.self) { each in
                    Capsule()
                        .fill(each.rawValue <= step.rawValue ? AnyShapeStyle(.tint) : AnyShapeStyle(Color(.tertiarySystemFill)))
                        .frame(width: each == step ? 22 : 8, height: 8)
                }
            }
            .accessibilityElement()
            .accessibilityLabel("Step \(step.rawValue + 1) of \(Step.allCases.count)")
            Spacer()
            Color.clear.frame(width: 44, height: 44)
        }
        .padding(.horizontal, 12)
    }

    @ViewBuilder private var page: some View {
        switch step {
        case .welcome:
            VStack(spacing: 32) {
                hero("waveform", "Welcome to Hushpen", "Speak instead of typing, in every app.")
                VStack(alignment: .leading, spacing: 22) {
                    point("keyboard", "A keyboard with a voice", "Tap the blue button, speak, and the text appears where you type.")
                    point("person.2", "Notes and meetings", "Record a thought or a whole meeting and read it afterwards.")
                    point("lock", "On this \(deviceKind)", "Your speech becomes text here. No account, no server.")
                }
            }
        case .microphone:
            VStack(spacing: 32) {
                hero("mic", "Let Hushpen hear you", "The microphone is on only while you dictate or record. iOS shows an orange dot whenever it is.")
                if onboarding.microphoneGranted { done("The microphone is allowed.") }
                if onboarding.microphone == "Denied" { NoticeRow(text: "The microphone is off for Hushpen. You can allow it in Settings.") }
            }
        case .keyboard:
            VStack(spacing: 28) {
                hero("keyboard", "Add the keyboard", "Full Access lets the keyboard get your text from the app. Hushpen does not save what you type.")
                VStack(alignment: .leading, spacing: 0) {
                    todo("Open Settings, then Keyboards", done: onboarding.keyboardAdded)
                    Divider().padding(.leading, 40)
                    todo("Turn on Hushpen", done: onboarding.keyboardAdded)
                    Divider().padding(.leading, 40)
                    todo("Turn on Allow Full Access", done: onboarding.fullAccess)
                }
                .padding(.horizontal, 16)
                .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 24, style: .continuous))
            }
        case .model:
            VStack(spacing: 32) {
                hero("arrow.down.circle", "Get a speech model", "It turns your speech into text on this \(deviceKind). You download it once.")
                modelCard
                if !models.notice.isEmpty { NoticeRow(text: models.notice) }
            }
        case .practice:
            if canPractice {
                VStack(alignment: .leading, spacing: 16) {
                    Text("Try it").font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                    Text("Hold the globe key and choose Hushpen. Then tap the blue button and say something.")
                        .foregroundStyle(.secondary)
                    TextField("Your words appear here", text: $text, axis: .vertical)
                        .lineLimit(3...6)
                        .font(.title3)
                        .focused($typing)
                        .padding(16)
                        .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                        .accessibilityIdentifier("onboarding.field")
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .onAppear { typing = true }
            } else {
                VStack(spacing: 32) {
                    hero("hand.thumbsup", downloading ? "Almost there" : "You can finish later", downloading
                        ? "The speech model is still downloading. Keep Hushpen open until it is done."
                        : "Home shows what is still missing.")
                    if downloading { modelCard }
                }
            }
        }
    }

    // MARK: Pieces

    private func hero(_ symbol: String, _ title: String, _ detail: String) -> some View {
        VStack(spacing: 14) {
            Image(systemName: symbol)
                .font(.system(size: 60, weight: .regular))
                .foregroundStyle(.tint)
                .frame(height: 84)
                .accessibilityHidden(true)
            Text(title).font(.largeTitle.bold()).multilineTextAlignment(.center).accessibilityAddTraits(.isHeader)
            Text(detail).font(.body).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
    }

    private func point(_ symbol: String, _ title: String, _ detail: String) -> some View {
        HStack(alignment: .top, spacing: 16) {
            Image(systemName: symbol).font(.title2).foregroundStyle(.tint).frame(width: 36).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.headline)
                Text(detail).font(.subheadline).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private func todo(_ text: String, done: Bool) -> some View {
        HStack(spacing: 14) {
            Image(systemName: done ? "checkmark.circle.fill" : "circle")
                .font(.title3)
                .foregroundStyle(done ? Color.green : Color(.tertiaryLabel))
                .contentTransition(.symbolEffect(.replace))
                .frame(width: 26)
            Text(text)
            Spacer(minLength: 0)
        }
        .frame(minHeight: 52)
        .accessibilityElement(children: .combine)
        .accessibilityValue(done ? "Done" : "Not done")
    }

    private func done(_ text: String) -> some View {
        Label { Text(text) } icon: { Image(systemName: "checkmark.circle.fill").foregroundStyle(.green) }
    }

    @ViewBuilder private var modelCard: some View {
        if let speech {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text(speech.name).font(.headline)
                    Spacer(minLength: 8)
                    if speech.status == .ready { ReadyMark() } else { Text(sizeLabel(speech.bytes)).foregroundStyle(.secondary) }
                }
                Text(speechPurpose(speech)).font(.subheadline).foregroundStyle(.secondary)
                if models.downloading == speech.id {
                    ProgressView(value: models.verifying || models.total == 0 ? nil : Double(models.progress) / Double(models.total))
                    Text(models.verifying ? "Checking the file" : "\(sizeLabel(models.progress)) of \(sizeLabel(models.total))")
                        .font(.footnote.monospacedDigit()).foregroundStyle(.secondary)
                }
            }
            .padding(16)
            .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 24, style: .continuous))
        }
    }

    // MARK: Buttons

    /// The large button does what the step is about. Once that is done it goes on.
    private var main: (title: String, perform: () -> Void) {
        switch step {
        case .welcome: ("Get Started", { go(1) })
        case .microphone where onboarding.microphone == "Not requested": ("Allow Microphone", { Task { await onboarding.requestMicrophone(); if onboarding.microphoneGranted { go(1) } } })
        case .microphone where !onboarding.microphoneGranted: ("Open Settings", onboarding.openSettings)
        case .keyboard where !onboarding.keyboardReady: ("Open Settings", onboarding.openSettings)
        case .model where !models.speechReady && !downloading && speech != nil: ("Download", { if let speech { Task { await models.download(speech.id) } } })
        case .practice: ("Done", finish)
        default: ("Continue", { go(1) })
        }
    }

    private var skippable: Bool { step != .welcome && step != .practice && main.title != "Continue" }

    private var buttons: some View {
        VStack(spacing: 4) {
            Button(action: main.perform) { Text(main.title).font(.headline).frame(maxWidth: .infinity) }
                .buttonStyle(.glassProminent)
                .controlSize(.large)
                .accessibilityIdentifier("onboarding.next")
            // Keeps its place when it goes, so the large button never moves.
            ZStack {
                if skippable {
                    Button { go(1) } label: { Text("Not Now").frame(minWidth: 120, minHeight: 44).contentShape(Rectangle()) }
                        .accessibilityIdentifier("onboarding.skip")
                }
            }
            .frame(minHeight: 44)
        }
        .padding(.horizontal, 28)
        .padding(.top, 8)
        .padding(.bottom, 4)
        .frame(maxWidth: 520)
    }

    private func go(_ by: Int) {
        guard let next = Step(rawValue: step.rawValue + by) else { return }
        typing = false
        withAnimation(.snappy(duration: 0.3)) { step = next }
    }
}
