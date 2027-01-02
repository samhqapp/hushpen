# Changelog

## Unreleased

### New

- **All TinyASR languages in one card on phones and tablets.** In Models, tap
  "More language packs" under TinyASR. A sheet lists every pack with its
  languages and its size, and there you download, use, or delete one.
- **Download up to three models at the same time on phones and tablets.** Each one
  shows its own progress and can be stopped alone. You can dictate while they load.
- **Models shows what your phone is too small for.** Those models are gray, at the
  end of the list, and say how much memory they need.
- **Talk back, a page that reads to you.** It is in the sidebar, under History. Write
  or paste a text, or open a file, and press Play. The sentence you hear is marked,
  a click on another one reads from there, and a pause keeps the place. Skip 10
  seconds, move the time line, or save the sound as a file. The voices are beside the
  text, and each one has a button to hear it first.
- **Go on where you stopped.** An empty Talk back lists the last texts it read and how
  much is left of each. One click goes on from there. They stay in History too.
- **Drop a file anywhere in the window.** A line says what will happen: audio and
  video become text, and text and Markdown files open in Talk back. Several files go
  one after the other.
- **Videos become text too.** Hushpen reads the sound of MP4, MOV, MKV and WebM files
  and never changes the video. Opus sound, which many WebM files have, does not work
  yet.
- **Agents, for the AI tools on this computer.** Turn it on in Settings and a tool such
  as Claude Code, Codex or Cursor can turn speech into text, read text aloud and clean
  up text with Hushpen. The Agents page has the address and the key, a switch and a
  test for each part, a button that installs the skill, and the requests of the last 7
  days. Asking you by voice and looking in your history stay off until you allow them.
- **Choose what moves while you speak to the phone keyboard.** Voice Picture in
  the keyboard settings has Liquid, From the Top, Through the Middle, Thick Pulse
  and Running Bars, each with a small moving preview.

### Improved

- **The dark look of the desktop app is easier to read.** The page is nearly black, and
  cards, buttons, switches and lines stand out from it. Small gray words, links and
  error words have more contrast. The sidebar has one dark color on every system.
- **Shortcut keys look like keys in the dark look,** and a step of Settings that needs a
  permission says what to do in one line, with the Allow button beside it. Home,
  Shortcuts and Settings now use the same words for it.
- Android tabs open more smoothly. On a Galaxy Tab S9 FE, the longest pause on first opening fell from **305 to 113 ms** in Settings, **109 to 55 ms** in History and **166 to 63 ms** in Stats.
- Long dictations on Linux and long readings at a different speed use less memory.
- Read Aloud gives back more memory after it finishes speaking on ARM devices.
- **Settings on phones and tablets start with what you change often.** Language,
  Models, the keyboard, dictation, and Read Aloud come first. Cleanup, a finished
  setup, and About are further down, and Advanced is last.
- **The Android app looks closer to the iPhone app.** Text sizes, spacing, and the
  cards on Home, History, Settings, and Models now match it.
- **The tab bar is at the bottom on Android tablets,** as on a phone. The sidebar
  is gone, and the list beside the page stays.
- **Home on an upright tablet shows this week's numbers at once.** The rings, your
  words, the time saved, and the days are open without a tap. Phones stay as they were.
- **The icons over the phone keyboard are one even row.** They have one size and
  one line weight, and the gaps are the same from the settings icon to the
  microphone, with a few tools or with all of them.
- **The microphone of the phone keyboard is a plain icon.** It is empty, with a
  faint light that crosses it, until the speech model is loaded, and then it is
  filled.
- **The buttons over the phone keyboard have no shape behind them.** On iPhone,
  Paste now looks like the other icons. On Android, Undo, Cancel, Retry, and the
  buttons at the top of a panel do too.
- **"Open all settings" is the last row in the settings of the phone keyboard.**
  It scrolls with the list and opens Settings in the app.
- **Paste on the iPhone keyboard is a plain icon without a shape behind it,** and
  it is gray only when there is no text to paste. iOS asks before it pastes, until
  you set Paste from Other Apps to Allow in Settings > Apps > Hushpen.
- **The tab bar comes back together with the page on iPhone.** When you swipe or tap
  back from Models, Storage, Read Aloud, or a dictation, the bar fades in on the way
  and no longer appears after the page has stopped.
- **More times for "Keep microphone ready" on iPhone.** Choose Off, 5, 10, 15, 30,
  or 45 minutes, or 1 hour, in the app or in the settings of the keyboard. The text
  is shorter, and the full explanation is behind the info button.
- **A long name stays on one line in the settings of the phone keyboard.** What
  you chose for Spelling or Language and for Cleanup Preset takes the free room of
  its row, and ends in three dots when it is still too long.
- **No title is cut in the keyboard settings of an upright Android tablet.** They
  stand in two columns there.
- **The Liquid voice picture grows as tall as Running Bars** when you speak up.
- **A larger main window, and you pick its size.** It opens at 1175 x 750 instead
  of 940 x 600. Settings, App & updates, Window size has Auto, 110%, 125% and 150%.
  Auto is 125%, or what fits on a smaller screen. Text and buttons keep their
  size.
- **A new look for the main window.** White cards with round corners on a light
  gray page, dark cards in Dark, more room in each row, and one color behind the
  title with no line under it. The app icon and the version are at the top of the
  sidebar.
- **A calmer sidebar.** Settings is at the bottom, and the line that said "Ready to
  dictate" is gone.
- **Home no longer repeats your newest dictation on top.** It is the first row of
  your last dictations.
- **The pill answers in the wave.** Working, done, undo and errors now show in the
  same place as your voice, and one state fades into the next. When the text is
  only copied, the pill says "Copied" beside the green tick.
- **Home starts with your numbers and the full year.** Below them are the quick
  settings and your last dictations.
- **History shows the list and the text side by side**, with every stage we
  measured under the text: how long you waited, speech to text, cleanup, the
  network, the models, the kind of microphone and what ran them.
- **The microphone of your computer is called "Built-in"** in every list, in place
  of its long name.
- **Save a timing report from History.** It has numbers and model names only, no
  text, sound, app names or dates. You read it first, then save it as a file or
  open a GitHub issue with it filled in. Hushpen never sends it by itself.
- **Models shows the two models in use on top.** Every row has one button of the
  same width, a click on Model, Accuracy, Speed or Size sorts the cleanup and voice
  models, and the choice stays after a restart. A click on a row opens its details.
- **Three questions help you pick a speech model.** Say what matters more, if you
  worry about RAM and how long you talk. The list sorts itself, with the best model
  for you on top and the words right and time we measured beside each one. It
  follows your dictation language, and your answers stay after a restart.
- **The TinyASR language packs have their own sheet with a search.** Use on a
  pack for another language also changes the dictation language, and says so.
- **Settings starts from the problem.** It opens on the settings people change
  most, under "It does not hear me", "It writes the wrong words", "I want another
  key", "It is in my way" and "It is slow". On top is the way your words take,
  from the key to your app, with the value of each step now. A step that is off
  has a dashed line, and one that needs a fix is red and opens it. Models, Devices
  and About are in Settings now, and the search finds every setting.
- **Move the dictation bar on a small screen.** Click its top or bottom edge in
  Settings, Dictation. Cleanup shows an example sentence before and after for each profile.
- **Shorter help in Settings.** A setting has one short line of help, or none when
  its name says it all. The menu of the AI model says the size of each model and
  what it can do. Menus and buttons under each other have the same width.
- **The pill comes out of a soft blur and goes away the same way,** in less than a
  fifth of a second. With Reduce Motion it only fades.
- **Calmer motion.** Page changes, sheets and setup steps
  take about a third of a second and settle softly. Hover fills, icons and
  notices fade instead of jumping, and a closed sheet fades out. Buttons still
  answer at once, and Reduce Motion still turns all of it off.

### Faster

- **Base finishes short dictations faster on Android.** On our tablet, five
  seconds of speech took 2.5 seconds to transcribe, down from 4.8, with the same words.
- **Scrolling takes less work in the phone apps.** The soft fade at the edges
  no longer redraws the whole page, and a download no longer redraws every model.
- **Cohere Transcribe 2 Nano is faster on Macs with an M3, M4 or M5 chip**
  running macOS 26 or later.
- **Hushpen on Windows can use your graphics card for transcription and AI
  cleanup.** Hushpen checks which device is faster. You can turn off **Use
  the GPU** in Settings.
- **Hushpen N transcribes files faster on Apple silicon.** A 30 minute
  recording took 25.5 seconds instead of 35.9 in our test, with the same
  number of word errors.
- **Hushpen P transcribes files faster on a Mac,** with the same words and less
  memory. A 30 minute file took 11.7 seconds instead of 18.8 in our test.
- **Get the add-on for long recordings in Models.** It is under Hushpen P on a Mac
  with Apple silicon, 24 GB of memory and macOS 14 or later. It is 446 MB and only
  downloads when you ask for it. A 30 minute recording took 4.0 seconds instead
  of 11.1 in our test. Delete it in its details.

### Changed

- **S1-mini is the suggested AI cleanup model on computers.** A model you already
  chose stays, and AI cleanup is still off until you turn it on.

### Fixed

- **The microphone turns off as soon as you press Escape.** It used to stay on for
  four more seconds after you cancelled a dictation.
- **On Linux without PulseAudio the microphone is on only while you dictate.** It used
  to be on from the start of the app.
- **Parakeet 110M finishes dictation on the first try.** On phones, Windows,
  Linux and Macs, Hushpen could start the recording over after you stopped
  speaking, leaving you waiting for the text.
- **What you say in the practice step of the first steps is kept.** It is in your
  last dictations and in History, as your history setting says. Before, Home
  showed it once and it was in neither list.
- **The app icon is sharp in the sidebar and in About.** Its thin lines were broken
  and its corners looked square, because one large picture was shrunk for every
  size. Each size now has its own picture.
- **Cleanup on your phone still works after an update when you only have
  S1-mini.** The app could keep a model as its choice that was never downloaded.
- **Cleanup keeps a name beside the same word at the start of a sentence,** as in
  "Will will be there" and "uh Will will send it", where it dropped one of the two
  words.
- **Quiet recordings play at a normal loudness in History.** The file on disk
  stays as it was recorded.
- **Noise reduction leaves a very quiet voice alone.** It took parts of the words
  away as noise, which added wrong words with every speech model tested.
- **"Mic testing one two three" stays "mic".** Speech models often write "Mike"
  there. People named Mike keep their name.
- **AI cleanup works again after you change only its style.** It needed Qwen 3.5
  2B even when S1-mini, which follows the style, was installed.
- **Cleanup keeps a name beside the same word**, as in "will Will be there", and
  keeps "grace period". It turns down an answer with a name nobody said, and
  corrects "Monday no wait Tuesday" without a pause.
- **A downloaded cleanup model is put to use on iPhone and iPad.** An update
  could pass over S1-mini that was on the phone already, and a new download
  stayed unused until you tapped it.
- **History shows its search field on iPhone and iPad.** It was hidden until you
  pulled the list down.
- **Kirinki Edit cleans English from Parakeet v3, Cohere and Nemotron Unified**
  on computers when the language is Auto. It failed unless a larger cleanup
  model was there.
- **Kirinki Edit and S1-mini check the language before cleanup** on computers
  and phones. Short English messages such as "Call me back." and selections
  with a typo can now be cleaned. If the language is unclear, Hushpen uses a
  multilingual model when available or skips AI cleanup.
- **Android frees the speech model before Kirinki Edit runs,** also on a phone
  with a built-in model, and the Models screen says which model comes first.
- **Searching with 1 or 2 accented letters works however the letters were
  typed.**
- **A skipped microphone check no longer finishes the next one** during setup on
  a computer.
- **Cancel during the system model check now reads as a cancel** on phones, not
  as a model that could not run.
- **Stop works while Read Aloud still gets ready on Android.** A tap on Stop
  right after Read Aloud was lost, and the text was read anyway.
- **Cancel no longer blocks the next cleanup with Gemini Nano.** A cancel while
  Hushpen still asked for the model started it anyway, and the next cleanup found
  it busy.
- **Long dictations no longer run out of time on a slow phone.** The cleanup model
  gets them in short pieces, and longer ones once it shows that the phone is fast.
- **No empty band above the keyboard on iPhone,** as on the Read Aloud screen.
- **The numbers card on Home opens only as tall as its rings** on iPhone and
  iPad. It filled the whole screen and pushed your dictations away.
- **Searching with 1 or 2 letters ignores accents and capitals,** the same as a
  longer search, on computers and phones. So "e" also finds "é".
- **Copy under the newest dictation on iPhone and iPad is centered** in its
  button.
- **Tablets no longer say "phone"** in the messages about speech models and
  server addresses.

## 2.8.0

### New

- **Skip the first setup, on every platform.** Each step has Skip, and Skip Setup
  at the top right opens the app at once. What you skipped waits in Settings and
  Models on the computer, and under Finish Setup on the phone's Home page.
- **Telegram TinyASR is the default for new installations** on desktop,
  iOS and Android. You can still choose a different speech model.
- **Kirinki Edit 14M** is the first choice for local English corrections.
  Its 54 MB download removes fillers and fixes capitalization and punctuation.
- **Read aloud in your own voice, on a computer.** Record one or two sentences or
  choose an audio file, and NeuTTS Mini 1 reads in that voice. The recording and
  the voice stay on your computer. It needs one more download of 49 MB.
- **Read aloud in 9 languages.** NeuTTS Mini 1 has 22 voices in English, French,
  German, Spanish, Portuguese, Italian, Korean, Chinese, and Japanese, in 79 MB.
  Japanese needs one more download. Its maker asks you to accept its terms on
  Hugging Face first, and Hushpen shows the steps.
- **Word suggestions on the Android keyboard.** Up to three words from the
  phone's spell checker show over the keys. Turn them off in Keyboard Settings.
- **Clean up selected text on the iPhone.** Select text and tap the new cleanup
  button on the Hushpen keyboard. The cleaned text takes the place of the old
  one, and Undo brings the old one back. It takes up to 20,000 characters, needs
  a cleanup model, does not use the microphone, and works while Text Cleanup is
  off.
- **Hushpen voices in every iPhone and iPad app.** Turn on Speak Selection in iOS
  Settings, under Accessibility and Read & Speak, choose a Hushpen voice there,
  and tap Speak over any selected text. Hushpen is in the Share sheet, too.
- **More of Hushpen on the iPhone.** A custom dictionary, cleanup presets, your
  own server, pairing with a computer by its code, history export, and editing
  selected text by voice.
- **Try Again where things stopped.** A failed model download and a failed
  setup of a remote computer can be run again or closed.
- **Quick settings on Home.** On a computer, change the language, the speech
  model, AI cleanup, the microphone, and the sounds without opening Settings.
- **Fewer places to get stuck on a computer.** Messages that name a page have a
  button to it, gray buttons say what is missing, and more failures have Try
  Again. In Dictionary, fix a word in your last dictation right on the page.
- **Better speaker labels on a computer.** Download Nemotron 3 Diarization in
  Models and meetings tell up to 8 voices apart with it. It runs on your
  computer, and without it Hushpen compares how the voices sound, as before.
- **Calls on Mac and Linux.** Hushpen notices a call in Zoom, Teams, or a
  browser, offers to record it, and keeps your words apart from the others'. It
  needs macOS 14.6, or Linux with PipeWire or PulseAudio. Wayland can hide a
  call in a browser.
- **A new Android app.** It looks and works like an iPhone app: the same lists,
  switches, sheets, and page motion. On a tablet it has a tab bar at the top, a
  sidebar, and a list beside the page.
- **A new Android keyboard.** It has the iPhone's keys and colors in Light and
  Dark, key previews, accents on long press, a space bar trackpad, a double
  space period, and delete that speeds up to whole words. The bottom row is 123,
  emoji, space, voice, and return. Hold the emoji key to switch to another
  keyboard.
- **iPad keys on Android tablets.** The keyboard has Tab, Caps Lock, Undo, and a
  key that hides it. Pull a key down to type the small sign on it.
- **Quick settings in the keyboard.** The gear opens them without leaving the
  keyboard, and each change works at once. On Android, drag the tools to choose
  which ones sit in the bar and in what order.
- **Emoji and stickers.** The Android keyboard has an emoji panel with search,
  skin tones, and recent emoji. Add your own pictures and GIFs as stickers. They
  stay on the phone until you send one.
- **Clipboard history.** The Android keyboard keeps copied text and pictures for
  30 days, up to 200 items, and pinned ones until you delete them. It skips
  passwords.
- **More with your voice on Android.** Share an audio file to Hushpen to
  transcribe it, change text by voice, and use the models of a paired computer or
  an online service.
- **Clean up text you select on Android.** Select text and tap the cleanup tool in
  the Hushpen keyboard. A long text is cleaned part by part: each part takes its
  place as soon as it is ready, and the bar counts them, such as "2 of 5". A part
  that fails keeps your words, Cancel keeps the finished ones, and Undo brings
  all of your text back. It also works while cleanup after dictation is off, and it needs a
  cleanup model, a paired computer, or an online model.
- **A new iPhone and iPad keyboard.** It has the keys of Apple's keyboard on every
  screen size, and a touch between two keys always types one of them. The bar
  offers up to three words, and a space corrects a slip of one letter in English.
  It also has an emoji panel with search, and undo and redo for what you type.
- **Copy your latest dictation from Home.** The newest transcript is at
  the bottom of the list on iPhone, iPad and Android. Tap the weekly numbers
  to see more, or open History to find older dictations.
- **Search from Home on desktop.** Find older transcripts under the recent
  list. About now lives in Settings.
- **Smaller voices for Read Aloud.** Phonon has 30 English voices in 72.5 MB. It
  runs on computers, Android, iPhone, and iPad. Read Aloud is new on iPhone and
  iPad.
- **First steps in the phone apps.** The first start shows how to allow the
  microphone, turn the keyboard on, and download a speech model. It ends with a
  dictation to try.
- **Rings for your dictation.** Stats on Android, iPhone, and iPad compare your
  words, time saved, and days with a usual day, week, month, or year of yours. A
  calendar shows your streak, and the trends cover 30 days.
- **Search in Settings.** On Android and iPhone, a field at the top finds each
  setting by its name.
- **More speech models on Android.** Telegram TinyASR, Whisper Base and Small,
  Parakeet TDT CTC 110M, Parakeet v3, Cohere Transcribe 2 Nano, and Nemotron
  Unified.

### Improved

- The Android keyboard loads the speech model as soon as it opens. A light moves
  over the gray microphone until the model is in memory, then it turns blue. The
  first dictation is as fast as the next one. You can speak before that: the
  recording starts at once, and the text follows.
- The speech model stays ready for 5 minutes after the Android keyboard closes,
  or as long as you choose in Settings.
- Speech takes less time on Android phones with a chip from about 2019 or later:
  **1.6 s** for 5 seconds of speech on a Galaxy Tab S9 FE, down from **2.2 s**.
- Speech and text cleanup are faster on Android phones with only two fast cores.
  The slow cores no longer hold up the fast ones.
- Text cleanup on Android no longer waits for the keyboard's own animations, which
  could stop it at its time limit.
- Cohere Transcribe 2 Nano and Nemotron Labs Unified ASR take about 18% less time
  on an ARM Linux computer with 4 equal cores and no GPU.
- The iPhone app loads the speech model while you talk, so the text comes sooner.
- A dictation on Android keeps going when the app restarts its text field, and
  dictated text gets a space before and after it.
- On the Android keyboard every letter, sign, and icon stands in the middle of
  its key, on phones and tablets. Keys that type are lighter than the others, and
  the space bar is empty. The tools are spread evenly over the bar, with the gear
  at its left end.
- A finger that lands on the wrong letter of the Android keyboard can slide to
  the right one. Shift, delete, space, and return each feel a little different.
- The Android keyboard has no gray handle over the tools anymore. Drag its top
  edge to change the height, or turn that off with Drag to Resize in Keyboard
  Settings.
- The Android keyboard no longer opens too low for its keys, with the bottom row
  under Android's own buttons, when it is opened for the first time.
- The Android keyboard says when another app uses the microphone and no sound
  arrives.
- Android Settings has a dictation language with your recent choices, cleanup
  rules and presets, spoken punctuation, a writing style, a dictionary of words
  to spell your way, and every keyboard option.
- After a dictation on iPhone or iPad, the microphone stays ready for 5 minutes,
  so the next dictation starts without a trip to Hushpen. You can also choose
  15 minutes, an hour, or Off. A red Stop button on Home turns the waiting
  microphone off.
- Keyboard vibration on iPhone has four settings: Off, Light, Medium, and Strong.
  Medium is the default and is softer than before.
- The iPhone keyboard's tools and microphone button have about as much room over
  them as under them, also where iOS makes the keyboard taller.
- The iPhone keyboard's keys sit closer to the globe, the space bar is empty as on
  Apple's keyboard, and the keys let the color behind them through.
- The iPhone keyboard's microphone is blue when you can speak, and gray with a
  moving light while the speech model loads.
- On a sideways iPhone, the keyboard's rows are as low as Apple's, so you see
  more of your text.
- Read aloud shows that it is getting ready, from your click until you hear the
  voice: a moving wave beside Play, Preview, and the voices you made, and
  "Preparing the voice" on the flow bar.
- The phone apps show the most used settings first. Rare ones are in a closed
  Advanced group at the end of a page.
- Phones no longer act as a server for other devices, and the desktop app no
  longer offers them as one. An Android phone can still use the models of a paired
  computer.

### Fixed

- A dictation of some minutes finishes on an iPhone while you use another app.
  If transcription needs more time, open Home to finish it.
- Downloads on iPhone and iPad go on while you use another app and show how far
  they are.
- A double tap on a word right after a dictation selects it on iPhone and iPad.
- AI cleanup works on long dictations on phones. A text over about 1500
  characters did not fit the cleanup model and got only the basic rules.
- Every key vibrates on Android phones. On Android 13 and later that includes
  phones with touch vibration off in Android Settings.
- Fast typing on Android no longer writes a second capital, as in "THe".
- The Android keyboard starts with a capital letter in name fields, such as
  First name in Contacts.
- Dictation on a busy Android phone no longer loses words. The recorder now holds
  up to 5 seconds of sound until the phone has time for it.
- On phones, the next dictation, cleanup, or read aloud starts right after you
  stop the one before. It could wait up to **30 seconds**.
- Cancel really stops a text cleanup on phones, also in its first moment, while
  the model loads, and with the phone's own model. Before, the model could work on
  or stay in memory.
- The Android keyboard asks you to download a cleanup model only when there is
  none. When the model is busy or needs more free memory, it says that.
- When an online model cannot clean up the text you selected, the Android keyboard
  says why, such as a refused API key or a wrong address.
- Turning the phone while the Android keyboard cleans up selected text no longer
  ends the cleanup, and the same words in another place are never changed.
- Stop works at once when Read Aloud has just started on a phone.
- On phones, speech that is being turned into text is no longer lost when the
  phone pauses Hushpen in the background.
- A failed download on a phone says why in plain words, such as too little free
  space.
- Cancelling speech with Cohere Transcribe on a computer without a GPU no longer
  loads the model again.
- Phonon and NeuTTS voices start to speak at once at every speed. At any speed
  but normal, they first made a whole piece of the text, which could take many
  seconds on a slow device.
- On Windows, a recorded meeting no longer has Hushpen's own sounds, such as its
  cues and Read aloud, among the words of the others.
- Read aloud makes sound on Linux computers with an ARM processor. It downloads a
  new voice file of 177 MB.
- An iPhone with no speech model says so before it records, and shows where to
  download one.
- The iPhone app shows the keyboard as on right after you switch it on in iOS
  Settings.
- The Typing speed setting on iPhone and iPad shows its name and number on one
  line.
- With large text, the Models page on an iPhone no longer breaks a word in the
  middle.
- On iPhone and iPad, the question before you delete a dictation or clear the
  history points at the button you tapped.
- On an iPad, your words arrive in the text field even after another app crashed
  with the Hushpen keyboard open.
- The iPhone and iPad keyboard frees its memory when it closes. Before, it grew
  by **2 to 3 MB** each time you opened it in an app.
- The Search key on the iPhone and iPad keyboard turns blue as soon as you type.
  It could stay gray and do nothing although the field had text. The same goes
  for Go and Send.
- The buttons over the iPhone keyboard always keep some space above them. In some
  apps they could touch the keyboard's top edge.

## 2.7.2

- The third-party notices show the license text of the crash and usage reporting library.
- Release builds fetch that library with a read-only key.

## 2.7.1

- Read aloud starts speaking sooner and uses the sentence to pronounce words like “read” and “live”. It also handles prices, dates, and times more accurately.
- Search Kokoro voices by grade, accent, or gender. Mix up to three voices and stop playback with Escape or the Stop button.
- Dictation starts cleaning up text while you speak so you wait less after you stop. History shows how long each step took.
- Choose where to run speech recognition and cleanup, manage models on paired devices, and connect an OpenAI-compatible endpoint.
- Cancelling a transcription can stop Whisper and Parakeet sooner on the CPU.
- Windows reports memory use and signals new audio to a paired server as you record.
- Fixes a crash on macOS 27: pressing Caps Lock no longer quits Hushpen.
- New speech models: Cohere Transcribe 2 and 2 Nano, with 14 languages including Japanese, Chinese, Korean, and Arabic.
- Models has a device picker: see, download, delete, and pick models on a paired server. A server's Details sheet can load and unload its models and keep them loaded.
- A paired host downloads a missing model by itself, and a failed device now says why.
- Dictations run one at a time, and a dropped paired host fails fast.
- Paired servers get your Load before you speak choice and speech model, live runs on one server take turns, and Cancel stops a model load. `hushpen-host clients` and `hushpen-host unpair` list and remove paired clients.
- The flow bar pill keeps one size while a state shows, and its wave no longer shakes or bobs.
- Add a Device can search the Remote machine list, and device status no longer stays on Checking.
- Crash reports carry the real build number and readable function names.

## 2.6.1

- Hushpen 2.5.0 can verify this update when you check for a new version.
- See words appear as you dictate. New installs start with Nemotron Unified.
- Home shows recent dictations and daily totals. Drop audio files into Transcribe to add them to the queue.
- On macOS, a guide beside System Settings shows where to grant permissions. On Windows, Choose Files now opens the audio file picker.
- Fixes the Android build.

## 2.5.0

### New

- **Use models on paired devices.** Devices gives speech and cleanup separate
  fallback orders, encrypted QR pairing, Tailscale addresses, and automatic
  Linux host setup over SSH. Remote use starts off.
- **Phone apps and keyboards.** Android adds a keyboard with local dictation
  and background Server mode. The iOS keyboard opens the app to dictate and
  inserts its result after you return. iOS Server mode requires the app to
  stay open. Both apps have native phone screens. iOS is available in TestFlight.
- **Phone cleanup.** Supported phones can use their system model for optional
  text cleanup. Android cleanup requires the app in front. Failed or
  unavailable cleanup keeps the rule-cleaned text.
- **Release packages.** Release automation includes Linux x64 and arm64 host
  archives and a signed Android APK in `SHA256SUMS`. The iOS project has a
  Release archive configuration. iOS builds are distributed through TestFlight.
- **Windows preview.** Windows x64 now has a setup installer and a portable ZIP.
  Windows packages are unsigned and can show a SmartScreen warning.

### Improved

- Drag devices to change the speech and cleanup fallback orders.
- Models row buttons pack from the left, so their positions stay clear and consistent.

## 2.4.0

### New

- **Pick a speech model during setup.** The model step shows the four speech
  models, Parakeet first, each with its accuracy and speed. Download the one
  that suits you; Continue opens once one speech model is downloaded, and
  Details tells you more about each model.
- **Install with one command.** `curl -fsSL
  https://hushpen.mandalsuraj.com/install.sh | sh` installs the latest
  release on macOS or Linux. It checks the download against `SHA256SUMS`
  before it installs anything.

### Improved

- Models shows how accurate and how fast each speech model is, as five dots
  each. Every action is an icon button with a tooltip: Details, Download or
  Cancel, Set as default (a star), and Delete. One quiet word after the name
  says Default, the download percent, or Failed verification.
- The Models sections are now Speech to Text, Text cleanup, and Text to
  Speech. The search still finds the old names.
- The first speech model you download becomes the default by itself. You
  can now delete the default model: another downloaded speech model becomes
  the default.
- The Website link in About opens https://hushpen.mandalsuraj.com/.
- The README says in plain words what Hushpen does and how to install it.
- On macOS, hands-free starts and stops with Option+Tab by default, in place
  of a double tap of Right Option or Right Option+Space. If you never changed
  the hands-free shortcut, Option+Tab applies; a shortcut you picked stays,
  and so do the gestures if another shortcut already uses Option+Tab. Linux
  keeps the double tap, because Alt+Tab switches windows there.

### Fixed

- Linux microphone checks reuse one audio-server connection, so repeated
  checks do not exhaust the server's client limit.

## 2.3.3

### Improved

- The cue sounds are half as loud by default: Sound volume starts at 12.5%
  instead of 25%. If you never changed it, the new default applies; a volume
  you picked stays. The slider now moves in 2.5% steps.
- The cue sounds play 1.25x faster, so they are a fifth shorter and a little
  higher. Mute other audio while dictating starts sooner after the start cue.
- Every cue sound fades in and out, so none clicks at its start or end.
- The flow bar fits its text. Pasted, Copied, Cancelled, and notices no
  longer sit in wide pills, and the pill keeps its size under the pointer.
- The flow bar moves calmly between states. Its width eases to the new size,
  the old content fades out before the new one fades in, and the listening
  bars turn into the processing wave where they stand.

### Fixed

- On macOS, a square and a round shape no longer flash as the flow bar
  hides. The bar fades out in place and has no window shadow.

## 2.3.2

### New

- **Recover a cancelled dictation.** After Esc or the cross, the flow bar
  shows Cancelled with a Recover button for 4 seconds. Recover transcribes
  the dictation and pastes it as if you had finished it.

### Improved

- The flow bar has truly round ends, also on macOS, and every state is
  balanced: a round button or mark at both ends or at neither, with the text
  or the wave centered between them. Its sizes changed a little.
- Pasted with Undo paste leads with a soft green done tick.
- The wave is a little shorter at its ends, so it tapers into the round ends.
- The speech engine runs as its own program, `hushpen-asr`, so Activity
  Monitor and `ps` show it by name next to `hushpen-llm` and `hushpen-tts`.

### Fixed

- A switch of the speech model uses less memory. Hushpen now frees the old
  model before it loads the next one, so the two are never in memory at
  once.

## 2.3.1

### Fixed

- The menu bar item now has a name that VoiceOver reads: "Hushpen".

## 2.3.0

### New

- **Parakeet v3 Q4 is the default speech model.** It is fast and accurate for
  English and 24 other European languages. The speech list is now four
  models: Parakeet v3 Q4, Whisper Large v3 Turbo Q5 for Hindi and other
  languages, Whisper Small Q5 for translation to English, and Whisper Base Q5
  for older or slower computers. The English-only and full-size models are
  gone. If you used one of them, Hushpen moves you to Parakeet and deletes
  the old file.
- **S1-mini by Superwhisper for AI cleanup.** It replaces Gemma 4 E2B: a
  484 MB download instead of 3.1 GB, and it answers in a moment. A Gemma
  choice moves to S1-mini, and the Gemma file is deleted to free its disk
  space. Command Mode needs Qwen3.5 2B or an endpoint.
- **Cleanup profiles.** Settings > Cleanup has a Profile pop-up: General,
  Message, Email, and Notes. The Prompt sheet shows exactly what the cleanup
  model gets. With Qwen3.5 2B or an endpoint you can edit the prompt and
  reset it; S1-mini shows its fixed prompt and three choices.
- **Word packs in the Dictionary.** Indian names, Indian places, Hinglish
  words, and tech terms. Turn a pack on and its words count like your own.
  Preview shows the words.
- **Mute other audio while dictating.** Music and videos go quiet while you
  speak and come back when you stop, also after a crash. It is on by default.
- **When idle.** Settings > Engine chooses what happens to a loaded model
  after a quiet time: keep it in memory, page it out (Linux), or unload it.
- **Voices that clone.** Read aloud has Chatterbox Turbo and Chatterbox Nano.
  They read with their own voice or with a voice you record or pick from an
  audio file. Manage Voices keeps your voices: play, rename, delete, and set
  the default.
- **Mix two Kokoro voices.** Mix with and Mix in Read aloud blend a second
  voice into the first, from 10% to 90%.
- **Read aloud in History.** Each text read to the end is kept in History
  with its audio. Read aloud again plays it with the current voice.
- **Audio enhance.** Settings > Audio makes speech clearer for the
  transcript. Auto is on by default. Custom has a tuning sheet with low cut,
  bass, treble, and noise reduction, and Find best settings tests your own
  reading to pick the values with the fewest wrong words.
- **Search in Models and in long menus.** Models has a search field (Cmd+F,
  Ctrl+F on Linux). A pop-up menu with more than eight options, such as
  Language, opens with a search field.
- **A taller window.** Drag the bottom edge to make the window up to 900
  pixels high. Hushpen opens at the same height next time.
- **Follows Reduce Motion.** Views, sheets, menus, and switches now move into
  place. With Reduce Motion on in the system settings, every change shows at
  once, and a change of the setting applies at once.
- **A new app icon:** a statue whispering into a fountain pen. The menu bar
  shows a quill writing a sound wave.

### Improved

- Start a new dictation at once, even while the last one is still being
  transcribed. Texts go in in the order you spoke them.
- Silence is skipped before speech recognition, so long pauses and quiet
  noise give no made-up words.
- Files is now Manual and sits after History. Its Transcribe and Read aloud
  control is in the title bar, and Read aloud has its status, Export Audio,
  and Play in the first row.
- The flow bar comes in faster and looks calmer: a small wave while your
  words are processed, Pasted for one second, and a round Undo paste button
  for four seconds. On macOS it shows at once for each new dictation.
- History details use icon buttons, with Copy beside the facts. Re-paste is
  gone; use Copy.
- The window opens on the view that was open when you quit.
- Every slider shows its value beside the track.
- Input boost now starts at 150% and the sounds at 25%. An older install
  that still has the old values saved (a 100% boost or 50% sounds) moves to
  the new ones once.
- Model details show the measured memory and how the weights are stored.
- Kokoro keeps its natural pauses at punctuation again.
- A model whose files changed in this version, such as Kokoro, updates
  itself in the background. Models shows Updating with the percent instead
  of Failed verification. If the network stops, Hushpen tries again when you
  open Models.

### Fixed

- A long transcript on Home was cut off at both sides. It wraps again.
- A new recording that started right after a stop could lose the
  microphone.
- Kokoro could make broken sound on short text.
- The window could stop for about a second while Read aloud saved the audio
  of a long text.

## 2.2.0

### New

- **Turn a shortcut off.** Each shortcut in Settings has a switch. A shortcut
  that is off keeps its keys for later. With Hold to dictate off, the hold key
  still starts hands-free with a double tap or Hold+Space.
- **Reset one shortcut.** A reset button next to a changed shortcut puts it
  back to its default. Reset to default still resets all of them.
- **Read aloud shortcut.** Select text in any app and press Ctrl+Cmd+S
  (Ctrl+Alt+S on Linux) to hear it with the Read aloud voice. Press it again
  to stop.
- **Input boost.** A slider in the Audio section of Settings makes a quiet
  microphone louder, up to 200%. A change is heard at once, also in the
  microphone test.

### Improved

- The flow bar opens on the screen that has the pointer, so it follows you to
  a second monitor. A position you drag it to applies on every screen.
- On macOS 26 and later the app icon fills its tile like other apps, with no
  gray border around it.
- New sounds for the start, the finish, and the cancel of a dictation.

### Fixed

- Right after a speech or voice model loaded, its status could still say that
  no model was loaded.

## 2.1.0

### New

- **Files.** One workspace for audio files and text. Transcribe: drop audio
  files anywhere on the window (WAV, MP3, FLAC, Ogg Vorbis, M4A, AIFF, up to
  12 hours each) and they run in a queue with the time left. Translate to
  English, then Copy, Export (TXT, SRT, VTT, JSON), Show in History, or Retry.
  Long files stream through the engine with flat memory use.
- **Read aloud.** Type text or open a `.txt` or `.md` file, and hear it with
  the system voice or with the local Kokoro voice. Play, Stop, and Export
  Audio to WAV. A text file dropped on the window opens here.
- **Models.** A details sheet for every model: what it is for, languages,
  speed and accuracy, memory, license, source page, folder, and checksum.
  More Whisper models, a free-disk check before a download, and a Voices
  section for Kokoro.
- **Settings in one list** grouped like System Settings, with a search field
  (Cmd+F on macOS, Ctrl+F on Linux).
- **Shortcuts with any key.** Every key the system reports can be a shortcut:
  media keys such as Play/Pause, the keypad, F1 to F35, Escape with other
  keys, both Ctrl keys together, and chords such as Cmd+Tab or Ctrl+Q.
- **Shortcut conflicts you can fix.** A shortcut that macOS or another app
  already uses is saved, and its field says who uses it ("macOS uses this
  shortcut for "Move focus to next window"."), with one line of steps and an
  Open Settings button. It starts to work as soon as it is free.
- **Cmd+Tab as a shortcut on macOS.** While it is your shortcut, Hushpen turns
  the app switcher off, and turns it on again when you change the shortcut,
  quit, or the app ends any other way.
- **About** has a new header with the version and Check for Updates, and links
  to the website, GitHub, issues, licenses, and the log folder.
- **Linux look.** With a compositor the window matches macOS: rounded
  corners, a see-through sidebar that KWin blurs, and a hairline edge.
  Without one it stays square and solid.

### Improved

- Home groups dictation and the microphone, with a microphone test and level
  meter.
- Pop-up menus float above the page, so no group cuts them off.
- Focus rings, row edges, and separators line up on every view.
- History names the source of a transcribed file "File".

## 2.0.0

The first release of Hushpen in Rust: local dictation with Whisper, rule-based
and optional AI cleanup, Command Mode, history, a personal dictionary, a flow
bar, and signed updates, for macOS on Apple silicon and Linux on X11.
