# Hushpen for Android: Google Play listing

Paste each field into Play Console as written. Limits are Google's, checked on 29 December 2026.
Package: `com.mandalsuraj.hushpen`. Default language: English (United States).

## Rules applied

The [metadata policy](https://support.google.com/googleplay/android-developer/answer/9898842) forbids
claims about rank or price in the title, icon and developer name, and repeated or unrelated keywords anywhere.
No other product is named in any field.

## Text fields

App name (30): `Hushpen: Private Dictation` (26)

Short description (80): `Voice typing keyboard that works offline. Your voice stays on your device.` (74)

Full description (4000):

```
Hushpen turns your voice into text on your phone or tablet. It is free and open source. There is no subscription, no account, no ads, and no word limit.

Choose the Hushpen keyboard, tap the microphone and speak. Hushpen turns your speech into text on the device, removes filler words, and adds capitals and punctuation. The text goes in where the cursor is.

PRIVACY
- Speech recognition runs on your device. Your voice and your text leave it only if you connect Hushpen to your own computer or to a server you choose.
- Works offline once a speech model is downloaded.
- No account, no analytics, no tracking.
- The source code is public under AGPL-3.0-or-later, so anyone can check these claims.

A FULL KEYBOARD
- Dictate or type in any app.
- Undo the last dictation with one tap.
- Emoji, clipboard history and stickers.
- GIF search is off until you turn it on.

READ ALOUD
- Select text in an app and tap "Speak with Hushpen" to hear it.
- Choose Hushpen as the text-to-speech engine in Android's settings, and apps that read with the system voice use its voices.
- The voices run on your device: Phonon 31M (72 MB, English), Kokoro 82M (191 MB, English) and NeuTTS Mini 1 (79 MB, 9 languages, needs your own Hugging Face account).

NOTES AND MEETINGS
- Record a thought or a meeting of up to two hours and get the text.
- Optional speaker labels show who said what.

SPEECH MODELS
- Cohere Transcribe 2 Nano (504 MB): 14 languages, including Japanese, Chinese, Korean and Arabic.
- Parakeet v3 Q4 (416 MB): English and 24 other European languages.
- Nemotron Labs Unified ASR 0.6B Q8 (939 MB): 25 European languages.
- Parakeet TDT-CTC 110M (178 MB): English only.
- Whisper Small Q5 (190 MB): many other languages, such as Hindi.
- Whisper Base Q5 (60 MB): the smallest, for older or slower devices.
Hushpen lists only the models that fit the memory of your device. Each model is checked against a fixed checksum after it downloads. You can delete a model at any time.

TEXT CLEANUP
Rules on the device remove filler words, fix capitals and spacing, and turn spoken punctuation into punctuation marks. You can also turn on cleanup with an AI model that runs on the device: the one built into Android where the device has it, or a downloaded one (484 MB, on devices with 4 GB of memory or more). Check the text before you send it, because a model can make mistakes.

Hushpen needs Android 10 or later and 60 to 939 MB of storage for a speech model. Questions, bugs, and ideas: hushpen.samhq.app/support
Source code: github.com/samhqapp/hushpen
```

The keyboard has GIF search only when the build has a key for it (`HUSHPEN_KLIPY_KEY`). For a build without the key, take out the sentence about GIF search.

Release notes (500):

```
- Select text in any app and tap "Speak with Hushpen" to hear it.
- Hushpen can be the text-to-speech engine of your phone.
- Whisper Large v3 Turbo is no longer offered on phones, because it loads too slowly. Hushpen moves to another downloaded model and tells you.
```

## Store settings

- App category: Productivity. Type: app. Price: free. No in-app purchases.
- Email: `support@samhq.app`. Website: `https://hushpen.samhq.app/`.
- Privacy policy: `https://hushpen.samhq.app/privacy`. The app links to it in Settings > About.

## Graphics

| Asset | Google's limits | How to make it |
| --- | --- | --- |
| App icon | 512 by 512 PNG, up to 1 MB | `assets/hushpen-app-icon.png`, scaled |
| Feature graphic | 1024 by 500, no transparency | `feature.html` |
| Phone screenshots | 2 to 8, the long side at most twice the short side | `caption.html`, 1080 by 1920 |

`caption.html` puts a caption above a real capture. A capture of a modern phone alone is taller than Google allows. The pictures, in order:

| Capture | Caption |
| --- | --- |
| The Hushpen keyboard in Messages | Speak in any app. / Hushpen types it. |
| Home with recent dictations | Everything you said, / ready to copy. |
| The Speak sheet over a dictation | Select any text. / Hear it read aloud. |
| Read Aloud | Voices that run / on your phone. |
| Stats | See the time / you saved. |

The captures come from a phone with the demo history (`DemoHistory`), so they hold no real dictations.

## App content

**Ads:** No.

**App access:** All functions are available without special access.

**Target age:** 18 and over is the simplest correct answer. The app is not made for children.

**Content rating:** a utility app. No violence, sexual content, language, drugs, gambling or user-to-user contact. Hushpen does not share the person's location and sells nothing.

**Data safety**

One [form](https://support.google.com/googleplay/android-developer/answer/10787469) covers every version on every track. Google counts data as collected when the app sends it off the device, to anyone. Work on the device does not count, and neither does data with end-to-end encryption.

| What leaves the device | Data type in the form | Answers |
| --- | --- | --- |
| GIF search, only in a build with a GIF key and after the person turns it on: the search words, and which GIFs the person looks at, go to KLIPY | App activity > In-app search history, App interactions | Collected, shared, optional. App functionality, and advertising because KLIPY may use it for ads |
| Online Models, after the person types in a server address: recordings or dictated text go to that server | Audio files > Voice or sound recordings, App activity > Other user-generated content | Collected, optional. App functionality. Not shared, because the person starts it and expects it |

- Google does not say how to treat a server that the person chooses. The table takes the careful reading.
- A paired computer gets audio, text, notes and history over an end-to-end encrypted connection. That is not collection.
- Model downloads send no identifier or content.
- The bundled ML Kit library would send usage statistics. The app's network policy blocks them (`NetworkPolicyTest`).
- Encrypted in transit: yes. Online Models accepts only https.
- Deletion: the person deletes everything in Settings > Storage or by removing the app. There is no account.

**Foreground services:** Play Console wants a text and a video for each type.

| Type | What it is for | What the video shows |
| --- | --- | --- |
| `microphone` | Records a voice note or a meeting that the person starts, also while another app is in front. A notice shows it, with Pause and Stop. | Home > Voice Note, go to another app, open the notice, Stop |
| `dataSync` | Downloads a model that the person chose, and turns a finished recording into text. A notice shows the progress, with Cancel. | Models > Download, go to another app, open the notice |

**AI-generated content:** Hushpen can make a voice from a recording (Read Aloud > Clone a Voice). The [policy](https://support.google.com/googleplay/android-developer/answer/13985936) names apps that create voice recordings of real people with AI, and asks them for a way to report offensive content inside the app. The result stays on the device, and the page says to use only a voice the person has the right to use. The app has no report form inside it today. Decide before the first upload.

**Government, financial, health, news:** No.

## Bundle

The release job makes `Hushpen-<version>-play.aab` and keeps it as the `play-bundle` file of the run. It is signed with the same key as the APK on GitHub.

With Play App Signing, choose to give Google this same app signing key. Then a phone can go from the GitHub APK to the Play version without losing its data. With a new key made by Google, the person has to remove the old app first.
