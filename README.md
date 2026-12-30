<p align="center">
  <img src="assets/hushpen-app-icon.png" alt="Hushpen app icon" width="128" height="128">
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/wordmark-dark.svg">
    <img src="assets/readme/wordmark-light.svg" alt="hushpen" height="44">
  </picture>
</p>

<p align="center">
  <b>Free dictation for Mac, Linux, and Windows.</b><br>
  No subscription. No account. No word limit.
</p>

<p align="center">
  <a href="https://github.com/samhqapp/hushpen/releases/latest"><b>Download</b></a> &nbsp;·&nbsp;
  <a href="https://hushpen.samhq.app/">Website</a> &nbsp;·&nbsp;
  <a href="https://forum.samhq.app/">Report a problem</a> ·
  <a href="mailto:support@samhq.app">Email support</a>
</p>

<p align="center">
  <picture>
    <source type="image/avif" media="(prefers-color-scheme: dark)" srcset="assets/readme/cover-dark.avif">
    <source type="image/avif" media="(prefers-color-scheme: light)" srcset="assets/readme/cover-light.avif">
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/cover-dark.webp">
    <img src="assets/readme/cover-light.webp" alt="Four tiles with a caption under each: Beautifully designed, Press a key. Talk. Text appears., Transcribe audio files, and Pick speed or accuracy" width="880">
  </picture>
</p>

## Why Hushpen

Hushpen turns your voice into text, on your own computer.

- **Simple.** Press a key, talk, and press it again. The text is typed where your cursor is.
- **Private.** Download a speech model once and dictate offline.
- **Clean.** "Um", repeats, and take-backs are removed.
- **Yours.** The code is open (AGPL-3.0). Add your own words. Pick any key.
- **Light.** A small native app, with no browser inside.

There is more: edit text by voice, read text aloud, drop in audio files, and search everything you said in History.

**Privacy.** Dictation runs on your computer by default. If you choose a paired computer for speech recognition or a remote server for text cleanup, Hushpen sends the audio or text to that device. Update checks ask whether a newer version exists. After a crash, Hushpen asks on the next launch and sends the report only if you press Send. Read the [privacy policy](https://hushpen.samhq.app/privacy).

### How it compares

| | Hushpen | Wispr Flow | Aqua Voice | Superwhisper | VoiceInk |
| --- | :---: | :---: | :---: | :---: | :---: |
| Fully free | <picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/tick-dark.svg"><img src="assets/readme/tick-light.svg" width="16" alt="Yes"></picture> | ✗ | ✗ | ◐ | ◐ |
| No account | <picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/tick-dark.svg"><img src="assets/readme/tick-light.svg" width="16" alt="Yes"></picture> | ✗ | ✗ | ? | ? |
| Works offline | <picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/tick-dark.svg"><img src="assets/readme/tick-light.svg" width="16" alt="Yes"></picture> | ✗ | ? | ✓ | ✓ |
| Open source | <picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/tick-dark.svg"><img src="assets/readme/tick-light.svg" width="16" alt="Yes"></picture> | ✗ | ✗ | ✗ | ✓ |
| Mac and Linux | <picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/tick-dark.svg"><img src="assets/readme/tick-light.svg" width="16" alt="Yes"></picture> | ✗ | ? | ✗ | ? |
| Native app, no browser engine | <picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/tick-dark.svg"><img src="assets/readme/tick-light.svg" width="16" alt="Yes"></picture> | ✗ | ✗ | ? | ✓ |
| Polished design | <picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/tick-dark.svg"><img src="assets/readme/tick-light.svg" width="16" alt="Yes"></picture> |  |  | ◐ | ◐ |

<details>
<summary><b>How we compared</b></summary>

<br>

✓ yes · ✗ no · ◐ partly · ? not confirmed. We checked each app's own website and documentation on 7 Nov 2026.

- Fully free means no payment and no word limit.
- Polished design is our opinion, not a fact. We marked Superwhisper and VoiceInk ◐ and left Wispr Flow and Aqua Voice blank.
- The Mac build requires Apple silicon.
- Superwhisper: the free plan has local Whisper only. We could not confirm what its Mac app is built with.
- VoiceInk: free only as a source build. The signed app is paid after a trial. It is a native Swift app.
- Wispr Flow and Aqua Voice use Electron in the Mac builds we checked ([Wispr Flow](https://www.wensenwu.com/thoughts/wispr-flow-investigation), [Aqua Voice](https://github.com/dan-dr/aquarium/blob/main/docs/AQUA-PROTOCOLS.md)).

Sources: [Wispr Flow](https://wisprflow.ai/pricing), [Aqua Voice](https://aquavoice.com/pricing), [Superwhisper](https://superwhisper.com/docs/billing/plans), [VoiceInk](https://github.com/Beingpax/VoiceInk).

</details>

### Features on each platform

<details>
<summary><b>What works on macOS, Windows, Linux, Android, iPhone and iPad</b></summary>

<br>

✅ yes · 🟠 partly, with the limit beside it · ❌ no

| | macOS | Windows | Linux | Android | iPhone and iPad |
| --- | --- | --- | --- | --- | --- |
| **Dictation** | | | | | |
| Dictate into other apps | ✅ | ✅ | 🟠 X11 only | ✅ Hushpen keyboard | 🟠 Hushpen keyboard, the app opens to record |
| Speech models on the device, offline | ✅ | ✅ | ✅ | ✅ | ✅ |
| Words show while you talk ¹ | ✅ typed into the app | 🟠 in the dictation bar | 🟠 in the dictation bar | 🟠 in the keyboard bar | ❌ |
| Edit selected text by voice ² | ✅ | ✅ | 🟠 X11 only | 🟠 needs another model | 🟠 needs another model |
| Own words and spoken snippets | ✅ | ✅ | ✅ | ✅ | ✅ |
| Transcribe audio files | ✅ | ✅ | ✅ | 🟠 shared from another app | ❌ |
| **Text cleanup** | | | | | |
| Rules: fillers, capitals, spoken punctuation | ✅ | ✅ | ✅ | ✅ | ✅ |
| AI cleanup on the device ³ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Clean up text you select in another app ³ | ✅ | ✅ | 🟠 X11 only | ✅ | 🟠 Hushpen keyboard, the app opens to clean up |
| **Read aloud** | | | | | |
| Phonon 31M voices, English | ✅ | ✅ | ✅ | ✅ | ✅ |
| NeuTTS Mini 1 voices, 9 languages ⁴ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Kokoro 82M voices, English | ✅ | ✅ | ✅ | ✅ | ❌ |
| Read text you select in another app | ✅ | ✅ | 🟠 X11 only | ✅ | ✅ Speak in the text menu, or the Share sheet |
| Voice for the whole system | ❌ | ❌ | ❌ | ✅ | ✅ |
| Make a voice from a recording | ✅ | ✅ | ✅ | ❌ | ❌ |
| **Notes, meetings, history** | | | | | |
| Voice notes and meetings | ✅ | ✅ | ✅ | ✅ | ✅ |
| Record the other side of a call | 🟠 macOS 14.6 or later | ✅ | 🟠 PipeWire or PulseAudio | ❌ | ❌ |
| Labels for each speaker | ✅ | ✅ | ✅ | ✅ | ✅ |
| Search and export history | ✅ | ✅ | ✅ | ✅ | ✅ |
| Encrypted sync of notes and history ⁵ | ✅ | ✅ | ✅ | 🟠 when you tap Sync | 🟠 when you tap Sync |
| **Devices** | | | | | |
| Use the models of a paired Linux computer | ✅ | ✅ | ✅ | ✅ | ✅ |
| Lend its models to other devices | ❌ | ❌ | ✅ separate host program | ❌ | ❌ |
| Run speech models on the GPU | ✅ Metal | ❌ | 🟠 x64 only, with Vulkan | ❌ | 🟠 Metal, while the app is open in front |
| Update inside the app | ✅ | 🟠 setup version only | 🟠 AppImage only | ❌ | ❌ |

1. On Windows and Linux, only with the Nemotron Labs Unified ASR speech model. On a Mac, that model types words as you talk, and the others type each finished part. On Android, only with a speech model on the phone.
2. Kirinki Edit and S1-mini clean up dictation. Neither follows voice instructions. An iPhone or iPad needs Apple Intelligence, a paired computer or an online model for that. An Android phone needs a paired computer or an online model to edit in other apps. Its built-in model works only while Hushpen is on the screen.
3. A phone needs enough memory for a cleanup model. A paired computer can do it instead.
4. The maker asks you to accept its terms on Hugging Face before you download it.
5. It needs a paired Linux computer to pass the notes along. That device cannot read them.

Windows is an x64 preview. The iPhone and iPad app is not in the App Store yet. You can [build it](mobile/README.md).

</details>

## Get started

<details open>
<summary><b>Mac</b> (Apple silicon, macOS 13 or later)</summary>

<br>

Run this in Terminal:

```sh
curl -fsSL https://hushpen.samhq.app/install.sh | sh
```

Or [download the `.dmg`](https://github.com/samhqapp/hushpen/releases/latest), open it, and drag **Hushpen** to **Applications**.

Then open Hushpen and:

1. Press **Allow** for **Microphone** and **Accessibility**. Allow **Input Monitoring** too if it is off.
2. Press **Download**. Hushpen starts with a TinyASR model for your language (30 to 40 MB, one time). You can switch to any other model in **Models**.
3. Click in any app where you can type. Press **Option + Tab**, say something, and press **Option + Tab** again to stop.

You can also hold **Right Option** while you talk, and let go to stop.

</details>

<details>
<summary><b>Linux</b> (x64 or arm64, X11)</summary>

<br>

Run this in a terminal:

```sh
curl -fsSL https://hushpen.samhq.app/install.sh | sh
```

Or download a file from the [latest release](https://github.com/samhqapp/hushpen/releases/latest). Use `arm64` instead of `x64` on an Arm machine.

| Your system | Command |
| --- | --- |
| Any | `chmod +x Hushpen-*-linux-x64.AppImage`, then run it |
| Debian and Ubuntu | `sudo apt install ./Hushpen-*-linux-x64.deb` |
| Fedora and openSUSE | `sudo dnf install ./Hushpen-*-linux-x64.rpm` |

Then open Hushpen and press **Download**. Hushpen starts with a TinyASR model for your language (30 to 40 MB, one time), and you can switch to any other model in **Models**. Click in any app, double tap **Right Alt** (or press **Right Alt + Space**), talk, and press **Right Alt** again to stop. You can also hold **Right Alt** while you talk, and let go to stop.

> [!NOTE]
> On Wayland, the key and the paste do not work. Use an X11 session.

</details>

<details>
<summary><b>Windows</b> (x64 preview)</summary>

<br>

Download the file ending in `-windows-x64-setup.exe` from the [latest release](https://github.com/samhqapp/hushpen/releases/latest) and run it. For a portable copy, extract the `-windows-x64.zip` file instead. The Windows packages are unsigned, so SmartScreen may show a warning.

</details>

## Phones

The [latest release](https://github.com/samhqapp/hushpen/releases/latest) includes an Android APK. Both Android and iOS have voice keyboards. Both apps can also dictate with a paired computer's model. See the [phone build guide](mobile/README.md) for setup and limits.

## Screenshots

Home, Models, History, Dictionary, Transcribe, and Settings. Click one to see it full size.

<sub>Why do they look almost identical? Power of <a href="https://www.gpui.rs/" title="Zed's GPU UI framework: one Rust codebase draws every pixel on Mac and Linux"><ins>GPUI</ins></a> bby!</sub>

**Mac**

<p>
<a href="assets/readme/shots/mac/home-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/mac/home-dark.webp"><img src="assets/readme/shots/mac/home-light.webp" alt="Home on Mac" width="120"></picture></a>
<a href="assets/readme/shots/mac/models-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/mac/models-dark.webp"><img src="assets/readme/shots/mac/models-light.webp" alt="Models on Mac" width="120"></picture></a>
<a href="assets/readme/shots/mac/history-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/mac/history-dark.webp"><img src="assets/readme/shots/mac/history-light.webp" alt="History on Mac" width="120"></picture></a>
<a href="assets/readme/shots/mac/dictionary-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/mac/dictionary-dark.webp"><img src="assets/readme/shots/mac/dictionary-light.webp" alt="Dictionary on Mac" width="120"></picture></a>
<a href="assets/readme/shots/mac/transcribe-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/mac/transcribe-dark.webp"><img src="assets/readme/shots/mac/transcribe-light.webp" alt="Transcribe on Mac" width="120"></picture></a>
<a href="assets/readme/shots/mac/settings-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/mac/settings-dark.webp"><img src="assets/readme/shots/mac/settings-light.webp" alt="Settings on Mac" width="120"></picture></a>
</p>

**Linux**

<p>
<a href="assets/readme/shots/linux/home-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/linux/home-dark.webp"><img src="assets/readme/shots/linux/home-light.webp" alt="Home on Linux" width="120"></picture></a>
<a href="assets/readme/shots/linux/models-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/linux/models-dark.webp"><img src="assets/readme/shots/linux/models-light.webp" alt="Models on Linux" width="120"></picture></a>
<a href="assets/readme/shots/linux/history-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/linux/history-dark.webp"><img src="assets/readme/shots/linux/history-light.webp" alt="History on Linux" width="120"></picture></a>
<a href="assets/readme/shots/linux/dictionary-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/linux/dictionary-dark.webp"><img src="assets/readme/shots/linux/dictionary-light.webp" alt="Dictionary on Linux" width="120"></picture></a>
<a href="assets/readme/shots/linux/transcribe-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/linux/transcribe-dark.webp"><img src="assets/readme/shots/linux/transcribe-light.webp" alt="Transcribe on Linux" width="120"></picture></a>
<a href="assets/readme/shots/linux/settings-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/shots/linux/settings-dark.webp"><img src="assets/readme/shots/linux/settings-light.webp" alt="Settings on Linux" width="120"></picture></a>
</p>

## Learn more

<details>
<summary><b>Speech models</b></summary>

<br>

Hushpen starts with a TinyASR model by Telegram for your language. You can switch to any other model in the **Models** view.

| Model | Size | Good for |
| --- | --- | --- |
| TinyASR | 30 to 40 MB each | Fast dictation on any computer. There are 36 models for 71 languages, such as one for English, Russian and Ukrainian. Hushpen starts with the one for your language. |
| Cohere Transcribe 2 Nano | 504 MB | Fast dictation in 14 languages in one model, including Japanese, Chinese, Korean and Arabic. |
| Nemotron Labs Unified ASR 0.6B Q8 | 939 MB | Live text as you talk, in English and 24 other European languages. |
| Parakeet v3 Q4 | 416 MB | The same 25 languages, and faster on long audio files. |
| Whisper Large v3 Turbo Q5 | 574 MB | 99 languages in one model. |
| Whisper Small Q5 | 190 MB | Translating speech to English. |
| Whisper Base Q5 | 60 MB | Older or slower computers. |

For English corrections, the default local option is Kirinki Edit 14M (54 MB).
It removes fillers and fixes capitalization and punctuation. You can keep your
current cleanup model or choose a different one. Models download only when you ask.

</details>

<details>
<summary><b>The permissions do not work</b></summary>

<br>

macOS can forget a permission. Open **System Settings > Privacy & Security**, remove Hushpen from the list, and press **Allow** in Hushpen again. If a row stays stuck, run this in Terminal and press **Allow** again:

```sh
tccutil reset Microphone io.github.surajmandalcell.hushpen
tccutil reset ListenEvent io.github.surajmandalcell.hushpen
tccutil reset Accessibility io.github.surajmandalcell.hushpen
```

</details>

<details>
<summary><b>Build it yourself</b></summary>

<br>

You need [Rust](https://rustup.rs), CMake, a C and C++ compiler, Clang with libclang, and read access to the private reporting library listed in `Cargo.toml`. Run these commands in a Bash shell:

```sh
git clone https://github.com/samhqapp/hushpen.git
cd hushpen
cargo build --release --locked -p hushpen-app -p hushpen-engine -p hushpen-llm -p hushpen-tts
cp assets/ggml-silero-v5.1.2.bin "${CARGO_TARGET_DIR:-target}/release/"
```

The first build takes several minutes. See [docs/building.md](docs/building.md) for the full steps, the Linux packages, and the tests.

</details>

<br>

<p align="center">
  Open source apps can look this good. If you agree, a star on GitHub helps more people find Hushpen.<br>
  <a href="https://github.com/samhqapp/hushpen"><b>⭐ Star Hushpen on GitHub</b></a>
</p>

## License

Free software under the [AGPL-3.0-or-later](LICENSE). The NeuTTS library (`libneutts`) and
its voices and word lists in [`crates/hushpen-tts/data/neutts`](crates/hushpen-tts/data/neutts)
are not: they are under the [NeuTTS Open License 1.1](packaging/licenses/manual/neutts_open_license_1.1.txt).
