# Shared phone core

`bash mobile/build-core.sh` builds the Rust phone library and generates Swift
and Kotlin bindings. It installs the four Rust targets and pinned `cargo-ndk`
when missing. Android requires NDK 28.2.13676358 under `ANDROID_HOME`.
iOS requires Xcode on the Mac. The `android`, `ios`, and `bindings` arguments
build one part. Use `check` to check the toolchains.
On Windows run it in Git Bash, for `android` and `bindings`, with
`CARGO_TARGET_DIR` as a path such as `/c/data/hushpen/target`. NeuTTS (below)
does not build there: run `android` in WSL instead, or copy the folder
`mobile/neutts/android` of a Linux, WSL, or Mac build into the target folder first.

Outputs live under `$CARGO_TARGET_DIR/mobile`: Android libraries in
`android/jniLibs`, Swift and Kotlin in `bindings`, and the device/simulator
XCFramework in `ios/HushpenCore.xcframework`. iOS devices use Metal; the iOS
simulator uses CPU. Android uses CPU. QNN and Core ML acceleration of the speech
models remain a later decision.

NeuTTS, a voice model for 9 languages, is a library of its own.
`build-core.sh` builds it from a pinned commit with the scripts of its source:
`libneutts.so` for Android, which also needs JDK 17, make, curl, unzip, zip, and
Python 3, plus clang on Linux, and the dynamic `ios/NeuTTS.xcframework`, which
only the app embeds. Its usage reports are compiled out. The core opens it when
it is needed (`crates/hushpen-tts/src/neutts.rs`). On an iPhone with an A15 or
later the optional Core ML files run parts of it on the Neural Engine. Only the
computer app makes a voice from a recording. A voice that an earlier version made
on the phone stays a folder in the app's own storage, with the recording, its
words, and the voice. The person can use, rename, or delete it. Voices do not
sync between devices and are never uploaded.

Android gets two arm64 libraries. `libhushpen_mobile.so` runs on every chip.
`libhushpen_mobile_arm82.so` needs the dot product and half precision
instructions that most chips have since about 2019. With them a Galaxy Tab S9 FE
transcribes 5 s of speech in 1.6 s instead of 2.2 s. The app picks one when it
starts (`coreFor` in `PhoneApplication.kt`).

Speech, cleanup, and read aloud give each thread the same share of the work, so
one slow core holds up the fast ones. On Android the core uses as many threads
as pay off for the chip's core speeds, at most 4
(`crates/hushpen-mobile/src/threads.rs`). "Speech Threads" in Settings overrides
it for speech.

Call blocking Rust operations from a native worker thread. Cleanup
uses one `SystemCleanup`. It tries the native `SystemLlm`
callback first, then the selected downloaded model when the system model is
unavailable. Local cleanup runs the desktop llama.cpp worker on a thread,
with the same core profiles, prompts, and output checks. Missing models,
low memory, failures, and timeouts keep the rule-cleaned text.
Phone apps, keyboard extensions, and release packages are separate builds.

Both apps pass reported physical RAM to the core phone catalog. A speech model
is offered when that RAM is at least 3 times its catalog peak memory, so a
6 GB phone, which reports about 5.5 GB, gets every phone speech model. The
list, the default (`PHONE_SPEECH_DEFAULT`), and the gates are in
`hushpen-core/src/catalog.rs`. Kirinki Edit and S1-mini cleanup need 4 GB.
The recommended speech model is a TinyASR pack. There is one pack for each group
of languages, named `tinyasr-<first language>`. Both apps give the core the
languages of the phone, and Android puts the chosen dictation language first
(`setLanguages`). The first language that a pack has decides, else it is
`tinyasr-en`. A saved model always stays in use. The Models page shows the other
packs behind one row. On Android the language list has the languages of every
downloaded pack, and choosing one changes the pack.
Downloads reuse `assets/models.json` files and checksums. Local cleanup
checks current free app memory before loading and unloads after each job.
The iOS keyboard still loads no model.

Phone RAM gates still need phone measurements. Desktop memory figures supply
the current free-memory checks; they do not prove a phone's peak usage.
No increased-memory-limit entitlement is enabled without that evidence.

`bash mobile/tests/build-core.sh` checks the build commands without compiling.
The headless Swift smoke test is `mobile/tests/ffi.swift`. Compile it with the
generated `HushpenCore.swift`, the generated header directory, and
`-L "$CARGO_TARGET_DIR/debug" -lhushpen_mobile -lc++`. Pass a scratch folder
to the executable. It checks catalog, dictation, callbacks, and detector setup.

## Android app

`mobile/android` builds the Android app and input method. Install JDK 17 and
Android SDK 36. The minimum is Android 10 (API 29). Set `HUSHPEN_ROOT` to the
directory for build output, then build the core and run these commands.

```sh
export ANDROID_HOME=/path/to/Android/sdk
export HUSHPEN_MOBILE_CORE="$HUSHPEN_ROOT/target/macos-arm64/mobile"
export HUSHPEN_ANDROID_BUILD_DIR="$HUSHPEN_ROOT/android-build"
cd mobile/android
./gradlew testDebugUnitTest assembleDebug assembleDebugAndroidTest
```

Gradle output and the project cache use `HUSHPEN_ANDROID_BUILD_DIR`. Keep
`GRADLE_USER_HOME` and Android AVD storage on the data drive. The app stores
models, settings, pairing keys, and session audio in its private Android
sandbox. Backup is off. The look follows iOS: colors, type and controls are in
`ui/`, the pages in `screens/`, the keyboard in `ime/`. Sizes and colors were
measured from iOS 27 on an iPhone 17 and an iPad Pro 11-inch.
The phone never serves models to other devices. It can use a paired computer's
model: `RemoteClient` in Rust and `RemoteScreen` in the app.

The keyboard follows the iOS layout and feel: the iPhone's keys on a phone, the
iPad's keys on a tablet. Its options live in Settings and in the `phone`
preferences as `KeyboardPrefs` (`ime/KeyboardContract.kt`).
When the keyboard opens it loads the selected speech model on a worker thread,
unless the field is a password or the microphone is not allowed. Loaded means
that the whole model file is in memory: the core reads it in before it answers,
so the first dictation does not wait for the storage. The model stays loaded
for the chosen minutes after the keyboard closes and is released at once on low
memory.

Notes (`notes/`) are recordings of up to two hours: a thought, or a meeting. The
app writes a note to its database before the first sound, records in a
microphone foreground service, and turns one recording after the other into
text. It reads them in parts of at most 20 seconds that end at a pause, so a
dictation from the keyboard can go first (`SpeechTurns.kt`): the part it stops is
read again after it. A recording that was cut off is picked up at the next start.
New sound is written through to the disk every 10 seconds, so a phone that turns
off loses only the last seconds.
One foreground service (`RecordingService.kt`) runs from the first sound to the
last word, so neither the recording nor its transcription stops when another app
is in front. Its notice can pause, resume, and stop the recording. A pause lets
go of the microphone and goes on in the same file. The service has the type
`microphone` while it records and `dataSync` while it transcribes. It must not
end between the two: Android 12 and later let no app start such a service from
the background. Android 15 and later allow `dataSync` six hours a day in the
background. What is left then is done while the app is open, or at its next start.
Notes are also offered from the dictations that read like one, such as "remind me
to" (`NoteFinder.kt`: rules on the device, English only). Nothing becomes a note
without a tap on Keep.

Speaker labels need one more model, which the person gets from a meeting's page:
NVIDIA Nemotron 3 Diarization (109 MB), which tells up to 8 voices apart. It runs
in transcribe.cpp, a library of its own that `build-core.sh` builds from a pinned
commit and the core opens when it is needed (`crates/hushpen-tts/src/diarize.rs`).
The recording is heard as a stream, so its length does not change the memory it
needs. The model misses some short and quiet speech, so the words between two
turns go to the person who spoke before (`notes/SpeakerStretches.kt`). Without
the model, or when it fails, a meeting is plain text. `crates/hushpen-tts/tests/speakers.rs` runs the
real model.

`ScreensTest` lays out and draws Home, the notes and the first launch on the
build machine: phone, tablet, Light, Dark, and large text. The pictures are in
`app/outputs/screens` of the build folder.

The GIF search asks KLIPY from the phone, through Rust
(`crates/hushpen-mobile/src/gifs.rs`). Set `HUSHPEN_KLIPY_KEY` to an app key
from [KLIPY's Partner Panel](https://docs.klipy.com/getting-started) when you
build. Without a key the keyboard and Settings do not show the search. With one
it stays off until the user turns it on. KLIPY does not allow keeping its
pictures: they stay in memory and go when the keyboard closes. Only a GIF that
is sent becomes a file, for ten minutes, because the other app reads it there.

Selected text is cleaned in parts of up to 300 characters (`clean_parts` in
`crates/hushpen-mobile/src/clean_pieces.rs`), and the keyboard puts each one in
its place (`ime/clean_parts.kt`). To see how long the parts take on a phone:

```sh
adb logcat -s Hushpen:I
```

The lines have the times, lengths, tokens and threads, never the text.

Other apps reach the voices in two ways (`speak/`). "Speak with Hushpen" is in the
menu that Android shows over selected text (`ACTION_PROCESS_TEXT`). An app with a
menu of its own may not show it. `HushpenSpeechService` is a text-to-speech engine
that the person can choose in Android's settings. It uses the voice of Read Aloud
when that speaks the asked language, and works without a network. Without a
downloaded voice the other app gets `ERROR_NOT_INSTALLED_YET` (on Android 10 and
11 an error without a code). The engine cannot
speak before the first unlock after a restart, because the voices are in storage
that Android keeps locked until then.

`mobile/android/device_tests.sh <ggml-base-q5_1.bin>` runs every device test on
the running emulator. It installs the debug app new and adds the pinned Whisper
Base Q5 model and the spoken clip from the engine's fixtures. Tests verify the
model through Rust. They enable and select the IME, drive default keyboard
controls, run real speech, and check undo and input changes. The app reads the
clip in place of the microphone, only in debug builds. To run the tests on
GitHub on Android 10 and Android 17, dispatch `ci.yml` with `suite=android`.

`PhoneModelsTest` checks the physical-RAM catalog without extra model fixtures.
Its cleanup and selection-restart tests require
`-Pandroid.testInstrumentationRunnerArguments.phoneModelFixtures=true` and the
pinned files under `files/hushpen/models/llm` or `files/hushpen/models/whisper`.
Run each measurement separately to keep the process memory peak independent.
The test reports latency, sampled peak RSS, process high-water RSS, and PSS.
Qwen measurements require at least 8 GB of reported physical RAM.

ML Kit Prompt cleanup is off by default. It uses an already available
system model while the app is in front. A keyboard cannot remove
[ML Kit's background restriction](https://developers.google.com/ml-kit/genai#background_usage).
When native cleanup is unavailable, the selected downloaded cleanup model
can run in the keyboard. Otherwise, Rust rules clean the text.
Android blocks platform SDK HTTP and HTTPS traffic, including ML Kit metric
uploads. Rust owns approved downloads and paired connections. Android's
[network policy](https://developer.android.com/privacy-and-security/security-config)
applies in debug and release builds; neither build trusts a platform TLS CA.

`./gradlew assembleRelease` makes the release APK. Gradle can sign it when
`HUSHPEN_ANDROID_KEYSTORE`, `HUSHPEN_ANDROID_STORE_PASSWORD`, and
`HUSHPEN_ANDROID_KEY_PASSWORD` are set. The alias defaults to `hushpen`.
Alternatively, sign the unsigned output with Android's `apksigner`, using
`--ks-pass file:<password-file>`. Omit `--key-pass` when both passwords match.
The signing key and its password are kept outside this repository.
Never commit or replace them. Release CI reads the existing key through
the three Android secrets described in [the release guide](../docs/building.md#phone-and-host-release-files).

## iOS app

`mobile/ios` requires Xcode, XcodeGen 2.44 or later, and iOS 26 or later.
Generate the project from `project.yml`; do not commit generated projects or plists.

```sh
bash mobile/build-core.sh ios
bash mobile/ios/generate.sh
xcodebuild build-for-testing -project mobile/ios/Hushpen.xcodeproj \
  -scheme Hushpen -destination 'platform=iOS Simulator,name=iPhone 18 Pro,OS=27.0' \
  -derivedDataPath "$AGENT_DATA_DIR/hushpen/ios-build/DerivedData" \
  -jobs 2 CODE_SIGN_IDENTITY=-
```

On this Mac, Askama's binding generator cannot resolve its templates through
the symlinked default Cargo registry. For core generation, use the existing
real-path Cargo home with
`CARGO_HOME="$HUSHPEN_ROOT/cargo-home"`.
Do not change the shared cache configuration.

Keep simulator data on the data drive, on an APFS volume with ownership enabled.
An APFS sparse disk image stored there can provide ownership without changing
the main drive's settings. A device set on a volume with ownership disabled
can fail creation with Cocoa error 513 or EPERM. The app needs microphone
permission.

The keyboard draws Apple's iPhone and iPad boards. Their measures are in
`Shared/KeyboardLayout.swift`, the fingers in `Shared/KeyTouch.swift`, and the
typing rules in `Shared/TypingRules.swift` and `Shared/WordSuggestions.swift`.
The keys never move, but the edge of a letter that cannot follow types the
likely letter beside it (`Shared/KeyTargets.swift`). Words come from a list of
common words and iOS's own spelling dictionary. Set `HUSHPEN_KLIPY_KEY` when
you run `generate.sh` to build the GIF search in; without it nothing of the
search shows, and with it the search stays off until the user turns it on.

The app keeps voice notes and meetings in `notes/<id>/` in its data folder,
outside backups. A recording becomes text in parts of at most a minute while
the app is in front. Speaker labels run on the device with
[FluidAudio](https://github.com/FluidInference/FluidAudio), in the small package
`mobile/ios/Speakers`, after the user downloads a 22 MB model.

For flow UI tests, install the debug app and `HushpenKeyboardTestHost.app`
from the build products on the same simulator. Copy `speech-short.wav` to
the app's `Documents/flow-test.wav` and the pinned Base Q5 model to
`Documents/ggml-base-q5_1.bin`. Find the app container with
`xcrun simctl get_app_container <simulator-id> com.mandalsuraj.hushpen data`.
Grant the isolated simulator's microphone permission with
`xcrun simctl privacy <simulator-id> grant microphone com.mandalsuraj.hushpen`.
The tests verify and select the model through Rust, enable the keyboard with
Full Access through Settings, and drive cold-launch dictation, insertion,
undo, cancellation, and field changes. `AppUITests` records voice notes and
meetings from the same WAV file, or from `Documents/meeting-test.wav`. Pass
`-onboarded YES` to start behind the first steps.

```sh
xcodebuild test-without-building -project mobile/ios/Hushpen.xcodeproj \
  -scheme Hushpen -destination 'platform=iOS Simulator,name=iPhone 18 Pro,OS=27.0' \
  -derivedDataPath "$AGENT_DATA_DIR/hushpen/ios-build/DerivedData" \
  -parallel-testing-enabled NO -test-timeouts-enabled YES \
  -collect-test-diagnostics never \
  -default-test-execution-time-allowance 240 CODE_SIGN_IDENTITY=-
```

For prepared products, replace `-project`, `-scheme`, and `-derivedDataPath`
with `-xctestrun <products.xctestrun>`. Boot the owned simulator with
`xcrun simctl boot <simulator-id>`; no Simulator window is needed.
Disabling verbose diagnostics avoids a stalled system diagnostic collection
after a failed test. Test assertions and result bundles remain enabled.

`PhoneMeasurements` skips when its pinned weights are absent. Stage them in
the app's `Documents/PhoneMeasurements/models/llm` or `models/whisper` folder.
Run each method alone with `-only-testing:HushpenTests/PhoneMeasurements/<method>`
in a fresh test process. Each method reports elapsed time and process peak RSS;
running several methods together mixes their memory peaks. Simulator RAM
overrides test catalog selection, not a physical iPhone's memory limit.

`StoreShotsUITests` takes the App Store screenshots from a real run: stage the
simulator as above (a 16 kHz mono `flow-test.wav` of the sentence to dictate),
boot it with `xcrun simctl status_bar <id> override --time 9:41 --batteryState
charged --batteryLevel 100`, light appearance, and no Simulator window. Run
`test1EnableKeyboard`, `test2MessagesDictation`, `test3Screens`, and
`test4LiveActivity` with `-only-testing` and
`TEST_RUNNER_HUSHPEN_SHOTS_DIR=<folder>`. The tests skip without that variable.
Use an iPhone 17 Pro Max (1320 by 2868) and an iPad Pro 13-inch M5 (2064 by 2752).

The WAV hook exists only in debug builds. The extension links no Rust model
engine and never records. It starts a flow through the app's session URL.
Recording can continue after the user returns to the keyboard. The keyboard
sends session-scoped stop and cancel commands through the App Group and
Darwin notifications. It receives changes only while visible. While a dictation
runs it also looks once a second, because a notification can get lost. The app
sends its loudness, or a sign once a second while it makes text; after 8 seconds
without one the keyboard ends the dictation and says that the app was closed.

iOS lets no keyboard record and gives an app no way back to the app before it,
so the first dictation opens Hushpen and the page asks for one swipe. After that
the app keeps one audio engine running (`App/Microphone.swift`) and a dictation
only adds a file to it. When the keyboard asks and gets no answer in 0.9 seconds,
the same tap opens the app.
The keyboard inserts finished text by itself at the cursor the field has then,
so typing while the app transcribes does not cancel it. It consumes the result
once before inserting. iOS reports no result for an insert, so the keyboard
checks that the text around the cursor changed. Some hosts, such as Messages,
edit the field without telling the keyboard, so after one second without a
change it moves the cursor one character left and back to make the host send
its real text. Only a fresh reading that is still unchanged after three
seconds copies the text and shows a paste failure. Results expire after ten minutes.
Typing or moving the cursor withdraws undo.

The app finds its keyboard in iOS's list of switched-on keyboards
(`AppleKeyboards`, which Apple does not document) and asks
`UIInputViewController` about Full Access (`Shared/KeyboardStatus.swift`).
Apple promises neither to an app, so the sign that the keyboard leaves in the
App Group each time it runs counts too, for one day.

Cleanup is off by default and uses the available on-device
[Foundation Models system model](https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel).
Without Foundation Models, the selected downloaded cleanup model runs in
the app. Missing models, low memory, or failed cleanup keep Rust's rule-cleaned text.
The scheme archives the app and embedded keyboard in Release, with debug
symbols. See [the archive and upload guide](../docs/building.md#ios-archive-and-owner-upload)
for the unsigned archive check and the owner's App Store Connect steps.

## Idle work

Both keyboards use the Rust dictation deadline instead of repeated ticks.
Android cancels its deadline and releases local capture on hide. The speech
model stays for the minutes chosen in the keyboard settings; a low-memory
callback releases it at once.

iOS opens its audio session with the first dictation and keeps it open for the
time chosen under "Keep microphone ready": 5 minutes by default, 15, 60 or off.
Nothing is recorded meanwhile, and the next dictation starts from the keyboard
without opening the app. Every dictation and typing with the keyboard starts the
time again. The session mixes with other apps and allows vibration; without that,
iOS mutes the vibration of every keyboard while a microphone is open.
The keyboard vibrates through Core Haptics (`Keyboard/KeyHaptics.swift`), because
iOS 27.3 drops the `UIFeedbackGenerator` taps of a keyboard extension on an iPhone.
The strength of each kind of key is in `Shared/HapticStrength.swift`.
ActivityKit lifecycle logic
tracks the active flow and ends at completion, cancellation, failure, or expiry.
The embedded ActivityConfiguration widget defines its display. Display on a
physical phone remains unverified.
A [Live Activity](https://developer.apple.com/documentation/ActivityKit/displaying-live-data-with-live-activities)
does not grant background execution. Real background recording uses the audio
mode; processing uses a finite background task. Without the
ready microphone, a new flow uses the app URL again.

In-process and selected remote workers send no idle pings. Active jobs retain
their watchdog.
Unix encrypted streams use blocking socket waits; Windows retains cancellation
polling. Authentication, worker selection, uploads, and partial encrypted
packets keep their time limits. Hosts check changed network interfaces every
five minutes, which can delay advertising on a new network. Query responses and protocol announcements remain.
Linux memory checks run only for the low-memory unload rule and back off from
30 seconds to five minutes. Selected model unload deadlines remain unchanged.
