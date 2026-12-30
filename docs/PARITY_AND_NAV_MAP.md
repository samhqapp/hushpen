# Features and navigation on every platform

What Hushpen can do on macOS, Windows, iOS and Android, how many steps each task takes, where a
person gets stuck, and which texts are unclear. It belongs to issue #197.

The map was made by reading the code. Nothing was clicked on a real device, so a number of steps
can be off where a system dialog is involved. Linux is named only where it differs.

The first pass covered the iPhone work of #194, the Android work of #196 and desktop notes
and meetings. “Fixed here” in the screen lists refers to that first pass.

"Wave 2" marks what the branch `feat/hushpen-197-parity-wave2` added after that. See section 8
for which iPhone checks were run at the time.

"Wave 3" marks what was added after that, on the desktop only. It was built and tested on Linux, not
on macOS or Windows.

Contents:

1. [Features](#1-features)
2. [System limits](#2-system-limits)
3. [Phonon voice models](#3-phonon-voice-models)
4. [Order of every page](#4-order-of-every-page)
5. [Steps for the main tasks](#5-steps-for-the-main-tasks)
6. [What is still open](#6-what-is-still-open)
7. [Desktop: screens, dead ends, texts](#7-desktop)
8. [iOS: screens, dead ends, texts](#8-ios)
9. [Android: screens, dead ends, texts](#9-android)

## 1. Features

**Yes** means implemented in the source. The table includes changes after waves 2 and 3.
It does not certify a device test.

This audit adds spoken snippets on all four platforms, pairing by QR code on both phones,
and optional spelling correction and a transcription retry on Android. The other features
marked as available were already present on master.

| Feature | macOS | Windows | iOS | Android |
|---|---|---|---|---|
| Dictation | Yes, including live insertion | Yes, Nemotron Unified previews words in the bar only | Yes, the app records for the keyboard | Yes, in the keyboard |
| Speech models | Yes | Yes, no switch for the GPU | Yes | Yes |
| Read aloud, Kokoro voices | Yes | Yes | No, see section 2 | Yes |
| Read aloud, Phonon 31M Q8 | Yes | Yes | Yes | Yes |
| Read aloud, NeuTTS voices in 9 languages (#213) | Yes | Yes | Yes | Yes |
| Read aloud in a voice made from a recording (#213) | Yes | Yes | No, only voices made with an earlier version | No, only voices made with an earlier version |
| Notes | Yes | Yes | Yes | Yes |
| Meetings | Yes, with the computer sound from macOS 14.6 | Yes, microphone and computer sound | Yes, microphone only | Yes, microphone only |
| Speaker labels | Yes | Yes | Yes | Yes |
| Microphone kept ready | Yes, always | Yes, always | Yes, "Keep microphone ready" | Not needed, the keyboard may record |
| Custom dictionary | Yes, including corrections | Yes, including corrections in readable fields | Yes | Yes |
| Spoken snippets | Yes | Yes | Yes | Yes |
| AI cleanup | Yes | Yes | Yes, including presets and a custom server | Yes |
| Edit by voice (Command Mode) | Yes | Yes | Yes, on selected text | Yes, on selected text |
| History and export | Yes | Yes | Yes | Yes |
| Pairing for remote processing | Yes, also a host | Yes, also a host | Typed code or QR scan on supported devices | Typed code or QR scan with Google Play services |
| Notes or history sync between devices | Yes, between computers through a paired server | Yes, between computers through a paired server | Finished notes and history | Finished notes and history |
| Quick settings | **Wave 3**, on Home | **Wave 3**, on Home | In the keyboard and in the app | In the keyboard and in the app |
| Keyboard or shortcuts | 6 shortcuts | 6 shortcuts, no Fn key | Keyboard with suggestions and auto-correction | Spell checker suggestions and optional auto-correction |
| Permissions page | Yes | Yes | Yes | Yes |

To save a snippet, add a Dictionary entry with the desired text and put “snippet signature”
or another name starting with “snippet” in Heard as. Dictate that name on its own. A longer
sentence that mentions the name stays intact. The saved text skips AI cleanup.

## 2. System limits

These gaps cannot be closed with code in Hushpen.

| Platform | Limit | Effect |
|---|---|---|
| iOS | A keyboard cannot use the microphone. | The app must open to record. "Keep microphone ready" avoids this for up to an hour. |
| iOS | There is no way for an app to return to the app before it. | The person swipes back. |
| iOS | A keyboard reaches its app only with Full Access. | Dictation needs Full Access. |
| iOS | No GPU work in the background. | A note becomes text when the app is on the screen. |
| iOS | Kokoro needs a library that Hushpen has only for computers and Android. | iOS gets Phonon, which needs no library. |
| Android | Android's own language model runs only while the app is on the screen. | The keyboard needs a downloaded model, a computer or a server for AI cleanup. |
| Android | An app cannot record phone calls. | Meetings use the microphone only. |
| Phones | Small memory. | A phone sees only the models that need less than a third of its memory. |
| Windows | Keyboards do not report the Fn key. | Fn cannot be a shortcut on Windows. |
| Windows | An app cannot type into a program that runs as administrator. | Paste is refused there, with a message. |
| Linux | Wayland gives an app no shortcuts and no paste into other apps. | Both need X11. |

Every other gap in section 1 is missing code, not a limit.

## 3. Phonon voice models

Gradium publishes several Phonon models under 200 MB. Only one of them can go into the app.

| Model | Download | License | In Hushpen |
|---|---|---|---|
| Phonon 31M English, 8-bit | 72.5 MB with 30 voices | Apache 2.0 | **Yes**, `phonon-31m-en-q8` |
| Phonon 31M English, 4-bit | 63.0 MB with 30 voices | Apache 2.0 | No: 9 MB smaller, but the same memory and slower |
| Phonon 4.5M, 6.8M, 13.3M | 11.5, 14.6 and 22.1 MB | CC BY-NC 4.0 | No: see below |
| Phonon 40M, English, per language, and multilingual | 60.4 MB (4-bit), 74.6 MB (8-bit) | CC BY-NC 4.0 | No: see below |

The other models are for non-commercial use only, and Hugging Face gives their files only to an
account that accepted the terms (a download without an account gets error 401). The app cannot
download them for people. They can be added if Gradium changes the license or agrees to it. Until
then Hushpen has no Phonon voice for a language other than English. NeuTTS Mini 1 has the same gate
but allows commercial use up to 1 million US dollars of annual revenue. For it the app shows the
steps, and each person downloads with their own Hugging Face account and access token.

Measured on a busy ARM server with 4 cores, 5 runs of one text of 7.8 seconds, median:

| | 8-bit | 4-bit |
|---|---|---|
| Time to speak 1 second | 0.38 s | 0.64 s |
| Time to the first sound | 0.19 s | 1.10 s |
| Memory at most | 263 MB | 259 MB |

The size and SHA-256 of all 33 files were checked against the downloaded files. The tests pin them.
The catalog states 300 MB of memory, so a phone with 900 MB or more is offered Phonon. Kokoro
uses up to 800 MB on an ARM phone, so it needs a phone with 2.4 GB.

- On a computer: **Read aloud > Voice model**. The model is downloaded in Models.
- On a phone: **Settings > Read Aloud**.
- Each model keeps its own voice choice. Mixing voices works with Kokoro only.
- The Linux build for Intel and AMD does not use AVX, so Phonon is slower there than on Windows.

## 4. Order of every page

Every page follows one order:

1. What people use most is at the top.
2. What they change now and then is in the middle.
3. What few people need is at the bottom under **Advanced**, closed until someone opens it.

Other rules: a button that cannot work says why, or it works and explains the problem. A message
that names another page has a button that opens it. Texts say what happens, in plain words.

These rules are the goal. Section 6 lists where the app does not follow them yet.

The tables show the order in this branch now. "None" means the page has no Advanced section.

### Desktop

| Page | Most used | Less used | Advanced |
|---|---|---|---|
| Sidebar | Home, History, Notes, Dictionary | Models, Devices, Settings, About | None |
| Home | Dictation: status, Copy, Record, the last text. Quick settings: Language, Speech model, AI cleanup, then Microphone, Sounds, Mute other audio while dictating | Four number tiles, Words per day, Recent | None |
| Home > Transcribe | Drop zone with Choose Files | Options (Model, Language, Translate to English), Queue | None |
| Home > Read aloud | Text, Play, Export Audio | Voice model, Voice, Speed | Mix voices, Format |
| History | Search, Select, Clear all | The list, Show more | None |
| Notes | Search, Record meeting, New note | The list | None |
| Dictionary | Add a word | Add a word from a correction, your words, Word lists | None |
| Models | Speech model in use now (folded), Models on this computer | Speech to Text, Text cleanup, Text to Speech | None |
| Devices | Use models on other devices, Do not load models on this computer | Speech to Text, Text cleanup, Your devices, Cleanup options, AI cleanup, Sync | None |
| Settings > General | Launch at login, Start hidden, Show the dictation bar, Position | Check for updates, Install updates automatically, Check now, Share anonymous usage | Show between dictations |
| Settings > Dictation | Record, the last text, Language | Keep dictation audio, Voice notes, Record calls and Never record calls in (Windows, macOS 14.6, and Linux with PipeWire) | Maximum length |
| Settings > Shortcuts | Hold to dictate, Dictate without holding a key, Paste last transcript | Read aloud, Clean up selection, Edit by voice | Default shortcuts |
| Settings > Audio | Microphone | Mute other audio while dictating, Sounds, Sound volume, Microphone boost | Clearer speech |
| Settings > Read aloud | Voice model, Voice | Speed, Preview | Mix voices |
| Settings > Cleanup | Clean up text, AI cleanup, AI model | Spoken punctuation, Device for AI cleanup, Profile and the profile list | None |
| Settings > Permissions | Every permission with its button | None | None |
| Settings > Advanced | Use the GPU (macOS), Threads | Data folder | The whole page is for few people |
| Tray menu | Start dictation, Paste last transcript, Record a meeting | Show Hushpen, Settings, About Hushpen, Quit | None |

Mix voices shows for Kokoro only. Position shows only while the dictation bar is on, and Sound
volume only while Sounds is on.

Still to change: nothing in the order.

### iOS

| Page | Most used | Less used | Advanced |
|---|---|---|---|
| Tabs | Home, Notes, History | Stats, Settings | None |
| Home | Notices, Finish setup (only while something is missing), Voice Note, Meeting, Recent with a copy button | This week, Try Dictation | None |
| Quick Settings | Speech model, Text Cleanup, Save Spoken Notes, Keep microphone ready | Suggestions, Auto-Correction, Vibration, Left-handed keyboard | None |
| Settings | Finish setup (only while something is missing), Models, Use Text Cleanup, Cleanup model, Keep microphone ready, Cleanup Preset and Dictionary | Suggestions, Auto-Correction, Vibration, Left-handed keyboard, Read Aloud, Save Spoken Notes, Speaker labels, Keep History, Storage, Typing speed | Paired Computer, Your Server, GIF search (only in a build with a GIF key), Apple's on-device AI model, Clear History, setup rows that already work, Open Settings, licenses, version |
| Read Aloud | Text, Paste, Play | Voice, Speed, voice models with download and delete | None |
| Models | Speech to text: the model in use, the recommended one, the others | Use Text Cleanup, cleanup models, the speaker model for meetings, Storage | None |
| Notes | Record a meeting, Record a voice note, search | The list | None |
| History | Search, the list | None | None |
| Keyboard settings (gear) | Text Cleanup, Suggestions, Auto-Correction | Vibration, Left-handed keyboard, All Settings | None |

The search on Settings also finds the rows under Advanced while it is closed.

Still to change: nothing in the order.

### Android

| Page | Most used | Less used | Advanced |
|---|---|---|---|
| Tabs | Home, Notes, History | Stats, Settings | None |
| Home | Notices, Finish Setup (only while something is missing), Voice Note, Meeting, Recent with a copy button, Quick Settings | Notes, This Week, Days in a Row, Try It, Storage (only above 1 GB) | None |
| Home, Quick Settings | Language, Speech Model, AI Cleanup | Live Text, Dictation Sounds, Dictionary, Keyboard Settings | None |
| Notes | Search, Voice Note, Meeting | Download Speaker Labels (only while the model is missing), Dictations That Look Like Notes, Your Notes | None |
| Note | Play, the text or the lines by speaker | Label Speakers or Download Speaker Labels, Edit Note, Share, Copy, Delete | None |
| Settings | Microphone and Hushpen Keyboard (only while one is missing), Language, Models, Keyboard Settings, Dictation, AI Cleanup, Cleanup Preset, Dictionary | Tidy with Rules, Spoken Punctuation, Read Aloud, Keep History, Storage, Typing Speed, setup rows that already work, licenses, version | Remote Devices, Online Models, Clear History |
| Dictation | Language, Microphone Button, Live Text, Dictation Sounds, Start Dictating When the Keyboard Opens | Space After Dictation, Pause Other Audio, Longest Recording, Keep Speech Model Loaded, Find Best Settings | Noise Suppression, Automatic Gain, Echo Canceler, Input Gain, Processor Threads for Speech |
| Keyboard Settings | Key Sounds, Sound Volume, Vibration, Strength, Number Row, Theme, Height, One-Handed, Layout, Tools in the Bar | More Tools, Typing (including Suggestions and Auto-Correction), Clipboard, Emoji, GIFs | Resize Handle, Key Borders, Long Press Delay, Clips to Keep, Delete Clips After, Clear Clipboard History |
| Models | The model in use, other downloaded models, the recommended model | Other speech models, AI Cleanup switch, cleanup models | Delete, one row for each downloaded model |
| Read Aloud | Try It, Speak, Voice, Speed | Voice Model (at the top while no voice is downloaded) | Delete, one row for each downloaded voice model |
| Keyboard quick settings (gear) | AI Cleanup, Language, Cleanup Preset, Speech Model, the tools | Number Row, Sound, Vibration, One-Handed, Height, Theme | None. Key Preview and All Keyboard Settings are last. |

On a wide tablet, Home has two columns: Recent and Notes on the left, Quick Settings, Try It and
Storage on the right. The record buttons are above them, This Week and Days in a Row below them.

Still to change: nothing in the order.

### Settings that were in the wrong place

| Platform | Setting | Before | Now |
|---|---|---|---|
| Desktop | Record | Only on Settings > Dictation | Also at the top of Home |
| Desktop | AI model, its download and its errors | Only in Models | Also on Settings > Cleanup, under the switch that needs it |
| Desktop | Where AI cleanup runs | Only in Devices, not named on the Cleanup page | Settings > Cleanup shows it and has "Open Devices" |
| Desktop | Show between dictations, Maximum length, Default shortcuts, Clearer speech, Mix voices, Format | Between the settings people use | Advanced |
| Desktop | Microphone boost | Above Sounds | Below Sounds |
| Desktop | Spoken punctuation | Above AI cleanup | Below AI cleanup |
| Desktop | Edit by voice | Fourth shortcut | Last shortcut |
| Android | Language | Settings > Dictation | Settings |
| Android | Speech model | Not in the keyboard | In the keyboard quick settings |
| Android | AI Cleanup | Only in Settings and the keyboard | Also on Models and on Cleanup Preset |
| Android | Delete a model | Only in Storage | Also in Models |
| Android | Remote Devices, Online Models, Clear History | Between the settings people use | Advanced |
| Android | Microphone and Hushpen Keyboard | Always first | First only while one is missing |
| iOS | Microphone, Keyboard and Full Access | Always first | First only while one is missing, else Advanced |
| iOS | Use Text Cleanup, Keep microphone ready | Below the keyboard switches | At the top, under Models |
| iOS | Use Text Cleanup | Not on Models | Also on Models |
| iOS | Storage | Only in Settings | Also on Models |
| iOS | GIF search, Apple's on-device AI model, Clear History, licenses, version | Between the settings people use | Advanced |

## 5. Steps for the main tasks

One step is one click or one tap. Typing, waiting and scrolling are named but not counted. On a
computer the count starts at the main window on Home, on a phone at the Home tab. "Before" is
`pr/phone-app`, "now" is this branch.

| Task | Desktop | iOS | Android |
|---|---|---|---|
| Dictate inside Hushpen | **3 → 1**: Record on Home | **Only in the first setup → 2**: Try Dictation, the microphone | 2: the Try It field, the microphone |
| Dictate in another app | 0: hold the shortcut. 2: tray, Start dictation. | 1, then a swipe back. With "Keep microphone ready": 1. | 1: the microphone in the keyboard. 0 with "Start Dictating When the Keyboard Opens". |
| Change the speech model | 2: Speech model on Home, the model | 3: Settings, Models, the model. 4 from the keyboard. | 3: Settings, Models, the model. 2 from Home. From the keyboard **5 → 3**: gear, Speech Model, the model. |
| Change the dictation language | **4 → 2**: Language on Home, the language | No such setting | **4 → 3**: Settings, Language, the language |
| Download a voice | 2 and a scroll: Models, download. 3 from Read aloud. | **Not possible → 3**: Settings, Read Aloud, download | 3: Settings, Read Aloud, download |
| Read a text aloud | 2: Read aloud, Play. 0 with the shortcut on selected text. | **Not possible → 3**: Settings, Read Aloud, Play | 3: Settings, Read Aloud, Speak. 2 from the keyboard on selected text. |
| Add a dictionary word or spoken snippet | 2 clicks. Dictionary, Add | 4 taps. Settings, Dictionary, Add a Word, Done | 3 taps. Dictionary on Home, plus, Done |
| Copy the last dictation | 1: Copy on Home | 2: the first card, Copy. **New**: 1 on the page that shows the finished text. | **2 → 1**: the copy icon on Home |
| Turn on AI cleanup | **3 → 1**: the switch on Home | 2: Settings, Use Text Cleanup | 1: the switch on Home |
| Choose the AI cleanup model after that | 4: Settings, Cleanup, AI model, the model | 2 more: Models, the model | 2 more: Models, the model |
| Change a shortcut | 3 and the keys: Settings, Shortcuts, the field | Does not apply | Does not apply |
| Change the microphone | **4 → 2**: Microphone on Home, the device | Does not apply | Does not apply |
| Pair a phone with a computer | Run `hushpen-host pair` to show the code. | 5 taps for QR, excluding camera permission. Settings, Advanced, Paired Computer, Scan QR Code, tap the code. Typed pairing also works. | 4 taps for QR. Settings, Advanced, Remote Devices, Scan QR Code. Typed pairing takes 6 taps. |
| Open the page for a missing permission | 2: Settings, Permissions. From a notice **2 → 1**: Open Permissions. | 1 from Home. During a dictation **not possible → 1**: Open Settings. | 1 from Home. 2 from the keyboard, the button stays for 12 seconds. |
| Turn the keyboard on | Does not apply | 1 on Home, then about 4 in iOS Settings | 6, most of them in Android's own pages |
| Export or share one transcript | 4 and the save dialog: History, the row, Export, the format | 3: History, the card, Share. No file formats. | 3: History, the entry, Share |
| Export several transcripts | 4 or more and the save dialog: History, Select, the rows, the format | **Not possible → 3** and the share sheet, all of them: History, Export, the format | 3: History, Export, the format |
| Record a voice note | 2: Notes, New note | 1: Voice Note on Home | **2 → 1**: Voice Note on Home |
| Record a meeting | 2: Notes, Record meeting, or the tray | 1: Meeting on Home | **2 → 1**: Meeting on Home |
| Read a meeting | 2: Notes, the meeting | 2: Notes, the meeting | 2: Notes, the meeting |
| Name a speaker | 3 and typing: Notes, the meeting, the name field | 4 and typing: Notes, the meeting, the speaker, Name | 3 and typing: Notes, the meeting, the speaker |

## 6. What is still open

### Features that are missing code

| Feature | Missing on |
|---|---|
| Live insertion into another app while speaking | Windows |
| GPU switch and an accelerated speech backend in the packaged build | Windows |
| Sync of notes | Check edits, deletions and incoming changes on paired physical phones and computers. |

Computers sync notes and history through a server from Your devices. The first computer makes a
sync key in Devices > Sync, and each other computer enters it. The server stores the data sealed
with that key and cannot read it. Recordings stay on the device that made them. This was built
and tested on Windows, not on macOS or Linux, and a server set up before this needs Set Up run
again.

On either phone, search Settings for “sync” to start or join encrypted sync. Choose Sync Now
beside a paired computer to sync history and finished note titles, text and deletions. Recordings
and speaker labels stay on the phone. The screen shows the last successful sync and offers
Retry after a temporary failure. The Rust phone API and desktop store exchanged notes and
history through a host on Linux. A sync between a phone and a computer still needs a device check.

The QR scanners need camera checks on both phones and an iOS build. Android spelling and
transcription retry also need device checks.

### Dead ends that stay

The numbers are the rows in sections 7 to 9.

| Platform | Rows |
|---|---|
| Desktop | None |
| iOS | None. Row 1 is by design. |
| Android | None in the original list. Row 6 now offers retry while the recording is available. |

No open row stops a person completely.

Sections 7 to 9 give every screen, every dead end and every unclear text. The states are:

| State | Meaning |
|---|---|
| Fixed here | The first pass fixed it. |
| Open | Nobody has started. The row says what is already better. |
| By design | It stays, with the reason. |

## 7. Desktop

macOS, Windows and Linux have the same screens. A row names the system where it differs.

### 7a. Screens

| Screen | How to get there | What is on it |
|---|---|---|
| Main window | Start Hushpen, or tray > Show Hushpen | Sidebar: Home, History, Notes, Dictionary, Models, Devices, Settings, About. Title. Search on Settings and Models. The close button hides the window to the tray, or minimizes it when there is no tray. |
| Home | Sidebar > Home | Dictation (status, Copy, Record, notices, the last text), Quick settings (Language, Speech model, AI cleanup, Microphone, Sounds, Mute other audio while dictating), four number tiles, Words per day, Recent with a Copy button on each row, Show more |
| Transcribe | Home > Transcribe tab, or drop an audio file on the window | Drop zone with Choose Files, notices, Options (Model, Language, Translate to English), Queue with Copy, Export, Show in History, Retry, Remove |
| Read aloud | Home > Read aloud tab, or drop a text file on the window | Status, Export Audio, Play, the text, Open Text File, Voice model, Voice, Speed, notices, Advanced (Mix voices, Format) |
| History | Sidebar > History, or Home > Show more | Search, Select, Clear all, the list, suggestions with Add and Never suggest this, Show more |
| History, choosing rows | History > Select | Number of rows, All, TXT, SRT, VTT, JSON |
| History detail | A row in History or in Recent | Back, Copy original, Copy, Export, Transcribe again, Delete, the player, the text in each step, App, Model, Language, Result, When, Timing |
| Dictionary | Sidebar > Dictionary | Write as, Heard as, Add, Add a word from a correction (Use copied text, Edit last dictation), your words, Word lists |
| Word list preview | Dictionary > Word lists > Preview | Name, number of words, the words, Done |
| Models | Sidebar > Models | Device menu, Benchmarks (web page), Speech model in use now, Models on this computer, Speech to Text, Text cleanup, Text to Speech |
| Model details | Models > the (i) button | Description, languages, accuracy, speed, compression, memory, size, license, status, source, folder, checksum, Delete, Done |
| Devices | Sidebar > Devices | Use models on other devices, Do not load models on this computer, the order for speech and for cleanup, Your devices with Add API Service and Add Device, Cleanup options, AI cleanup (where it runs), Sync with Start Sync and Enter Sync Key, or Sync Now, the sync key with Show and Copy, and Stop Syncing |
| Right-click menus in Devices | Right-click a row | Move, add to or remove from a list, Details, Share, Forget |
| Add a Device > Remote | Devices > Add Device, or Models > Device > Add Device | Search, machines with Set Up, a field for another machine, six setup steps |
| Add a Device > Online cleanup | The same sheet, second tab | Service, Address, Model, API key, free models, Cancel, Add |
| Add or Edit API Service | Devices > Add API Service, or Details of a service | Provider, Name, Base URL, API key, Load Model List, Speech-to-text, Text cleanup, Remove, Cancel, Save |
| Device details | Devices > the (i) button of a device | In memory, Run on, Threads, Keep the speech model loaded, When the model is not used, Status with Check Now, Name, Remove Device, Share |
| Share a server | Devices > Share on a server | Share this server, Local network, Tailscale, addresses with Copy, new key, people with a key, Revoke, Generate key |
| Settings sidebar | Sidebar > Settings, tray > Settings, macOS menu > Settings | Back and eight pages. The last page opens again. |
| Settings search | The search field in Settings | Matching settings of every page, with a link to the page |
| Settings > General | Settings > General | Launch at login, Start hidden, Dictation bar, Updates, Advanced |
| Settings > Dictation | Settings > Dictation | Record, the last text, Language, Keep dictation audio, Advanced |
| Settings > Shortcuts | Settings > Shortcuts | Six shortcuts, each with a field, a switch and a reset button, Advanced |
| Settings > Audio | Settings > Audio | Microphone with Test, Mute other audio while dictating, Sounds, Sound volume, Microphone boost, Advanced |
| Clearer speech | Settings > Audio > Advanced > Clearer speech > Adjust | Sample, Remove low rumble, Bass, Treble, Noise reduction, Reset to Auto, Find best settings, Done |
| Find best settings | Clearer speech > Find best settings | Three lines to read, Record, progress, up to five results with play and Use |
| Settings > Read aloud | Settings > Read aloud | Voice model, Voice, Speed, Preview, Advanced |
| Settings > Cleanup | Settings > Cleanup | Clean up text, AI cleanup, AI model with its download, Spoken punctuation, Device for AI cleanup, Profile, the profiles |
| Prompt | Settings > Cleanup > Edit or View on a profile | The prompt, Tone and Format for one model, what is sent, Reset to Default, Done |
| Settings > Permissions | Settings > Permissions | macOS: Microphone, Accessibility, Input Monitoring. Windows: Microphone, Admin apps, Shortcuts in other apps. Linux: display system, Microphone, tray icon. |
| Settings > Advanced | Settings > Advanced | Use the GPU (macOS), Threads, Data folder |
| Setup 1: Permissions | First start | The same rows as Settings > Permissions, Continue |
| Setup 2: Microphone test | After step 1 | Microphone menu, Test, level, the text Hushpen heard, Back, Continue |
| Setup 3: Speech model | After step 2 | Eight models with download, Back, Continue |
| Setup 4: Shortcut practice | After step 3 | "Hold the key, say a sentence, then let go.", Record, the text, Back, Continue |
| Setup 5: Updates | After step 4 | Check for updates, Back, Finish |
| Repair page | Opens at start when a permission is gone | The Permissions rows, Continue |
| Update banner | Above every page while an update waits | Version, Not now, Download and install, Restart to update, or Open release page |
| About page | Sidebar > About | Version, Check for Updates, links, licenses, log folder, Animation, This copy of Hushpen |
| About window | Tray > About Hushpen, macOS menu > About Hushpen | Version, Check for Updates, Website, Licenses, Forum, Support |
| Tray menu | The tray icon | Start or Stop dictation, Paste last transcript, Record a meeting, Show Hushpen, Settings, About Hushpen, Quit |
| Menu bar (macOS) | The top of the screen | Hushpen, Edit, Window, Help (Ask on the forum, Email support) |
| Dictation bar | Shows during a dictation, or always with "Show between dictations" | Start, Cancel, Finish, Stop reading, Undo paste, Recover, Add to Dictionary, Open history, or a message |
| Notification: transcripts are ready | After files are transcribed | Copy |
| Notes list | Sidebar > Notes | Search, Record meeting, New note, notes and meetings |
| Note | Notes > a note | Back, Copy, Delete, Title, the text, to-do items |
| Meeting | Notes > a meeting | Back, Copy, Delete, Title, status with its button (Stop recording, Open Models or Try again), speakers with a name field, the text by speaker |
| Rows for notes | Settings > Dictation | Voice notes. Where Hushpen can notice a call, also Record calls and Never record calls in. |
| Tray entry for meetings | Tray menu | Record a meeting, Record this call, or Stop recording |
| Dictation bar for notes and calls | After a note, or when a call starts | Insert as text, Keep as note, Remove note, Record, Not now, Stop recording, Keep recording |

### 7b. Dead ends

Two pairs were the same problem and are one row each: the shortcut notice on Settings > Dictation
(row 5), and the wrong page name in the Text cleanup help (row 40).

| # | Where | What went wrong | State |
|---|---|---|---|
| 1 | Home | No way to start a dictation. The only Record button was on Settings > Dictation. | Fixed here: Record is at the top of Home. The empty list still does not name the shortcut. |
| 2 | Dictation bar and tray, no speech model | The message began with an error code and named Models, with nothing to click. With the bar off, nothing showed. | Fixed here: the code is gone, and the window opens on Models. |
| 3 | Dictation bar and tray, setup not finished | A text for developers and no button. | Fixed here: the text is "Finish setup in the Hushpen window first.", and the window opens. |
| 4 | Dictation panel, Edit by voice needs AI cleanup or another model | The notice named a page and had no button. | Fixed in wave 3: Home shows the reason until it is gone, with Open Cleanup when AI cleanup is off and Open Models when it needs another model. Until then the reason showed only on the flow bar, for a moment. |
| 5 | Dictation panel, shortcuts are off | The notice had no button. | Fixed here: Open Permissions. |
| 6 | Settings > Audio, microphone problem | The notice had no button. | Fixed here for a missing permission: Open Permissions. Fixed in wave 3 for "No microphone is available" and a microphone that does not start: Try Again. |
| 7 | Transcribe, no speech model | Choose Files was off, and the notice had no button. | Fixed here: Open Models on the Model row. |
| 8 | Transcribe, Model row | It said "Change it in Models" without a link. | Fixed here: Open Models. |
| 9 | Transcribe, Translate to English is off | The reason showed only under the mouse pointer. | Fixed here: the reason is on the row. |
| 10 | Read aloud, the voices could not be listed | "Try again in a moment", but no button. | Fixed here: Try Again. |
| 11 | Read aloud, Format | A menu with one choice, WAV. | Fixed in wave 3: plain text. |
| 12 | History, empty | "Dictate something" without saying how. | Fixed here: it names Record on Home and the shortcut. |
| 13 | History detail, audio gone | It did not say why the audio is gone or where to change it. | Fixed here: it names the setting "Keep dictation audio". |
| 14 | Dictionary, Add a word from a correction | The steps were hard to follow, and the last dictation is not on the page. | Fixed in wave 3: Edit last dictation opens the text on the page, and Use correction fills in the word. Use copied text still works. |
| 15 | Transcribe queue on Windows and Linux | The space bar does nothing. Quick Look is macOS only. | Fixed in wave 3: the space bar opens the selected file in its app, and the page says so when the file is not there anymore. |
| 16 | Export on macOS and Windows | When the system's save dialog fails, there is no second way. | Fixed in wave 3: the file is saved in the folder the dialog would have opened, under a free name, and the notice names it. |
| 17 | A page that could not load | "Nothing here yet." | Fixed here: the text says to quit Hushpen and open it again. |
| 18 | Dictation panel, processor too old | The text did not say that a model on another device still works. | Fixed here: it says so and names Devices. |
| 19 | Settings > Cleanup, AI cleanup on | A large download started, and the page did not show the model or the progress. | Fixed here: the AI model row is on the page. |
| 20 | Settings > Cleanup, no model fits this computer | A notice without a next step. | Fixed in wave 3: the notice says that another device can run it and has Open Devices. |
| 21 | Settings > Cleanup, the download failed | No way to try again on the page. | Fixed here: Download is on the AI model row. |
| 22 | Settings > Cleanup, where AI cleanup runs | The setting is in Devices, and the page did not say so. | Fixed here: Device for AI cleanup with Open Devices. |
| 23 | Settings > Cleanup, profiles | Profiles can be changed while AI cleanup is off, where they do nothing. | Fixed here: the row says "Used only while AI cleanup is on." |
| 24 | Edit by voice, wrong model | The message sent people to Settings > Cleanup, which had no model menu. | Fixed here: it names Models, and the menu is on both pages. |
| 25 | Settings > Shortcuts, shortcuts do not work | The text named the Permissions page without a link. | Fixed here: Open Permissions. |
| 26 | Settings > Shortcuts, other reasons | No Retry on the page. | Fixed here: Open Permissions, where Retry is. |
| 27 | Settings > Shortcuts, a shortcut that is off | The field is gray and does nothing, without a reason. | Fixed in wave 3: while a shortcut is off, the line under the list says to turn it on to change its keys. |
| 28 | Find best settings, the speech model failed | The text names Models. The sheet has to be closed first, and there is no button. | Fixed in wave 3: Open Models, which also closes the sheet. |
| 29 | Settings > Dictation, the model does not know the language | The text named Models without a link. | Fixed here: Open Models. |
| 30 | Settings > Dictation, Language is off for an English model | The reason showed, the way out did not. | Fixed here: a line with Open Models. |
| 31 | Settings > Advanced, Data folder | Change was gray while the microphone recorded, without a reason. | Fixed here: Change stays on, and a click says why it has to wait. |
| 32 | Devices, API key with a space | Nothing happened. The error was never shown. | Fixed here: the error shows under the field. |
| 33 | About window, a link does not open | Nothing shows. The error shows only on the About page. | Fixed in wave 3: the error takes the last line of the window. |
| 34 | Settings search for "language" | It does not find the dictation language. | Fixed in wave 3: the search shows the Language row. |
| 35 | Settings > Read aloud, help text | It named a page "Manual" that no label uses. | Fixed here: "the Read aloud tab on Home". |
| 36 | Models, When the model is not used, on macOS and Windows | A menu with one choice, Unload. | Fixed in wave 3: plain text. |
| 37 | Settings, rows that depend on a switch | Position and Sound volume stayed on while their switch was off. | Fixed here: they are hidden while the switch is off. |
| 38 | Permissions > Microphone, Linux | No button and no steps. | Fixed in wave 3: Learn more shows the steps while no microphone is found. |
| 39 | Settings > Audio, Linux without a tool for the sound output | "Mute other audio" could be switched on but did nothing. | Fixed here: the switch is off and gives the reason. |
| 40 | Models, Text cleanup help | It sent people to Settings, where the model menu was not. | Fixed here: it names the group on the same page. |
| 41 | Models, no device is ready | The text names Devices and has no button. | Fixed in wave 3: Open Devices. |
| 42 | Models, the memory rule of a server | The text names Devices and has no button. | Fixed in wave 3: Open Devices opens the details of that server. |
| 43 | Models, a delete or a download that cannot start | The click did nothing that could be seen. | Fixed here: the reason shows at the top of the page. |
| 44 | Models, a failed download | The notice has no Try Again and cannot be closed. | Fixed in wave 2: the notice has Try Again, which continues the download, and Dismiss. |
| 45 | Devices, the first switch is off | Add Device and Add API Service were gray, without a reason. | Fixed here: both work. |
| 46 | Pairing while the first switch is off | The new device was saved but never used. | Fixed here: pairing turns the switch on. |
| 47 | Devices, an empty list | "+ Add" shows only under the mouse pointer. The keyboard cannot reach it. | Fixed in wave 3: while a list is empty, "+ Add" always shows on the devices that can fill it. When none can, the text says to add a device or an API service. |
| 48 | Add a Device > Remote, setup failed | No Try Again and no way back to the list. | Fixed in wave 2: Try Again sets up the same machine, and Back shows the list. |
| 49 | Add a Device > Online cleanup | Add is gray and does not say what is missing. | Fixed in wave 3: a line under the fields names the next thing to enter. |
| 50 | Add API Service | The button is gray until one of two switches is on, without a reason. | Fixed in wave 3: a line under the switches says so, also for Claude, which has no speech-to-text. |
| 51 | Device details, When the model is not used | Gray without a reason when the device has only one rule. | Fixed in wave 3: plain text. |
| 52 | Device details, Load | "No model is picked for this part yet." did not say where to pick one. | Fixed here: "Choose a model in Models first." |
| 53 | Device details, In memory could not be read | No Try Again. | Fixed in wave 3: Try Again. |
| 54 | Share a server, no address | The sheet has to be closed and opened to check again. | Fixed in wave 3: Check Again. |
| 55 | Share a server, the server is too old | "Run Add Device again" has no button. | Fixed in wave 3: Add Device, with the address of the server filled in when it was added over SSH. |
| 56 | Setup 2, no sound was heard | No choice of microphone, no Back, no Skip. With the wrong default microphone the setup cannot be finished. | Fixed here: a microphone menu and Back. The test still has to pass. |
| 57 | Setup 4, no usable speech model | It always said "Download the speech model first.", and there was no way back to that step. | Fixed here: it shows the real reason, and Back opens the model step. |
| 58 | Repair page, no microphone connected | It covered the whole app until a microphone was connected, and said that a permission was lost. | Fixed: without a microphone the app opens as usual. |
| 59 | Setup, Continue is gray | It did not say what is missing. | Fixed here: a line beside it says what to do first. |
| 60 | Add a Device > Remote on Windows | The SSH config file was never found, so the list was empty. | Fixed here: Hushpen looks in the Windows user folder. |
| 61 | Record meeting on macOS and Linux | It recorded only the own microphone and did not say so. | Fixed: from macOS 14.6, and on Linux with PipeWire, it records the computer's sound too. Elsewhere the list and the meeting say "Recording your microphone only, not the computer's sound". |
| 62 | Record meeting on Windows | When the computer sound could not be recorded, only the microphone was recorded, and nothing said so. | Fixed here: the same text. |
| 63 | A meeting without a speech model | The text named Models and had no button. | Fixed here: Open Models. |
| 64 | A meeting that does not start | The reason showed only on the dictation bar. With the bar off, nothing showed. | Fixed here: the Notes page shows it until the next recording. |
| 65 | An open meeting that records | It could not be stopped from its own page. | Fixed here: Stop recording. |
| 66 | Notes, empty | "Say 'Take a note'" also showed when voice notes were off. | Fixed here: then it names only New note. |
| 67 | A meeting without words yet | Copy was gray without a reason. | Fixed here: the reason shows under the mouse pointer. |
| 68 | A meeting whose recording is gone | "Try again" can never work. | Fixed in wave 3: the button is gone once Hushpen knows that the recording was deleted. Hushpen itself keeps the recording until the transcript is there. |
| 69 | The recording of a meeting | It is deleted after 7 days, or earlier when recordings take too much space. The app did not say so. | Fixed here: Record calls says it. |
| 70 | A meeting longer than 2 hours | The recording stopped without a message. | Fixed here: the bar and the Notes page say why. |
| 71 | Meeting settings on macOS and Linux | There were none, so a search for "meeting" found nothing. | Fixed from macOS 14.6, and on Linux with PipeWire. Elsewhere Hushpen cannot notice a call. |

### 7c. Texts

Curly braces stand for a value, such as a name or a number. Seven texts of Settings also appear on
other pages, or in more than one list, and are given once: the shortcut notice, the name "Shortcuts
in other apps", the two Input Monitoring texts, the tray text, the Edit by voice message and "Keep
the speech model loaded".

**Home, Dictation, History, Read aloud, Dictionary, dictation bar**

| Old text | New text |
|---|---|
| Streak | Days in a row |
| {n}x your typing | {n}x as fast as typing |
| vs typing at 40 wpm | vs typing at 40/min |
| wpm | words/min |
| Nothing here yet. | This screen could not load. Quit Hushpen and open it again. |
| onboarding is not finished: no dictation can start yet | Finish setup in the Hushpen window first. |
| ENGINE_NO_MODEL: A speech model is needed before you can dictate. Get one in Models. | The same text without the code |
| Command mode needs AI cleanup or the endpoint | Turn on AI cleanup to edit by voice |
| Command mode needs Qwen3.5 2B. Choose it in Settings > Cleanup. | Choose Qwen3.5 2B in Models to edit by voice |
| Command mode needs Qwen3.5 2B | Editing by voice needs Qwen3.5 2B |
| Secure input is on, so Hushpen did not paste. (first sentence) | An app is protecting a password or other secret text, so Hushpen did not paste. |
| Fixed word | You corrected a word |
| The microphone dictation listens on. | The microphone Hushpen records from. |
| Plain text or Markdown, up to 1 MB. Speech starts after the first sentence. | It stays. It is plain and true. |
| Blend voices | Mix voices |
| Blend with | Mix with |
| The blend is full | 4 voices is the most a mix can have |
| 1 more voice fits | You can add 1 more voice |
| {n} more voices fit | You can add {n} more voices |
| Weight | Amount |
| For Export Audio | The file type Export Audio saves: 16-bit, 24 kHz, mono |
| `Search or @a, >=b, @uk` (search field of the voice list) | Name, accent or gender |
| `@a >=b b- @female @male @us @uk` (hint of the voice list) | A is the best quality, F the worst. (The short codes still work.) |
| A letter such as "A-" behind a voice | The letter stays. The line above the list says what it means. |
| Every detail, for other apps | All data with times, for other programs |
| Copied only | Copied, not pasted |
| Never | Never suggest this |
| Hide until reprocessed | Hide this suggestion |
| {heard} → {write}? | Write "{write}" instead of "{heard}"? |
| The audio of an imported file is not kept, so it cannot be played or reprocessed. | Hushpen does not keep the audio of a file you transcribed, so it cannot be played or transcribed again. |
| Audio removed. This transcript cannot be played or reprocessed. | Audio removed. This transcript cannot be played or transcribed again. |
| The audio of this transcript is not available, so it cannot be played or reprocessed. | The audio of this transcript is not available, so it cannot be played or transcribed again. |
| Reprocess | Transcribe again |
| Reprocessing... | Transcribing again... |
| Reprocess failed. {reason} | Could not transcribe again. {reason} |
| Another transcript is being reprocessed. Wait for it to finish. | Another transcript is being transcribed again. Wait for it to finish. |
| Reprocessing was canceled. | Transcribing again was canceled. |
| Reprocessing could not start. Try again. | Transcribing again could not start. Try again. |
| Raw text | Text as heard |
| After the rules | With your dictionary |
| Engine (History detail) | Voice model |
| This transcript has no AI cleanup to look past. | AI cleanup did not change this transcript, so there is no original text to copy. |
| Text cleanup (LLM) | AI cleanup |
| Stage times overlap or include work before Stop. | These steps ran at the same time, or started before you stopped speaking, so they do not add up to the total. |
| Learn a correction | Add a word from a correction |
| Copy your corrected last dictation. Review the change above, then choose Add. | Fix a word in your last dictation, then Add. |
| Compare clipboard | Use copied text |
| Copy the full last dictation with one short correction. Keep at least two other words unchanged. | Fix one word or phrase in your whole last dictation. Keep at least two other words. |
| Packs | Word lists |
| Words of a pack that is on count like your own. Your words come first. | Hushpen uses these lists together with your own words. Your own words come first. |
| Use this pack | Use this word list |
| Private dictation, ready at login (Linux start entry) | Starts Hushpen when you log in |

**Settings, shortcuts, cleanup, updates, About**

| Old text | New text |
|---|---|
| Flow bar | Dictation bar |
| Show the flow bar | Show the dictation bar |
| Show when idle | Show between dictations |
| A start at login shows only the tray icon. | When Hushpen starts at login, it shows only its tray icon. (macOS: menu bar icon) |
| Hands-free | Dictate without holding a key |
| Starts a session. Use it again to stop. | Use the shortcut to start dictating. Use it again to stop. |
| Off. Hands-free still starts with this key. | Off. Pressing twice still dictates. Turn it on to change it. |
| Command mode | Edit by voice |
| Hold to speak an instruction for the selected text. | Hold the key and say what to change in the selected text. |
| Global keys are not running. | Shortcuts are not working right now. |
| Global keys are not running. Retry in Settings > Permissions. | Shortcuts are not working right now. Open Settings > Permissions to fix it. |
| Global keys | Shortcuts in other apps |
| Global keys are not running. Use the record button in Hushpen instead. | Shortcuts are not working right now. Use the Record button in Hushpen instead. |
| Hushpen can hear the hold key. | Hushpen can detect when you press the hold key. |
| Allow Input Monitoring so Hushpen can hear the hold key. | Allow it so Hushpen can detect when you press the hold key. |
| No tray watcher was found. Keep the Hushpen window open to use its controls. (Linux) | This desktop does not show tray icons. Keep the Hushpen window open to use its controls. |
| Input boost | Microphone boost |
| Audio enhance | Clearer speech |
| A short cue marks the start and end of a dictation. | A short sound plays when a dictation starts and when it ends. |
| How loud the cues play. | How loud the start and end sounds play. |
| Shapes the microphone so the transcript gets more words right. | Changes the microphone sound so the transcript gets more words right. |
| Low cut | Remove low rumble |
| Cuts rumble below this pitch. | Removes deeper sounds. |
| Lower it to take out boom. | Lower it if you sound muffled. |
| Raise it for crisper speech. | Raise it for clearer consonants. |
| {n} s, plays with the values below | {n} s recorded. Play it to hear the settings below. |
| The take could not be read. Record again. | The recording could not be read. Record again. |
| The take was too short. Record again. | The recording was too short. Record again. |
| Every setting got the same words right, so Auto stays. | Every setting gave the same result, so Hushpen keeps Auto. |
| A language model fixes self-corrections. | An AI model fixes the text when you correct yourself while speaking. |
| AI source | Where AI cleanup runs |
| OpenAI-compatible endpoint | OpenAI-compatible API service |
| Cleanup source | AI cleanup |
| Local models | Models on this computer |
| Endpoint | API service |
| Checks that the endpoint answers. | Checks that the API service answers. |
| The endpoint reads this before each text. | The API service reads this before each text. |
| Custom prompts and Command Mode | Editable prompt and editing by voice |
| English cleanup with fixed controls | English only. You pick the tone and format, but cannot edit the prompt |
| Not downloaded. Dictations use the rule text until it is ready. | Not downloaded. Until it is ready, dictations get the basic cleanup only. |
| If the model runs out of room, Hushpen uses the rule text. | If the text is too long for the model, Hushpen uses basic cleanup. |
| The file failed its check. Download it again. | The downloaded file is damaged. Download it again. |
| Paragraphs in your own voice | Paragraphs that keep your wording |
| Styling | Tone |
| Structure | Format |
| Control line | Sent settings |
| Not sent. The check after cleanup keeps them. | Not sent. Hushpen checks the result and keeps them. |
| {n} cleanups, sent as earlier turns | {n} example cleanups are sent with the prompt |
| S1-mini works only with this exact prompt. Pick how the text reads. | This model's prompt cannot be edited. Pick the tone and format below. |
| Load before you speak | Keep the speech model loaded |
| Keep {name} ready when local speech is enabled. Uses about {size}. | {name} stays loaded, so dictation starts at once. Uses about {size}. |
| Keep {name} ready for dictation. Uses about {size} while on. | Keeps {name} loaded so dictation starts at once. Uses about {size} while on. |
| Stays loaded while Load before you speak is on | Stays loaded while "Keep the speech model loaded" is on. In the sheet of a server: Stays loaded while the switch above is on |
| Page out | Move to disk |
| After the idle time, the model moves to swap and stays loaded. | After the idle time, moves the model to disk. The next dictation brings it back. |
| When idle | When the model is not used |
| Engine (heading) | Speech engine |
| Metal runs the speech and AI models faster. | The graphics chip runs the speech and AI models faster. |
| The read-aloud shortcut and Manual > Read aloud use this voice. Kokoro runs on this computer. | The read-aloud shortcut and the Read aloud tab on Home use this voice. All voice models run on this computer. |
| Your installer owns updates. The release page has the download. | Hushpen cannot update this install. Get it from the release page. |
| Private dictation that stays on this Mac | Dictation that runs on this Mac |
| Private dictation that stays on this computer | Dictation that runs on this computer |
| The glow behind the icon breathes slowly. | The glow behind the icon slowly fades in and out. |
| This install | This copy of Hushpen |

**Models, Devices, setup, permissions**

| Old text | New text |
|---|---|
| Cohere Transcribe 2 Nano is the default. Parakeet TDT-CTC 110M is the small pick for English. Nemotron Unified types as you talk. Use Whisper for other languages or translation. | Turns your speech into text. Each model says which languages it supports and if it can translate. |
| Fixes grammar and punctuation when AI cleanup is on. Choose the model in Settings. | Fixes grammar and punctuation when AI cleanup is on. |
| {name} did not answer. It may be asleep or offline. The list shows what {name} had last time. | {name} did not answer. It may be in sleep mode or switched off. The list shows the models {name} had when it last answered. |
| Failed verification | File damaged |
| {name} failed verification: what is on disk is not the pinned {source} download, so it is never used. Download it again to replace it. | The file of {name} on this computer does not match the expected {source} download, so Hushpen does not use it. Download it again. |
| In use (heading) | Speech model in use now |
| Fold In use | Hide the details of the model in use |
| Open In use | Show the details of the model in use |
| Pages out after {n} minutes idle (Linux) | Moves to disk after {n} minutes idle |
| Page out (Linux, model in use) | Move to disk |
| In use (cleanup model) | Used for cleanup |
| {rule} · change it in Devices | {rule}, with an Open Devices button that shows the details of this server |
| No device in the route is ready. Check Devices or add This computer to the list. | None of the devices set to run this is ready. Open Devices and check them, or add This computer to the list. |
| Asleep (Models, a server) | Models unloaded |
| Quantization | Compression |
| SHA-256 | Checksum (SHA-256) |
| Fast mode shows text as you speak. Supports 25 European languages. | Shows the text while you speak. 25 European languages. |
| Natural English voices for Read aloud, made on this computer. | English voices for reading text aloud. You can mix two or more voices. |
| Fallback | Backup |
| Asleep (Devices) | Models unloaded |
| Asleep on the lists means this rule unloaded the models. | The list of devices says "Models unloaded" after this happens. |
| Like other models | Same rule as the speech model |
| Where to look | Kind of device to add |
| From ~/.ssh/config and tailscale status. A machine in both shows once. | From your SSH config and Tailscale. A machine in both is listed once. |
| The host listens on port 47321. Audio uses the pairing key, not SSH. | The server uses port 47321. The pairing key, not SSH, encrypts the audio. |
| An invented machine name as the example in the field for another machine | An example of a server name and of an address |
| Copy the model host | Copy the Hushpen server program |
| Install the model host | Install the Hushpen server program |
| Start the model host | Start the Hushpen server program |
| The model host download was damaged. Try again. | The download of the Hushpen server program was damaged. Try again. |
| The model host did not start. (first sentence) | The Hushpen server program did not start. |
| Could not download the model host for this version. (first sentence) | Could not download the Hushpen server program for this version. |
| The model host for this Hushpen version is older than this app and cannot pair. (first sentence) | The Hushpen server program for this version is older than this app and cannot pair. |
| The model host is running, but this computer cannot reach port {port} on the server. (start) | The Hushpen server program is running, but this computer cannot reach port {port} on the server. |
| Your tailnet, such as {address} | Your Tailscale network, such as {address} |
| Your own dictation goes first. | Your own dictation is handled before requests from people you share with. |
| Add Endpoint... | Add API Service... |
| Edit Endpoint | Edit API Service |
| Add Endpoint | Add API Service |
| Use this endpoint for | Use this service for |
| Endpoint name | Name of the service |
| Fetch Models | Load Model List |
| ★ {model} | {model} (recommended) |
| Copy the address and key into Devices → Add Endpoint on the other computer. | Copy the address and key into Devices → Add API Service on the other computer. |
| Hushpen lost something it was allowed to use before. Allow it again to go on. | Your system no longer lets Hushpen use something it could use before. Allow it again to continue. |
| Hushpen needs a few things from your system. Each line shows where it stands now. | What Hushpen needs from this computer, and if it works now. |
| Info (beside a microphone that works, Linux) | Ready |
| You will see the level move and then your words. | The bars move while you speak. |
| Words show here after the speech model is downloaded. The level works now. | Your words show here only after you download a speech model, in the next step. |
| X11 session (Linux) | Display system (X11) |
| Global keys and paste need an X11 session (Linux) | Shortcuts in other apps and paste work only on X11, not on Wayland. |
| Input Monitoring comes with Accessibility. Turn Hushpen on in the list that opened. | macOS allows Input Monitoring with Accessibility. Turn Hushpen on in the list that opened. |
| Reading your words (microphone test) | Turning your speech into text |
| Reading your words (practice) | Turning your speech into text |
| The words could not be read. The microphone works. Try again in a moment. | The speech could not be turned into text. The microphone works. Try again in a moment. |
| Download the speech model first. (for every reason) | The real reason |

Two texts stay as they are. "Benchmarks" opens a web page with test results. "Off unless you turn it
on. Hushpen never updates by itself." is plain, but Settings also has "Install updates
automatically", so the second sentence is true only while that switch is off.

**Notes and meetings**

| Old text | New text |
|---|---|
| Writing it down... | Transcribing... |
| Waits to be written down | Waiting to be transcribed |
| It could not be written down. | The meeting could not be transcribed. |
| A speech model is needed to write this down. Get one in Models. | Download a speech model in Models to transcribe this meeting. |
| The meeting could not start. Try again. | The transcription could not start. Try again. |
| The recording could not be finished. | The recording file could not be closed. |
| That meeting is gone. | This meeting was deleted. |
| That meeting is not waiting for another try. | This meeting has not failed, so there is nothing to try again. |
| The sound of this meeting is gone. | The recording of this meeting was deleted. |
| The sound of this meeting could not be read. | The recording file of this meeting could not be read. |
| Delete this meeting with its sound and its words? | Delete this meeting, its recording and its transcript? |
| Tell the others that you record | Tell the others you are recording |
| Insert instead | Insert as text |
| Only clear commands | "Take a note", then a pause |
| Most commands | "Take a note", no pause needed |
| Every command | Also "Remind me to" |
| Say "Take a note" first, and the words are saved, not typed. | Start a dictation with these words to save it as a note. The text is then not typed. |
| When another app uses the microphone for a call. | When a call starts in an app such as Zoom. A recording stops after 2 hours and is deleted within 7 days. The transcript stays. |
| No notes yet. Say "Take a note" at the start of a dictation, or press New note. | No notes yet. Press New note, or start a dictation with "Take a note" and a pause. |
| Never ask for | Never record calls in |
| Them | Other person |

## 8. iOS

The iPhone branch (#194) is merged into this branch. The tables show the code of this branch. It was
written without a Mac: only the syntax was checked, nothing was built or tried on a device yet.

Wave 2 was written without a Mac too. On Linux, its settings and dictation logic was type-checked
against the Rust bindings with stand-ins for Apple's modules, and the four tests of the saved choices
passed. Its screens and keyboard changes were only syntax-checked. None of it was built with Xcode.

It added these pages and controls:

| Screen | How to get there | What is on it |
|---|---|---|
| Cleanup Preset | Settings > Cleanup Preset | The presets with a check at the chosen one, an edit button for each prompt, New Preset |
| Dictionary | Settings > Dictionary | The words, Add a Word, swipe to delete |
| Paired Computer | Settings > Advanced > Paired Computer | Encrypted Sync (start, join, Sync Now, Retry, show or hide code, stop), Speech, Cleanup, Address, Forget, Scan QR Code where supported, code, address and Pair. |
| Your Server | Settings > Advanced > Your Server | Address, API key, speech and cleanup model, one switch for each, Save |
| Export | History, the button at the top | Text, CSV, JSON |
| Clean up selected text | Keyboard, with text selected: the wand button | A cleanup model cleans up the text, also while Text Cleanup is off. The result takes the place of the selection. The microphone stays off. |
| Edit by voice | Keyboard, with text selected: the microphone button with waves | Say how to change the text. The result takes the place of the selection, or is copied if the selection is gone. |

### 8a. Screens

| Screen | How to get there | What is on it |
|---|---|---|
| Start page | While the app loads, or when it could not load | Hushpen, a spinner or the error, Try Again |
| First steps | First start | Welcome, Microphone, Keyboard, Model, Try Dictation. Each with one large button, most with Skip. Skip Setup at the top right opens Home. |
| Try Dictation | Home, History or Stats > Try Dictation, once the setup is done | The last page of the first steps: a text field to dictate into, Done |
| Tab bar | Always | Home, Notes, History, Stats, Settings |
| Home | Home tab | Quick Settings button, notices, Finish setup, Voice Note, Meeting, Recent, This week, Try Dictation |
| Quick Settings | Home > the button at the top | Speech model, Text Cleanup, Save Spoken Notes, Keep microphone ready, Allow Full Access (only while it is missing), Suggestions, Auto-Correction, Vibration, Left-handed keyboard, Done |
| Notes | Notes tab | Record a meeting, Record a voice note, search, All / Notes / Meetings, the notes by day |
| Note | Notes > a note | Edit, Delete, title, the text with speakers and times, Add speaker labels (a meeting without them), player, Share, Copy |
| Recorder | Home or Notes > Voice Note or Meeting | Title, clock, level, Delete, Done, Pause |
| History | History tab, or Home > See All | Search, cards by day with a copy button. Hold a card for Copy, Share, Save as Note, Delete. |
| History detail | A card on History or Home | Cleaned up / Original, the text, Details, Share, Copy, Save as Note, Delete |
| Stats | Stats tab, or the card on Home | Day / Week / Month / Year, rings, calendar, Trends |
| Settings | Settings tab, or keyboard > All Settings | Search and the sections in section 4 |
| Read Aloud | Settings > Read Aloud | Notice, text, Paste, Play, Voice, Speed, voice models with download and delete |
| Models | Settings > Models, Quick Settings > Speech model, or Home > Speech model | Speech to text, Text cleanup with its switch, Meetings with the speaker model, Storage |
| Storage | Settings > Storage, or Models > Storage | Space used, models and recordings with a delete button |
| Open-source licenses | Settings > Advanced > Open-source licenses | The list of licenses |
| Dictation page | Opens from the keyboard's microphone | While it records: level, time and how to go back. After that: the state, the text, and round buttons (Cancel, Recover, Models, Copy, Open Settings, Close). |
| Live Activity | Lock Screen and Dynamic Island during a dictation or a recording | State and timer, Pause, Done, and Turn off for the ready microphone |
| Keyboard, at rest | Hold the globe key, choose Hushpen | Undo typing, Redo typing, gear, suggestions, microphone button, the keys |
| Keyboard, listening | Tap the microphone | Cancel, time, level, Finish |
| Keyboard, after a dictation | Finish | Transcribing, Inserted with Undo, Paste failed with Copy or Dismiss, or a message |
| Emoji | Emoji key | Search, sections, the emoji, ABC, delete |
| GIFs | Emoji > GIF, only in a build with a GIF key | Turn On GIF Search, then the GIFs. A tap copies one. |
| Keyboard settings | Gear in the keyboard | Text Cleanup, Suggestions, Auto-Correction, Vibration, Left-handed keyboard, All Settings |

There is no widget for the Home Screen.

### 8b. Dead ends

| # | Where | What went wrong | State |
|---|---|---|---|
| 1 | Dictation page while it records | No button. Cancel and Finish are only in the keyboard. | By design: the person has to swipe back to the other app, and the keyboard there has both buttons. |
| 2 | Microphone off when a dictation starts | The page said "Not listening. Start again", and starting again failed the same way. | Fixed here: the page has Open Settings and says what to do. The keyboard says "The microphone is off for Hushpen. Open Hushpen to allow it." |
| 3 | Keyboard without Full Access | A short message without the path. | Fixed here: the message gives the whole path for 12 seconds, and the keyboard settings show it too. A keyboard without Full Access cannot open Settings. |
| 4 | A message in the keyboard | It took the place of the microphone until the text changed. | Fixed here: it goes after 6 seconds. |
| 5 | A speech model cannot be deleted | No delete button anywhere. | Fixed here: the Storage page has delete buttons, and Models has a row that opens it. |
| 6 | Keep microphone ready | Setting it to Off did not turn off the microphone that is ready now. If Live Activities are off, there is no Turn off button. | Fixed here: Off closes the microphone at once, and another time counts from that moment. |
| 7 | A meeting recorded without the speaker model | It never got speaker names, and nothing said so. | Fixed here: the note says so, opens Models, and has Add speaker labels. It makes the text again, so it asks first. |
| 8 | Use Text Cleanup is on without a model | Only the rules ran. The row had no link to get a model. | Fixed here: the row Cleanup model shows the model in use or None, and opens Models. |
| 9 | Models, Apple's model is off | "Turn it on in Settings", with no switch on the page. | Fixed here: the switch is on the page. |
| 10 | Settings, System Model: Unavailable | No reason and no next step. | Fixed here: the reason and what to do. |
| 11 | A damaged settings file | The app showed an error at start, and Try Again failed every time. | Fixed here: Hushpen keeps the file as `phone-damaged-{id}.json`, starts with the default settings and says so. |
| 12 | A failed transcription | "Open Hushpen to retry", but the recording is deleted and the app has no retry. | Fixed here in the text: "Transcription failed. Dictate again." There is still no retry, because the recording is not kept. |
| 13 | Messages about notes and models | They could not be closed and showed on pages they do not belong to. | Fixed here: they have a close button, and messages about the speaker model show on Models and Storage only. |
| 14 | Notes, microphone off | A text without a button. | Fixed here: Open Settings. |
| 15 | GIFs without Full Access | Gray boxes that never load, without a reason. | Fixed here: the reason and the path. |
| 16 | Gray microphone in the keyboard | A tap did nothing and gave no reason. | Fixed here: a tap tries again, and says what to do if that fails. |
| 17 | Home, History and Stats, empty | No button and no line that says how to start. | Fixed here: how to dictate, and Try Dictation once the setup is done. |
| 18 | Dictate inside the app | Not possible. Every message sent the person back to the keyboard. | Fixed here: Try Dictation opens a text field in Hushpen. It still uses the Hushpen keyboard. |
| 19 | Switches that need Full Access | They did nothing without it and did not say so. | Fixed here: Settings, Quick Settings and the keyboard settings say so. |
| 20 | Keep History | A shorter time deleted at once, without a question. | Fixed here: it asks first. |
| 21 | Dictation page, finished text | Only Close. When the paste failed, the text was hard to get. | Fixed here: Copy. |

### 8c. Texts

Curly braces stand for a value. All of these are fixed here, unless the row says "By design".

**App and keyboard**

| Old text | New text |
|---|---|
| You're all set. Head back to keep typing. | Go back and keep talking |
| Polishing the text. | Cleaning up the text. |
| Recover to transcribe what you said. | Tap Recover to turn the cancelled recording into text. |
| Seconds each | Seconds per dictation |
| +26% on last week | 26% more than last week (or fewer, or "Same as last week") |
| 12 times last week | 12 times as many as last week |
| Transcription failed. Open Hushpen to retry. | Transcription failed. Dictate again. |
| Hushpen ran out of time. Try again. | iOS stopped Hushpen before the text was ready. Try again. |
| This dictation session expired. Start again from the keyboard. | This dictation took too long and was stopped. Start again from the keyboard. |
| This keyboard session cannot receive text. | The keyboard cannot take this text. Start again from the keyboard. |
| This dictation session is no longer waiting. | This dictation was already started or ended. Start again from the keyboard. |
| This dictation session has ended. Start again from the keyboard. | This dictation has ended. Start again from the keyboard. |
| The dictation session could not be read. Start again from the keyboard. | The dictation could not be read. Start again from the keyboard. |
| Get (speech model on Home, Quick Settings, speaker labels in Settings) | Download |
| Get a speech model | Download a speech model |
| Not checked (Home) | Not verified |
| {size} · Not checked (Models) | {size} · Not verified. Tap the shield to verify. |
| Checking / Checking the file | Verifying / Verifying the file |
| Say it, keep it | Record yourself and get the text |
| Who said what | Record a meeting and get the text |
| A full ring is your usual {period}. | A ring is full when you match your average {period}. |
| Dictate something and your rings fill. | No dictations in this period yet. |
| Tomorrow the rings compare with today. | From tomorrow, the rings compare each day with your average day. |
| Next {period} the rings compare with this one. | From next {period}, the rings compare with your average {period}. |
| Dictate to start a streak | No days in a row yet |
| The last 30 days against the 30 before | The last 30 days compared with the 30 days before |
| Took 1.2 s | Transcribed in 1.2 s |
| Cleaned up with rules. | Cleaned up without an AI model: filler words, capitals and punctuation. |
| Cleaned up with a model. | Cleaned up with an AI model. |
| Rules / Model (History detail, Cleanup) | Basic rules / AI model |
| System Model | Apple's on-device AI model |
| The system model is first when available. Otherwise, Hushpen uses the selected downloaded model. If neither is ready, rules clean the text. (Settings) | Cleanup uses Apple's on-device AI model when this {device} has one. If not, it uses the cleanup model you downloaded in Models. With neither, or with the switch off, Hushpen only removes filler words and fixes capitals and punctuation. |
| The system model is first when available. Otherwise, Hushpen uses your selected downloaded cleanup model. Turn cleanup on in Settings. (Models) | Cleanup uses Apple's on-device AI model when this {device} has one. If not, it uses the cleanup model you chose here. |
| Allow Full Access to share dictation text with the app. | The keyboard needs Full Access to get the text from the Hushpen app. |
| Find notes in dictations / Find Notes | Save Spoken Notes, with a line in Settings that says which words start a note |
| A keyboard with a voice | A keyboard that types what you say |
| On this {device} | Your speech stays on this {device} |
| Let Hushpen hear you | Allow the microphone |
| The microphone is on only while you dictate or record. | Hushpen records only while you dictate or record a note. After a dictation the microphone stays ready for 5 minutes, and you can turn that off in Settings. |
| Tap the blue button, speak, and the text appears where you type. | Tap the blue microphone button above the keys, speak, and the text appears where you type. |
| Hold the globe key and choose Hushpen. Then tap the blue button and say something. | Hold the globe key and choose Hushpen. Then tap the blue microphone button above the keys and speak. |
| Try it | Try Dictation |
| Almost there | The speech model is still downloading |
| Waiting to become text | Not transcribed yet |
| Finding out who speaks | Detecting the speakers |
| The text did not work out. The recording is safe. | Transcription failed. The recording is kept. |
| Hushpen is recording. Stop that first. | Hushpen is recording a voice note or meeting. Finish it first. |
| Microphone on the Left / Left-Handed | Left-handed keyboard |
| Search KLIPY | By design: KLIPY requires these words in the search field. |
| KLIPY did not answer. Check your connection. | The GIF service did not answer. Check your connection. |
| Keyboard status could not be shared. Reopen the keyboard. | The keyboard could not save its state. Close the keyboard and open it again. |
| To dictate, allow Full Access for Hushpen in Settings. | To dictate: Settings > General > Keyboard > Keyboards > Hushpen > Allow Full Access. |
| Hushpen records your speech to turn it into text on this phone. (microphone question, also on an iPad) | Hushpen records your speech to turn it into text on this device. |

**App Store text**

| Old text | New text |
|---|---|
| Talk in any app and get clean text. | Free, open source dictation in any app. Removes filler words and adds punctuation. |
| turns your speech into clean text on the device | turns your speech into text on the device, removes filler words, and adds capitals and punctuation |
| PRIVATE BY DESIGN | PRIVACY |
| CLEAN TEXT | TEXT CLEANUP |
| microphone key | microphone button above the keys |
| "You're all set. Head back to keep typing." (review steps) | "Go back and keep talking" |
| On Home, tap Speech Model | On Home, under Finish setup, tap Speech model |
| Settings > Use System Cleanup | Settings > Use Text Cleanup |
| Camera | Hushpen scans the QR code on your computer to pair it with this device. |
| Local network | Hushpen connects to the computer or server that you pair or enter in Settings. |
| Pairing and Server Mode use the local network only | Removed. The app has neither. |
| you can delete them at any time | You can delete a model at any time. |
| The keyboard has no network code. | It uses the internet only for GIF search, and only after you turn GIF search on. A build without a GIF key leaves the sentence out. |
| the app contains no third-party content | With a GIF key the keyboard shows GIFs from KLIPY, which is third-party content. Without one there is none. |
| Data Not Collected (privacy answer) | Open: check this answer, and the age rating, before the upload of a build with a GIF key. |
| Private dictation. Free and open source. (feature image) | Stays. It says what the app is. |

The list of speech models in the App Store text now matches the models in the app.

## 9. Android

The app with the notes, the meetings and the first setup is merged into this branch. All rows
describe the code of this branch.

### 9a. Screens

| Screen | How to get there | What is on it |
|---|---|---|
| Welcome | First start | Microphone, keyboard, switch to Hushpen, speech model, Try It. Each step with Skip. Skip Setup at the top right opens Home. |
| Home | Home tab | The rows in section 4. While a note records, its card takes the place of the two record buttons. |
| Notes | Notes tab, or Home > See All | The rows in section 4 |
| Note | Notes > a note, or a note on Home | The rows in section 4. After a problem: the reason, Download a Speech Model (only when that is the reason), Try Again. |
| History | History tab, or Home > See All | Search, Export, Select, dictations by day with a copy button. Empty: Turn On the Keyboard, or Switch to Hushpen. |
| Dictation, one entry | A card on History or Home | Cleaned Up / Original, the text, Details, Share, Copy, Delete |
| Stats | Stats tab, or the week card on Home | Day / Week / Month / Year, rings, calendar, Trends |
| Settings | Settings tab | Search and the rows in section 4 |
| Keyboard Settings | Settings or Home > Keyboard Settings, or keyboard gear > All Keyboard Settings | The rows in section 4 |
| Dictation settings | Settings > Dictation | The rows in section 4 |
| Language | Settings or Home > Language, or Dictation > Language | Search, Auto, recent languages, all languages of the speech model |
| Models | Settings > Models, Home > Speech Model, the setup row, a download notification, keyboard > Speech Model, a keyboard message about a missing model | Refresh, speech models, AI Cleanup switch, cleanup models, Advanced with Delete |
| Read Aloud | Settings > Read Aloud, or the keyboard message about a missing voice | Try It, Speak, Voice, Speed, voice models with download, Advanced with Delete |
| Online Models | Settings > Advanced > Online Models | Use Online Models, Speech, Cleanup and Edits, Address, API Key, model names, Test Connection |
| Remote Devices | Settings > Advanced > Remote Devices | Encrypted Sync (start, join, Sync Now, Retry, show or hide code, stop), Use a Computer, one group for each computer, Scan QR Code or pair with Code and Address |
| Cleanup Preset | Settings > Cleanup Preset | AI Cleanup switch, presets, your presets, plus |
| Dictionary | Settings or Home > Dictionary | Words, plus |
| Storage | Settings > Storage, or the card on Home | Space used, filter, sort, items to choose, Delete |
| Open-Source Licenses | Settings > Open-Source Licenses | The list of licenses |
| Transcribe Audio | Share an audio file to Hushpen | Speech Model, Transcribe, one result for each file with Share, Copy, Retry |
| Picture picker for stickers | Keyboard > emoji > Stickers > Add | Android's own picker |
| New Word, or a word | Dictionary > plus, or a word | Write, Heard As, Delete Word |
| New Preset, or a preset | Cleanup Preset > plus, or the info button | Name, Prompt, Reset Prompt or Delete Preset |
| Edit Note | Note > the pencil | Title and text |
| Name of a speaker | Note > a speaker name | One field |
| Delete Older Dictations? | Settings > Keep History, a shorter time | Delete, Cancel |
| Delete questions | Every red row and every trash button | What is deleted, Delete, Cancel |
| Export menu | History > Export | Text, CSV, JSON |
| Notification: download | While a speech, cleanup, speaker or voice model downloads | Name, progress, Cancel |
| Notification: download failed | After a failed download | The reason. A tap opens Models, or Read Aloud for a voice. |
| Notification: recording | While a note or meeting records | Clock, Stop |
| Keyboard bar, tools | Always, at rest | Clipboard, Undo, Cleanup Preset, Language (the start set), gear, microphone |
| Keyboard bar, listening | Tap the microphone | Cancel, clock, level or the live words, the check mark |
| Keyboard bar, working | After the check mark | Loading the speech model, Transcribing, Cleaning up, Rewriting, Inserting |
| Keyboard bar, cancelled | After Cancel | Restore the Cancelled Dictation |
| Keyboard bar, cleaning selected text | Select text, then the Cleanup Preset tool | Cleaning up, 2 of 5, Cancel. Each part takes its place when it is ready. Then Cleaned up with Undo for 4 seconds and how many parts stayed as they were, or why the text was kept. |
| Keyboard bar, inserted | 4 seconds after a dictation | Undo |
| Keyboard bar, message | 4 seconds after a problem, 12 seconds with a button | The message. Open Hushpen when a speech model, a cleanup model, a voice or the microphone is missing. |
| Keys | Always | Letters, symbols, emoji, space, microphone, return. A tablet adds Tab, Caps Lock, Undo, Redo, Hide keyboard. |
| Keyboard quick settings | Gear in the bar | The rows in section 4 |
| Clipboard | Clipboard tool | Clips. A tap pastes, a long press shows Pin and Delete. |
| Cleanup Preset in the keyboard | Cleanup Preset tool while no text is selected, or the row in the quick settings | AI Cleanup switch while it is off, the presets |
| Dictation Language in the keyboard | Language tool, or the row in the quick settings | The languages |
| Emoji | Emoji key | Search, categories, text faces, GIFs, stickers |
| Emoji key menu | Hold the emoji key | Keyboard Settings, other keyboards, one-handed |
| One-handed strip and resize handle | One-Handed on, or the top edge of the keyboard | Move the keys to the other side, change the height |

### 9b. Dead ends

| # | Where | What went wrong | State |
|---|---|---|---|
| 1 | AI Cleanup is on without a cleanup model | Only the rules ran, and nothing said so. | Fixed here in Settings, on Home and in the keyboard: the row says what is missing, and "Download a Cleanup Model" opens Models. |
| 2 | Models, AI Cleanup is off | "Turn on AI Cleanup in Settings", with no switch on the page. | Fixed here: the switch is on the page. |
| 3 | Cleanup Preset, AI Cleanup is off | The same. | Fixed here: the switch is the first row. |
| 4 | Keyboard, Read Aloud without a voice | "Download this voice first." for 4 seconds, with no button. | Fixed here: "Download a voice model in Hushpen", and "Open Hushpen" opens Read Aloud. |
| 5 | Edit by Voice without a model that can do it | The message had no button and left out one of the ways. | Fixed here: "Open Hushpen" opens Models, and Models lists all the ways. |
| 6 | A failed dictation | "Dictation failed" without a reason or a retry. | The bar shows the reason and offers Retry transcription for four seconds if the recording is available, or opens the relevant settings for setup errors. Starting a new recording or leaving the field ends the retry. |
| 7 | Live Text while a computer or a server does speech | The switch stayed on and did nothing. | Fixed here, in Dictation and on Home: the switch is off and gives the reason. |
| 8 | Dictionary word without "Heard As" | Some speech models ignore it, but the row said "Spelling hint". | Fixed here: the row says "Not used by {model}. Add a Heard As text." |
| 9 | Speech model from the keyboard | No way to change it there. | Fixed here: Speech Model in the quick settings. |
| 10 | Delete a model | Only in Storage, not where the models are. | Fixed here: under Advanced on Models. |
| 11 | Online Models without a model name | The phone went on with its own model and did not say so. | Fixed here: "Not used yet. Enter a model name below." |
| 12 | Remote Devices, Use a Computer is on | Nothing happened while Speech and Cleanup were off for every computer. | Fixed here: "Not used yet. Turn on Speech or Cleanup for a computer below." |
| 13 | A note without a speech model | It showed an error code. Try Again failed again. | Fixed here: the page says that it needs a speech model, and "Download a Speech Model" opens Models. |
| 14 | A meeting without the speaker model | The card promised speaker names. The model was offered only after the meeting. | Fixed here: the card says "Without speaker labels", and the Notes page offers "Download Speaker Labels" before the meeting. |
| 15 | First tap on Voice Note or Meeting | It asked for the microphone and then did not record. | Fixed here: the recording starts as soon as the microphone is allowed. |
| 16 | Recording without permission for notifications | The notification with Stop may not show. The app asked only before a download. | Fixed here: the app also asks before a recording. Without the permission it still records, and Stop is in the app. |
| 17 | Download of a voice model | It ran only while the page was open and showed no notification. | Fixed here: it uses the same download service as the other models, with a notification, a queue and a retry. |
| 18 | A keyboard message with "Open Hushpen" | It was gone after 4 seconds. | Fixed here: it stays for 12 seconds. |
| 19 | History, empty | No button to set up the keyboard. | Fixed here: "Turn On the Keyboard" or "Switch to Hushpen" while the keyboard is not ready. |
| | Dictation in a password field | It is off, and the keyboard says so. | By design |

### 9c. Texts

Curly braces stand for a value.

| Old text | New text |
|---|---|
| Dictate to start one | No days in a row yet |
| Streak | Days in a Row |
| Get (speech model on Home) | Download |
| Not Checked (Home), Not checked (Models) | Not Verified, Not verified. The button on Models says "Verify {model}". |
| A full ring is your usual {period}. | A ring is full when you reach your average {period}. |
| Dictate something and your rings fill. | No dictations in this period yet. |
| Tomorrow the rings compare with today. | From tomorrow, each ring compares the day with today. |
| Next {period} the rings compare with this one. | From next {period}, each ring compares it with this {period}. |
| Dictate to start a streak | No days in a row yet |
| The last 30 days against the 30 before | The last 30 days compared with the 30 days before |
| Seconds each | Seconds per dictation |
| Tidy with Rules | Stays. The line under it says what it does: "Removes fillers and repeats, adds capitals and periods". |
| Rules always run on this {device}. The preset guides the cleanup model. | The rules run on this {device} without AI. AI Cleanup follows the chosen preset. |
| Uses the system model first. | Uses Android's built-in AI model while Hushpen is on screen, and the downloaded cleanup model in other apps. |
| The words you type in a minute. Stats compares your dictations with it for the time saved. | Your typing speed in words per minute. Stats uses it to work out the time dictation saved you. |
| Preset, Presets, Cleanup Presets | Cleanup Preset, in Settings, on the page, in the keyboard quick settings and on the tool in the bar |
| Keep Ready / After the keyboard closes | Keep Speech Model Loaded / For this long after the keyboard closes |
| A ready model writes at once when you finish. It uses memory while the keyboard is closed. | A loaded model starts transcribing immediately. It uses memory while the keyboard is closed. |
| Speech Threads | Processor Threads for Speech |
| Live Text | Stays. The line under it says what it does: "Shows words as you speak". |
| Start with the Keyboard | Start Dictating When the Keyboard Opens |
| Space Bar Trackpad | Move the Cursor with the Space Bar |
| "." Shortcut | Double Space Types a Period |
| Spelling hint | Helps Whisper models spell this word |
| A word alone is a spelling hint for Whisper models. With a "Heard As" text, Hushpen replaces that text in every dictation. | A word without "Heard As" only helps Whisper models spell it. Other models ignore it. With "Heard As", Hushpen replaces that text with the word in every dictation. |
| Hushpen writes this word your way. "Heard As" is what it hears instead, such as "hush pen". | Hushpen writes the word exactly as you type it here. "Heard As" is the wrong text it writes today, such as "hush pen". |
| Add names and terms Hushpen should spell your way. | Add names and terms so Hushpen spells them correctly. |
| Works while Hushpen itself is open. | Works only while the Hushpen app is on screen. The keyboard cannot use it in other apps. |
| The system model is first when available. Otherwise, Hushpen uses your selected downloaded cleanup model. Turn AI Cleanup on in Settings. | While Hushpen is on screen, it uses Android's built-in model if this {device} has one. In other apps, it uses the downloaded cleanup model you chose. |
| Models download again when you choose them. History, audio and clipboard items are gone for good. | You can download models again. Deleted history, audio and clipboard items cannot be restored. |
| Spoke {time}, Took {time} | Speaking time {time}, Processing time {time} |
| Natural English voices that run on this {device}. | English voices. They run on this {device}. |
| Hushpen reads this aloud on your {device}. Nothing you write leaves it. (sample text) | This is a test of the voice. |
| Edit by voice needs the system model with Hushpen open, a paired desktop, or an online model. | In the bar: "Edit by Voice needs a cleanup model other than S1-mini". On Models: "Edit by Voice needs one of these: a cleanup model other than S1-mini, a paired computer, an online model, or Android's built-in model while Hushpen is on screen." |
| Getting ready, Loading the model | Loading the speech model, Loading the voice |
| Recover | Restore the Cancelled Dictation |
| Back to the keys | Show the Keyboard |
| Speak Instead of Typing | Allow the Microphone |
| Hushpen writes down what you say. | Hushpen turns your speech into text. |
| Get a Speech Model | Download a Speech Model |
| The speech model is on its way. Type a few words until it is here. | The speech model is downloading. Type a few words while you wait. |
| Type a few words. What you skipped waits on Home. | Type a few words. You can finish the skipped steps on the Home page. |
| Your first words | Type or dictate here |
| Found in Dictations | Dictations That Look Like Notes |
| {n} dictations read like a note. | {n} dictations look like notes. |
| Speak a thought, or record a meeting with who said what. | Removed. The two record buttons are at the top of Home. |
| Speak a thought | Record yourself |
| With who said what | Labels each speaker. Without the speaker model: "Without speaker labels". |
| Get Speaker Labels | Download Speaker Labels |
| Writing down {percent} | Transcribing {percent} |
| Telling speakers apart {percent} | Labeling speakers {percent} |
| Not written down | Not transcribed |
| This recording could not be written down. | This recording could not be transcribed. |
| The recording is gone. | The recording was deleted. |
| Hushpen then writes the meeting down again, with who said what. | Hushpen transcribes the meeting again and labels each speaker. |
| This model tells up to 8 voices of a meeting apart. It runs on this {device}. | This model labels up to 8 speakers in a meeting. It runs on this {device}. |
| It cannot be brought back. | This cannot be undone. |
| Record a voice note or a meeting. Hushpen writes down what was said. | Record a voice note or a meeting. Hushpen transcribes it. |
