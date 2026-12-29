# Build Hushpen from source

Hushpen is written in Rust. The window uses GPUI, and the speech engine runs whisper.cpp in a child process. The whisper.cpp source is vendored, so there are no submodules.

## What you need

- Rust 1.99. The file `rust-toolchain.toml` picks it, and rustup installs it for you.
- CMake, a C and C++ compiler, and Clang with libclang.
- Read access to the private Git dependency `samhq-telemetry-rs`. Cargo fetches it when it resolves the workspace dependencies.

On a Mac, run `xcode-select --install`, then `brew install cmake`.

On Debian and Ubuntu 24.04:

```sh
sudo apt install build-essential clang libclang-dev cmake pkg-config \
  libfontconfig-dev libfreetype-dev libwayland-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libx11-dev libx11-xcb-dev libxcb1-dev libxcb-xkb-dev \
  libxi-dev libxrandr-dev libssl-dev libzstd-dev libasound2-dev \
  libvulkan-dev libdbus-1-dev libgtk-3-dev libxdo-dev \
  libayatana-appindicator3-dev libxtst-dev libxcb-xinput-dev \
  libxcb-xtest0-dev libxcb-randr0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libpulse-dev
```

## Build

```sh
git clone https://github.com/samhqapp/hushpen.git
cd hushpen
cargo build --release --locked -p hushpen-app -p hushpen-engine -p hushpen-llm -p hushpen-tts
cp assets/ggml-silero-v5.1.2.bin "${CARGO_TARGET_DIR:-target}/release/"
```

The first build compiles whisper.cpp and llama.cpp, and takes several minutes.

You get four programs in `target/release` by default, or in `$CARGO_TARGET_DIR/release` if you set that variable. Keep `hushpen`, `hushpen-asr` (the speech engine), `hushpen-llm` (the local AI cleanup model), and `hushpen-tts` (the voices for Read aloud) in one folder with the small `ggml-silero-v5.1.2.bin` speech detector beside them. `hushpen` starts the other three from there.

Read aloud with the Kokoro voice also needs the sherpa-onnx libraries next to `hushpen-tts` (in `Contents/Frameworks` of an `.app`), the NeuTTS voices need the NeuTTS library there, and the speaker labels of a meeting need the transcribe.cpp libraries. One command fetches the pinned, checksummed copies of all three (on Linux it unpacks one with Python 3):

```sh
cargo xtask tts-runtime --dir "${CARGO_TARGET_DIR:-target}/release"
```

To keep build output out of the clone, set `CARGO_TARGET_DIR` to a folder outside it:

```sh
export CARGO_TARGET_DIR="$HOME/.cache/hushpen-target"
```

## Run the tests

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Warnings count as errors. To run every check in one step (format, the two-binary check, clippy, tests, `cargo deny`, and the network audit), install `cargo-deny` (`cargo install cargo-deny --locked`), set `CARGO_TARGET_DIR` outside the clone, and run:

```sh
cargo xtask gate
```

The unit and component tests open no window and need no models. The tests that run the real speech engine, and the pixel tests, are opt-in. The Linux end-to-end tests run in the containers under `harness/`. See `harness/README.md`.

Core tests exercise macOS, Linux, and Windows policy on every host. They cover
platform defaults, model downloads and defaults, updater states, flow-bar
results, and microphone session rules without native services.
Permission-check tests supply each OS and its live facts. They cover blocking
microphone checks, macOS grants, Windows hook retry, and Linux session limits.

## Windows build checks

Windows builds and unit tests run on GitHub Actions with the `windows-2025`
runner. Select `targets=windows-x64` and `suite=gate` in `ci.yml`. The runner
uses MSVC, CMake, and LLVM/libclang. Native C dependencies prevent checking
this target from macOS. The four programs end in `.exe`.

The MSVC linker embeds the Common Controls 6 dependency for the native window
subclasses, including test programs. See [manifest dependencies](https://learn.microsoft.com/en-us/cpp/build/reference/manifestdependency-specify-manifest-dependencies).

All programs link the Visual C++ runtime statically (`+crt-static` in
`.cargo/config.toml`), because Windows does not include it. `package-verify`
refuses a program that still needs the redistributable.

`vendor/gpui-pre-windows` is the crates.io release with these changes, each
marked `Hushpen patch` in the source:

- The display thread sleeps while no window has something to draw. Without that
  a still window uses about 3% of one CPU core.
- `start_window_move` moves the window. The release does nothing there, so a
  window with its own title bar stays where it is.
- A pop-up opens without a window frame, which cut 16 pixels off its width.
- A see-through window asks Windows for no accent color behind it, and its soft
  layers blend instead of adding up.
- A GPU comes before a CPU drawing driver, and the log names the one in use.
- A minimized window keeps drawing after it comes back, at its new size.
- A reset of the graphics driver no longer locks the app.
- A window that opens hidden has its place and size from the start.

Remove the copy when GPUI does all of this itself.

Inference defaults to CPU, with `GGML_NATIVE=OFF` and an AVX2/FMA/F16C/BMI2
baseline. Setup and the app both say so on a processor without AVX2. The `vulkan` feature in the engine and LLM crates is optional and
off by default. Windows supports Unload; it does not support Move to disk.

Fetch the pinned Windows speech DLLs with:

```sh
cargo xtask tts-runtime --target windows-x64 --dir target/debug
```

Keep every DLL beside `hushpen-tts.exe`: `sherpa-onnx-c-api.dll`,
`onnxruntime.dll`, `onnxruntime_providers_shared.dll`, and `neutts.dll` for Read
aloud, and `transcribe.dll` with the `ggml*.dll` files for speaker labels. Downloads verify
the archive and each DLL by size and SHA-256. The speaker DLLs need the Visual
C++ runtime; where it is missing, Models offers no speaker model and meetings
compare the voices by their sound.

Windows stores data in the roaming AppData known folder under `Hushpen`.
`HUSHPEN_DATA_DIR` and the saved folder choice still override it. API service
keys and the single-instance pipe allow only the current user. Text for an
app with higher privileges stays on the clipboard with an administrator
notice. A green runner proves builds and unit tests, not interactive
behavior on Windows hardware.

Onboarding and Settings show Microphone, Admin apps, and Shortcuts in other apps.
Microphone consent reads the current user's privacy settings, including
desktop-app access. Open Settings opens `ms-settings:privacy-microphone`.
The hook row offers Retry when shortcuts in other apps are unavailable. Only microphone
readiness blocks Continue on Windows.

## Notes, calls, and speakers

The rules live in `hushpen-core` with no system calls, so every platform can use them:

- `notes` decides whether a transcript is a note. It runs before any cleanup and answers "type
  it" whenever it is unsure. `tests/golden/note_ordinary.txt` holds 1,000 ordinary sentences;
  the test fails if one of them becomes a note at any level. A model of AI cleanup that follows
  instructions may take back the offer to keep unsure words. It never saves a note.
- `meeting` decides when to offer a recording. It gets one `Snapshot` a second: the programs
  that hold the microphone. A new platform implements `hushpen_core::meeting::Probe`.
- `speakers` finds the talk in a track and groups it by voice, with no model file. It keeps no
  voice print. On a computer with the speaker model downloaded, the app asks
  `hushpen-tts --speakers <model> <recording>` who speaks when instead, and falls back to this
  grouping when that fails. The library the model runs in brings its own ggml, so it lives in
  that process and never in one with whisper.cpp.

A recorded call is two files, the microphone and the sound of the call app, so "You" and "Them"
are known before any grouping.

| System | Who uses the microphone | Sound of the call |
| --- | --- | --- |
| Windows | WASAPI sessions | The call program, or the whole output without Hushpen's own sounds |
| Linux with PipeWire or PulseAudio | `pw-dump`, or else the PulseAudio server | The one stream of the call program, or the whole output |
| macOS 14.6 and later | Core Audio process objects | The whole output without Hushpen's own sounds (process tap) |

Window titles come from the window system. A native Wayland browser shows none, so its calls are
not noticed. Without a sound server that answers, or before macOS 14.6, no call is offered and a
meeting is recorded from the microphone. macOS asks once to record the computer's sound; a user
who says no gets a silent second file.

The probe reads which programs use the microphone and nothing else, except the titles of a
browser that holds it. The app logs neither titles nor words.

## Windows packages

On x64 Windows, install the pinned packaging tool and build both packages:

```sh
cargo install --locked cargo-packager@0.11.8
cargo xtask package --target windows-x64
cargo xtask package-verify --target windows-x64
```

The output folder contains `Hushpen-<version>-windows-x64-setup.exe`,
`Hushpen-<version>-windows-x64.zip`, and `SHA256SUMS`. Setup uses NSIS and
installs for the current user in `%LOCALAPPDATA%\Programs\Hushpen` without
administrator rights. Extract the ZIP to use a portable copy. Both carry
the four programs, speech DLLs, speech detector, and license notices.
The build makes the ICO from the existing PNGs. The app embeds its version
and uses the GPUI manifest's PerMonitorV2 DPI mode and asInvoker privilege.

Windows packages are unsigned: there is no Authenticode certificate.
SmartScreen will warn. Update metadata still uses minisign and SHA-256.
Setup installs download the verified setup, wait for Hushpen to exit,
install silently, and relaunch. Portable copies show the release link.
Setup writes every file under a temporary name first and swaps them at the
end. If one file cannot be replaced, the old version comes back whole.

The repository also provides a PowerShell installer for the latest release:

```powershell
irm https://hushpen.samhq.app/install.ps1 | iex
```

It checks SHA256SUMS before silent setup. `HUSHPEN_NO_OPEN=1` skips relaunch.
The script must be deployed separately before this website command is available.

Dispatch `ci.yml` with `targets=windows-x64` and `suite=package` to build,
check, and upload both packages. Use `suite=gate` for format, clippy,
workspace tests, dependency checks, and all four program version checks.
`release.yml` includes Windows when a release is explicitly requested.

## Linux notes

- Hushpen needs X11 for shortcuts in other apps and paste. On Wayland, onboarding and Settings explain this limit; microphone setup can continue.
- It needs a Vulkan or OpenGL driver to draw the window. On Debian and Ubuntu, `mesa-vulkan-drivers` or `libgl1-mesa-dri` is enough.
- The tray needs a StatusNotifier host. Without one, onboarding and Settings show an information row.

## Linux checks and release test install

Run Linux clippy and changed-crate tests in `hushpen-val:noble` on a Linux test
host. Set `HUSHPEN_TEST_HOST` to its SSH alias. Keep a reusable checkout under `<data-root>/repo` and reuse
`target/linux-arm64` and `cache/{cargo,rustup,tmp}` under the same data root.

Before a major or minor release is complete, substitute the remote checkout path and run:

```sh
ssh "$HUSHPEN_TEST_HOST" 'cd /path/to/data/repo && bash packaging/linux/install-on-test-host.sh'
```

The host needs the read-only key `~/.ssh/samhq-telemetry-rs_deploy` and GitHub's
host key in `~/.ssh/known_hosts`; the script passes both to the container.
The script builds and verifies the arm64 AppImage and host archive in that
container. It installs the AppImage under `install/`, the host under
`install/host`, and the user service file. SSH setup uses the host through
`~/.local/share/hushpen-host`; its data stays under `host-data`. Installers
remain under `downloads/<version>`, linked from `~/Downloads/Hushpen`.
First installation is required. Patch-only changes skip the build; use
`--force` for a requested patch install. `--skip-build` installs already built
packages from that version's download folder after verification.

A headless Linux test host has no desktop. The installer checks package contents, checksums,
versions, and the desktop entry. It skips desktop startup, tray, global
keys, microphone, and paste checks. Run UI-only checks in the Xvfb container
with the existing harness. The native `hushpen-host` user service is the
Office server; verify it through SSH pairing and a real speech job.
Its local service drop-in sets `--name "Office server"`. SSH pairing tries
the host's Tailscale IPv4 address, then OpenSSH's configured HostName and the
offered address. It saves the first address that passes Noise authentication.
When none of them accepts the host's TCP port, normally 47321, the app pairs
and connects through `ssh -L` to that port instead, so the server needs only
SSH open. The device row then says "Through SSH".

The real-host test covers add, re-add, a health probe, a restart after the
ssh child is killed, and one speech job through the tunnel. Set `HUSHPEN_TEST_KEY`
to the path of the scratch key for this test.

```sh
HUSHPEN_SSH_TEST_HOST="$HUSHPEN_TEST_HOST" \
HUSHPEN_SSH_TEST_BUNDLES=/Applications/Hushpen.app/Contents/Resources/host \
HUSHPEN_SSH_TEST_KEY="$HUSHPEN_TEST_KEY" HUSHPEN_SSH_TEST_MODEL=ggml-base-q5_1.bin \
cargo test -p hushpen-app --lib ssh_setup_pairs_a_real_host -- --ignored --nocapture
```
`specs/decisions.md` D-02 names the retained setup.

## Phone and host release files

The manually started `release.yml` builds these files in addition to desktop
packages. Its required tag must name the version being released.

- `Hushpen-<version>-host-linux-x64.tar.gz`
- `Hushpen-<version>-host-linux-arm64.tar.gz`
- `Hushpen-<version>-android.apk`

`cargo xtask release-manifest` includes all three in `SHA256SUMS`, and
`release-verify` requires them. The signed desktop update manifest keeps its
desktop targets only. iOS archives are not GitHub release assets.

The workflow verifies a draft. Publish it manually on GitHub. For a stable
release, `zsh scripts/after-release.zsh X.Y.Z` waits for the successful run
named `Release vX.Y.Z` and the public release before updating the download
links and Homebrew cask. If you supplied a hotfix reason at dispatch, pass
the same reason as a quoted second argument.

Each desktop job also uploads the crash symbol table: `cargo xtask package` keeps
`target/release/hushpen.dSYM` on macOS, `hushpen.debug` on Linux, and
`hushpen.pdb` on Windows (none of them shipped; the app stays stripped), and
`cargo xtask symbols --out <file>` turns it into the IndieCrumb table, keyed by
the binary's UUID, build id, or PDB GUID. It goes to `crumb.samhq.app/ic/v1/symbols` with the repo
secret `INDIECRUMB_SYMBOLS_KEY` (the Hushpen project's `ic_sk_` key). Without
the secret the step warns and the release goes on; crash stacks then show raw
offsets.

Build a host archive on matching Linux hardware:

```sh
cargo xtask package-host --target linux-x64
```

Use `linux-arm64` on arm64. `--out <folder>` changes the destination;
`--skip-build` packages existing Release binaries. `--native` builds for the
build machine's own CPU into `dist/host-<target>-native`, for fixed
servers. On an arm64 server AI cleanup runs about 2x faster, because
the portable llama.cpp build has no dot product there. On an x86 server the
median stayed the same and only the slowest jobs got faster. A
native archive can crash on another CPU, so it never ships. The archive includes
`hushpen-host`, `hushpen-asr`, `hushpen-llm`, the speech detector, the user
service file, and license notices. Desktop SSH setup downloads the matching
archive, checks its SHA-256, and installs it without sudo.

A build made between releases can speak a newer pairing protocol than the
published host of the same version. Its SSH setup then fails at Pair. For a
local install, put both host archives and one `SHA256SUMS` that lists them in
`Hushpen.app/Contents/Resources/host/` before signing (on Linux, beside the
`hushpen` executable). SSH setup asks the server for its CPU and sends the
matching archive instead of downloading the release.

Android release CI builds both arm64-v8a and x86_64, runs unit tests, and
signs the APK with the existing `hushpen` key. It reads these repository secrets:

- `ANDROID_KEYSTORE_B64`: the base64-encoded local keystore.
- `ANDROID_KEYSTORE_PASSWORD`: the keystore password.
- `ANDROID_KEY_PASSWORD`: the signing-key password.
- `HUSHPEN_KLIPY_KEY` (optional): the KLIPY app key for the GIF search. An APK
  built without it does not show the search.

The local key and its mode-0600 password file are kept outside this repository.
Never replace the key: Android updates must use the same signing identity.
The workflow removes the decoded key after use and verifies the APK signature
before uploading the build artifact. See [the phone guide](../mobile/README.md)
for native build and emulator checks.

## iOS archive and owner upload

`mobile/ios/project.yml` owns the Release archive configuration for team
`GF57JXJF5A`. The app embeds four extensions: `HushpenKeyboard.appex`,
`HushpenVoices.appex` (the voices for iOS), `HushpenSpeak.appex` (the Share sheet
action) and `HushpenActivity.appex` (the Live Activity). Only the app and the
voices link the Rust core. The app, the keyboard, the voices and the Share sheet
action share `group.com.mandalsuraj.hushpen`.

Build the core and generate the project, then check an unsigned device archive:

```sh
bash mobile/build-core.sh ios
bash mobile/ios/generate.sh
xcodebuild archive -project mobile/ios/Hushpen.xcodeproj \
  -scheme Hushpen -configuration Release -destination 'generic/platform=iOS' \
  -derivedDataPath "$AGENT_DATA_DIR/hushpen/ios-build/DerivedData" \
  -archivePath "$AGENT_DATA_DIR/hushpen/ios-build/Hushpen.xcarchive" \
  -jobs 2 CODE_SIGNING_ALLOWED=NO
```

This checks archive structure and builds the extension. An unsigned archive
cannot be uploaded. No archive command here uploads a build or creates an app record.

The owner must complete these steps before App Store or TestFlight distribution:

1. Sign in to [Apple Developer](https://developer.apple.com/account/) with team `GF57JXJF5A`.
2. Register the explicit App ID `com.mandalsuraj.hushpen` and the same name with `.keyboard`, `.voices`, `.speak` and `.activity` if absent.
3. Register `group.com.mandalsuraj.hushpen` and enable it for all of them except `.activity`.
4. In [App Store Connect](https://appstoreconnect.apple.com/), accept any required agreements as the Account Holder.
5. Open Apps, click `+`, and select New App.
6. Select iOS, name `Hushpen`, primary language English (U.S.), and bundle ID `com.mandalsuraj.hushpen`.
7. Set SKU `hushpen-ios`, choose the required User Access, and click Create.
8. Set a new `CURRENT_PROJECT_VERSION` in `project.yml` for each upload, then regenerate the project. The version itself comes from `Cargo.toml`.
9. Confirm the signing profiles of the app and its extensions use the selected team, and include the App Group for all except `.activity`.
10. Repeat the archive command without `CODE_SIGNING_ALLOWED=NO`, using authorized distribution signing.
11. In Xcode's Archives organizer, select Hushpen, then Distribute App, App Store Connect, and Upload.
12. Review signing, profiles, and entitlements before the final Upload action.
13. Wait for build processing, then open Hushpen's TestFlight tab and select the processed build.
14. Complete export-compliance questions and provide any required encryption documents before testing or submission.
15. Add internal testers, or complete beta review for external testers. App Store release needs a separate review submission.

`mobile/ios/AppStore/metadata.md` holds every App Store Connect field: name,
subtitle, keywords, description, age rating, privacy answers, and review notes.
`caption.html` and `feature.html` there add the caption bands and the feature
image to the real captures from `StoreShotsUITests`.

Hushpen bundles Noise encryption. The Info.plist leaves out
`ITSAppUsesNonExemptEncryption`, so App Store Connect asks the export
compliance questions for each build; the owner answers them.
An app record is required before upload. These account, signing, compliance,
and publication actions are separate from building an archive.

Apple's instructions: [create an app record](https://developer.apple.com/help/app-store-connect/create-an-app-record/add-a-new-app/),
[upload builds](https://developer.apple.com/help/app-store-connect/manage-builds/upload-builds),
[upload from Xcode](https://help.apple.com/xcode/mac/current/en.lproj/dev442d7f2ca.html),
and [export compliance](https://developer.apple.com/help/app-store-connect/manage-app-information/overview-of-export-compliance).

## More

- Design rules: `DESIGN.md`
- Project decisions and names: `specs/decisions.md` and `specs/ddd.md`
