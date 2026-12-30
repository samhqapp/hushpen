# Hushpen for iOS: App Store metadata

Paste each field into App Store Connect as written. Limits are Apple's.
Bundle IDs: `com.mandalsuraj.hushpen` (app), `.keyboard`, `.activity`, `.voices`, `.speak`.
Team `GF57JXJF5A`, SKU `hushpen-ios`, version 2.7.2, primary language English (U.S.).

## Rules applied

Guideline 2.3.7 forbids trademarked terms and popular app names in the name,
subtitle, and keywords, and says a subtitle must not reference other apps. So
no other product is named in any field. People who search by another product's
name are reached on the website comparison pages instead. Guideline 2.3.10
forbids other mobile platforms in metadata, so the text never says Android.
Pricing words ("free") stay out of the name, subtitle, and keywords; the
description and promotional text may say them.

## Text fields

Name (30): `Hushpen: Private Dictation` (26)

Subtitle (30): `Voice typing keyboard, offline` (30)

Promotional text (170):

```
Free, open source dictation in any app. Removes filler words and adds punctuation. Speech recognition runs on your iPhone. No account and no subscription.
```

Keywords (100, comma-separated, no spaces after commas): (98)

```
speech,text,transcribe,transcription,whisper,recognition,ai,open source,on-device,parakeet,dictate
```

Apple already indexes the name, subtitle, and category words (private, dictation,
voice, typing, keyboard, offline, productivity, utilities), so they are not repeated.

Description (4000):

```
Hushpen turns your voice into text on your iPhone or iPad. It is free and open source. There is no subscription, no account, no ads, and no word limit.

Add the Hushpen keyboard, and tap the microphone button above the keys in any app. Hushpen opens and starts to record. Swipe back to the app you were typing in and speak. Hushpen turns your speech into text on the device, removes filler words, and adds capitals and punctuation. The text goes in where the cursor is.

PRIVACY
- Speech recognition runs on your device. Your voice and your text do not leave it, unless you pair your own computer or enter a server in Settings.
- Works offline once a speech model is downloaded.
- No account, no analytics, no tracking.
- The source code is public under AGPL-3.0-or-later, so anyone can check these claims.

DICTATE IN ANY APP
- A full keyboard with a microphone button above the keys: Messages, Notes, Mail, and other apps that use the system keyboard.
- Hushpen records only after you tap the microphone. The keyboard itself never records. It uses the internet only for GIF search, and only after you turn GIF search on.
- Undo the last insertion with one tap.
- A Live Activity and the Dynamic Island show that Hushpen is listening while you use another app.

SPEECH MODELS
- Cohere Transcribe 2 Nano (504 MB): 14 languages, including Japanese, Chinese, Korean and Arabic. Recommended on devices with enough memory.
- Parakeet v3 Q4 (416 MB): English and 24 other European languages.
- Nemotron Labs Unified ASR 0.6B Q8 (939 MB): 25 European languages.
- Parakeet TDT-CTC 110M (178 MB): English only.
- Whisper Small Q5 (190 MB): many other languages, such as Hindi.
- Whisper Base Q5 (60 MB): the smallest, for older or slower devices.
Hushpen lists only the models that fit the memory of your device. Each model is checked against a fixed checksum after it downloads. You can delete a model at any time.

TEXT CLEANUP
Rules on the device remove filler words, fix capitals and spacing, and turn spoken punctuation into punctuation marks. You can also turn on cleanup with a model: Apple's on-device AI model where the device has it, or a downloaded cleanup model (484 MB, on devices with 4 GB of memory or more). Cleanup with a model is off until you turn it on. You can also select text you already wrote and tap the cleanup button on the keyboard.

READ ALOUD
- 30 English voices, American and British, that run on your device. The download is 73 MB.
- Paste a text in Hushpen and listen to it at the speed you like.
- Hear text in other apps: select it, tap Share, then Speak with Hushpen.
- The voices also work with Speak Selection and Speak Screen in the Accessibility settings.

ABOUT FULL ACCESS
The keyboard asks for Full Access for one reason: to receive the text Hushpen makes and put it in the app you are typing in. Hushpen never sends what you type in an app anywhere. GIF search is off until you turn it on. Then it sends the words you type in the GIF search field to KLIPY, a GIF service.

Hushpen needs iOS 26 or later and 60 to 939 MB of storage for a speech model. Questions, bugs, and ideas: hushpen.samhq.app/support
Source code: github.com/samhqapp/hushpen
```

The keyboard has GIF search only when the build has a key for it (`HUSHPEN_KLIPY_KEY`). For a build without the key, take the sentences about GIF search out of the description and the review notes.

## Version fields

What's New in 2.7.2 (4000):

```
The first App Store release of Hushpen for iPhone and iPad.

- A dictation keyboard: tap the microphone, go back to your app, and speak. The text goes in where the cursor is.
- Speech models that run on your device. You choose one on the Models page.
- Read Aloud: English voices that read a text to you, in Hushpen and in other apps. They run on your device.
- Clean up selected text: select text, tap the cleanup button on the keyboard, and the cleaned text takes its place. Undo brings the old text back.
- A Live Activity and Dynamic Island show that Hushpen is listening.
- The new app icon, and a Settings page with the open-source licenses.
```

Copyright: `2026 Suraj Mandal`

## URLs

- Support URL: `https://hushpen.samhq.app/support`
- Marketing URL: `https://hushpen.samhq.app/`
- Privacy Policy URL: `https://hushpen.samhq.app/privacy`

## Categories and price

- Primary: Productivity. Secondary: Utilities.
- Price: Free. No in-app purchases. No subscriptions.
- Availability: all territories. Platforms: iPhone and iPad.
- Content rights: the app uses open-source libraries and models under their licenses
  (listed in Settings > Advanced > Open-source licenses). With a GIF key the keyboard also
  shows GIFs from KLIPY, which is third-party content. Without one there is none.

## Age rating

Answer every question None or No. The result is 4+.

| Question | Answer |
| --- | --- |
| Parental controls, Age assurance | No |
| Unrestricted web access | No |
| User-generated content | No |
| Messaging and chat | No |
| Advertising | No |
| Profanity or crude humor | None |
| Horror or fear themes | None |
| Alcohol, tobacco, or drug use or references | None |
| Sexual content or nudity, graphic sexual content | None |
| Cartoon, fantasy, or realistic violence | None |
| Guns or other weapons | None |
| Medical or treatment information, health or wellness topics | None, No |
| Simulated gambling, contests, gambling | None, No |

## App Privacy (nutrition label)

Answer: Data Not Collected. Tracking: No.

Check this answer before the upload of a build with a GIF key. When a person turns GIF search on, KLIPY gets the search words, the network address and which GIFs the person looks at, and may use them for ads. That can mean another answer here, and in the age rating (Advertising, user-generated content).

- No account, analytics, advertising, or crash-reporting SDK is in the app or in any of its extensions.
- Audio, text, and settings stay on the device. The keyboard and the app share dictated text only through the App Group `group.com.mandalsuraj.hushpen`.
- By itself the app uses the internet only to download a speech, cleanup, speaker or voice model when the user taps Download. Hushpen sends no identifier or content in it. Like any file host, the server sees the request address.
- Two optional features send recordings or text off the device, and both are off until the user sets them up in Settings: a computer of their own that they pair (speech, cleanup, and encrypted sync of notes and history), and a server whose address they enter. Neither goes through a server of the developer.
- The keyboard uses the internet only for GIF search, in a build with a GIF key and after the user turned it on.
- The voices and the Share sheet action read text on the device. They do not use the internet and do not keep the text.
- The privacy manifest `Shared/PrivacyInfo.xcprivacy` declares no tracking, no collected data types, and the required-reason APIs.
- Export compliance: the connection to a paired computer uses the Noise protocol (ChaCha20-Poly1305, X25519, BLAKE2s) from the app's own library, not the encryption of iOS. So the Info.plist leaves out `ITSAppUsesNonExemptEncryption` and App Store Connect asks the export compliance questions for each build. The owner answers them.

## App Review information

Sign-in required: No. Demo account: none needed.

Contact: Suraj Mandal, `support@samhq.app`.

Notes (4000):

```
Hushpen is a free, open source dictation app. There is no account or login. All speech recognition runs on the device. Source: https://github.com/samhqapp/hushpen

To review the main feature (about 3 minutes):
1. Open Hushpen. The first pages explain the setup. Tap Get Started, then Not Now on each page, then Done. On Home, under Finish setup, tap Speech model, then tap the download button for "Whisper Base Q5" (60 MB). Wait until it shows "In use".
2. On Home, tap Microphone, Allow.
3. Open Settings > General > Keyboard > Keyboards > Add New Keyboard > Hushpen. Then tap Hushpen in the list and turn on Allow Full Access.
4. Open Notes or Messages and tap a text field. Hold the globe key and choose Hushpen.
5. Tap the microphone button above the keys. The keyboard cannot record, so it opens Hushpen, which shows "Go back and keep talking" over a short swipe demo.
6. Swipe right on the bar at the bottom of the screen (or tap the back-to-app link in the status bar) to return to Notes. Speak a sentence, then tap the check mark in the pill above the keys. The text appears at the cursor by itself. The undo button in the pill removes it.

To review the voices for other apps:
1. In Hushpen, open Settings > Read Aloud and download "Phonon" (73 MB).
2. In Notes or Safari, select some text, tap Share, then Speak with Hushpen.
3. Or open the Settings app > Accessibility > Read & Speak, turn on Speak Selection, and choose a Hushpen voice under Voices > English. Select text in any app and tap Speak. The voices come from a speech synthesizer extension that runs on the device and has no network access.

Why Full Access: the keyboard extension can only read the text that the app made through the App Group container (group.com.mandalsuraj.hushpen) with Full Access. The keyboard has no microphone access and no analytics. It uses the network only for GIF search (KLIPY), which is off until the user turns it on.

Permissions:
- Microphone: records speech after the user taps the microphone button. Audio is deleted after the text is made. If the text could not be made, the recording stays in Notes on the device until the user deletes it.
- Background audio: lets a recording continue after the user returns to the app they were typing in. A Live Activity shows the state. Read Aloud also goes on in the background until the text ends.
- Continued processing task (`com.mandalsuraj.hushpen.download.*`): a model download that the user started goes on after they leave the app. iOS shows its progress and a stop button.
- Internet: the app downloads the speech, cleanup, speaker or voice model the user picks. Each file is checked against a fixed SHA-256 checksum. The keyboard uses the internet only for GIF search, after the user turns it on.
- Local network and camera: only for the optional pairing with the user's own computer (Settings > Paired Computer). The camera scans the QR code on that computer. The user can also enter the address of a server that turns speech into text. Both are off until the user sets them up.

Optional features that need other hardware (you can skip them): Cleanup with Apple's on-device AI model needs a device that supports it and is off by default (Settings > Use Text Cleanup).

Encryption: the connection to a paired computer uses the Noise protocol (standard ChaCha20-Poly1305, X25519, BLAKE2s). Downloads use HTTPS.
```

## Screenshots

Upload from `appstore/iphone-6.9/` (iPhone 6.9 inch, 1320 by 2868, 7 images) and
`appstore/ipad-13/` (iPad 13 inch, 2064 by 2752, 6 images), in file name order.
Every screen is a real capture from the app on an iOS 27 simulator (iPhone 17 Pro
Max, iPad Pro 13-inch M5), with a caption band added above it. The uncaptioned
captures are in `appstore/raw/`. Icon: `appstore/icon/hushpen-icon-1024.png`
(opaque, no alpha; the build also carries the Icon Composer icon).

## TestFlight

Beta app description: `Private dictation for iPhone and iPad. Add the Hushpen keyboard, tap the microphone, go back to your app, and speak. The text goes in where the cursor is. Speech recognition runs on the device.`

What to test: `Download a speech model, enable the keyboard with Full Access, and dictate into Notes and Messages. Report problems at hushpen.samhq.app/support.`

Feedback email: `support@samhq.app`
