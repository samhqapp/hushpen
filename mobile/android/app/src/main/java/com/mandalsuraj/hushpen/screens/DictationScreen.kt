package com.mandalsuraj.hushpen.screens

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.MicMode
import com.mandalsuraj.hushpen.ime.languageList
import com.mandalsuraj.hushpen.ime.languageName
import com.mandalsuraj.hushpen.ui.ChoiceRow
import com.mandalsuraj.hushpen.ui.LazyListScreen
import com.mandalsuraj.hushpen.ui.Search
import com.mandalsuraj.hushpen.ui.Section
import com.mandalsuraj.hushpen.ui.SettingsPage
import com.mandalsuraj.hushpen.ui.groupRows
import com.mandalsuraj.hushpen.ui.noResults
import com.mandalsuraj.hushpen.ui.sections

@Composable
fun DictationScreen(model: SettingsViewModel, onLanguage: () -> Unit, onBack: (() -> Unit)?) {
    val notice by model.notice.collectAsStateWithLifecycle()
    SettingsPage("Dictation", onBack, dictationSections(model, onLanguage), notice = notice)
}

/** Everything about speaking. The Keyboard page and the search in Settings find these rows too. A page with its own Language row gives no [onLanguage]. */
@Composable
internal fun dictationSections(model: SettingsViewModel, onLanguage: (() -> Unit)?): List<Section> {
    val remote by model.remoteSpeech.collectAsStateWithLifecycle()
    val keys by model.keyboardPrefs.collectAsStateWithLifecycle()
    val dictation by model.dictationPrefs.collectAsStateWithLifecycle()
    val languages by model.speechLanguages.collectAsStateWithLifecycle()
    val test by model.micTest.collectAsStateWithLifecycle()
    val update = { change: (KeyboardPrefs) -> KeyboardPrefs -> model.updateKeyboard(change); Unit }
    val device = deviceKind()
    return sections {
        section("Dictation") {
            if (onLanguage != null) link("Language", languageName(dictation.language, languages), words = "speech", onClick = onLanguage)
            menu("Microphone Button", MicMode.entries, keys.micMode, ::micLabel, micDetail(keys.micMode), "voice key") { mode -> update { it.copy(micMode = mode) } }
            toggle("Live Text", keys.livePreview && !remote, if (remote) "Off while a computer or a server does speech" else "Shows words as you speak", enabled = !remote) { on -> update { it.copy(livePreview = on) } }
            toggle("Dictation Sounds", keys.cue, "A tone at the start and the end", "listening") { on -> update { it.copy(cue = on) } }
            toggle("Start Dictating When the Keyboard Opens", keys.autoStart, "Listens as soon as you tap a text field", "auto start with") { on -> update { it.copy(autoStart = on) } }
        }
        section("Recording") {
            toggle("Space After Dictation", keys.trailingSpace) { on -> update { it.copy(trailingSpace = on) } }
            toggle("Pause Other Audio", keys.muteOthers, "Pauses music while you dictate", "videos") { on -> update { it.copy(muteOthers = on) } }
            menu("Longest Recording", KeyboardPrefs.MaxMinuteChoices, keys.maxMinutes, { "$it Minutes" }) { minutes -> update { it.copy(maxMinutes = minutes) } }
        }
        section("Speech Model", "A loaded model starts transcribing immediately. It uses memory while the keyboard is closed.") {
            menu("Keep Speech Model Loaded", KeyboardPrefs.WarmChoices, keys.warmMinutes, ::warmLabel, "For this long after the keyboard closes", "keep ready warm memory") { minutes -> update { it.copy(warmMinutes = minutes) } }
        }
        section("Microphone", "The test records four short clips on this $device, compares the voice with the background noise, then deletes them. It sets the microphone options under Advanced.") {
            button("Find Best Settings", "test tune", busy = test.running, detail = test.line) { model.testMicrophone() }
        }
        advanced {
            toggle("Noise Suppression", keys.noiseSuppressor, "Reduces steady background noise", "microphone") { on -> update { it.copy(noiseSuppressor = on) } }
            toggle("Automatic Gain", keys.autoGain, "Evens out quiet and loud speech", "microphone") { on -> update { it.copy(autoGain = on) } }
            toggle("Echo Canceler", keys.echoCanceler, "Removes sound from the speaker", "microphone") { on -> update { it.copy(echoCanceler = on) } }
            slider("Input Gain", KeyboardPrefs.GainChoices, keys.inputGain, { "$it%" }, "microphone volume level") { gain -> update { it.copy(inputGain = gain) } }
            menu("Processor Threads for Speech", DictationPrefs.ThreadChoices, dictation.threads, { if (it == 0) "Auto" else "$it" }, words = "model cores speed") { threads -> model.updateDictation { it.copy(threads = threads) } }
        }
    }
}

private fun micLabel(mode: MicMode) = when (mode) {
    MicMode.TapAndHold -> "Tap or Hold"
    MicMode.TapOnly -> "Tap"
    MicMode.HoldOnly -> "Hold"
}

private fun micDetail(mode: MicMode) = when (mode) {
    MicMode.TapAndHold -> "Tap to start, or hold to talk"
    MicMode.TapOnly -> "Tap to start and stop"
    MicMode.HoldOnly -> "Hold to talk, release to finish"
}

private fun warmLabel(minutes: Int) = when (minutes) {
    0 -> "Off"
    1 -> "1 Minute"
    else -> "$minutes Minutes"
}

/** All languages of the speech model, the ones used lately first. */
@Composable
fun LanguageScreen(model: SettingsViewModel, onBack: (() -> Unit)?) {
    val languages by model.speechLanguages.collectAsStateWithLifecycle()
    val dictation by model.dictationPrefs.collectAsStateWithLifecycle()
    var query by rememberSaveable { mutableStateOf("") }
    // Taken once, so the list does not jump when a language moves to the recent ones.
    val recent = remember { dictation.recentLanguages }
    val found = languageList(languages, recent).filter { it.name.contains(query.trim(), ignoreCase = true) }
    LazyListScreen("Language", onBack, search = Search(query) { query = it }, empty = if (found.isEmpty() && query.isNotBlank()) noResults(query) else null) {
        groupRows(found, key = SpeechLanguage::code) { language -> ChoiceRow(language.name, language.code == dictation.language) { model.updateDictation { it.withLanguage(language.code) } } }
    }
}
