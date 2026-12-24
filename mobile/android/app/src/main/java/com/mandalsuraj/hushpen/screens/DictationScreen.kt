package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.MicMode
import com.mandalsuraj.hushpen.ime.languageList
import com.mandalsuraj.hushpen.ime.languageName
import com.mandalsuraj.hushpen.ui.ChoiceRow
import com.mandalsuraj.hushpen.ui.EmptyText
import com.mandalsuraj.hushpen.ui.LazyListScreen
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.SearchField
import com.mandalsuraj.hushpen.ui.Section
import com.mandalsuraj.hushpen.ui.SettingsPage
import com.mandalsuraj.hushpen.ui.groupRows
import com.mandalsuraj.hushpen.ui.sections

@Composable
fun DictationScreen(model: SettingsViewModel, onLanguage: () -> Unit, onBack: (() -> Unit)?) {
    val notice by model.notice.collectAsStateWithLifecycle()
    SettingsPage("Dictation", onBack, dictationSections(model, onLanguage), notice = notice)
}

/** Everything about speaking. The Keyboard page and the search in Settings find these rows too. */
@Composable
internal fun dictationSections(model: SettingsViewModel, onLanguage: () -> Unit): List<Section> {
    val keys by model.keyboardPrefs.collectAsStateWithLifecycle()
    val dictation by model.dictationPrefs.collectAsStateWithLifecycle()
    val languages by model.speechLanguages.collectAsStateWithLifecycle()
    val test by model.micTest.collectAsStateWithLifecycle()
    val update = { change: (KeyboardPrefs) -> KeyboardPrefs -> model.updateKeyboard(change); Unit }
    val device = deviceKind()
    return sections {
        section("Dictation") {
            link("Language", languageName(dictation.language, languages), words = "speech", onClick = onLanguage)
            menu("Microphone Button", MicMode.entries, keys.micMode, ::micLabel, micDetail(keys.micMode), "voice key") { mode -> update { it.copy(micMode = mode) } }
            toggle("Live Text", keys.livePreview, "Shows words as you speak") { on -> update { it.copy(livePreview = on) } }
            toggle("Start with the Keyboard", keys.autoStart, "Listens as soon as you tap a text field", "auto start dictation") { on -> update { it.copy(autoStart = on) } }
            toggle("Space After Dictation", keys.trailingSpace) { on -> update { it.copy(trailingSpace = on) } }
            toggle("Dictation Sounds", keys.cue, "A short tone when listening starts and stops") { on -> update { it.copy(cue = on) } }
            toggle("Pause Other Audio", keys.muteOthers, "Pauses music and videos while you dictate") { on -> update { it.copy(muteOthers = on) } }
            menu("Longest Recording", KeyboardPrefs.MaxMinuteChoices, keys.maxMinutes, { "$it Minutes" }) { minutes -> update { it.copy(maxMinutes = minutes) } }
        }
        section("Speech Model", "A ready model writes at once when you finish. It uses memory while the keyboard is closed.") {
            menu("Keep Ready", KeyboardPrefs.WarmChoices, keys.warmMinutes, ::warmLabel, "After the keyboard closes", "warm load memory") { minutes -> update { it.copy(warmMinutes = minutes) } }
            menu("Speech Threads", DictationPrefs.ThreadChoices, dictation.threads, { if (it == 0) "Auto" else "$it" }, words = "processor cores speed") { threads -> model.updateDictation { it.copy(threads = threads) } }
        }
        section("Microphone", "The test records four short clips on this $device, compares the voice with the background noise, then deletes them.") {
            toggle("Noise Suppression", keys.noiseSuppressor, "Reduces steady background noise") { on -> update { it.copy(noiseSuppressor = on) } }
            toggle("Automatic Gain", keys.autoGain, "Evens out quiet and loud speech") { on -> update { it.copy(autoGain = on) } }
            toggle("Echo Canceler", keys.echoCanceler, "Removes sound from the speaker") { on -> update { it.copy(echoCanceler = on) } }
            slider("Input Gain", KeyboardPrefs.GainChoices, keys.inputGain, { "$it%" }, "volume level") { gain -> update { it.copy(inputGain = gain) } }
            button("Find Best Settings", "microphone test tune", busy = test.running, detail = test.line) { model.testMicrophone() }
        }
    }
}

private fun micLabel(mode: MicMode) = when (mode) {
    MicMode.TapAndHold -> "Tap or Hold"
    MicMode.TapOnly -> "Tap"
    MicMode.HoldOnly -> "Hold"
}

private fun micDetail(mode: MicMode) = when (mode) {
    MicMode.TapAndHold -> "Tap to start and stop, or hold to talk"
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
    LazyListScreen("Language", onBack) {
        item(key = "search") { SearchField(query, { query = it }, "Search", Modifier.padding(horizontal = LocalPageFrame.current.side).padding(bottom = 22.dp)) }
        groupRows(found, key = SpeechLanguage::code) { language -> ChoiceRow(language.name, language.code == dictation.language) { model.updateDictation { it.withLanguage(language.code) } } }
        if (found.isEmpty()) item(key = "none") { EmptyText("No Results", "This speech model has no language called \"${query.trim()}\".") }
    }
}
