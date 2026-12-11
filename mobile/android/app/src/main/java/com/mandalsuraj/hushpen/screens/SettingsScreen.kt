package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.BuildConfig
import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.MicMode
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.GroupScope
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.SectionHeader
import com.mandalsuraj.hushpen.ui.ToggleItem

@Composable
fun SettingsScreen(model: SettingsViewModel, onOpen: (Screen) -> Unit, onLicenses: () -> Unit, onBack: () -> Unit) {
    val cleanup by model.cleanupEnabled.collectAsStateWithLifecycle()
    val available by model.systemAvailable.collectAsStateWithLifecycle()
    val keys by model.keyboardPrefs.collectAsStateWithLifecycle()
    val dictation by model.dictationPrefs.collectAsStateWithLifecycle()
    val languages by model.speechLanguages.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    val catalog by model.models.collectAsStateWithLifecycle()
    val selected by model.selectedModel.collectAsStateWithLifecycle()
    val presets by model.presets.collectAsStateWithLifecycle()
    val storage by model.storageBytes.collectAsStateWithLifecycle()
    var choosingLanguage by rememberSaveable { mutableStateOf(false) }
    val speech = catalog.filter { it.kind == ModelKind.SPEECH }
    val current = speech.firstOrNull { it.id == selected } ?: speech.firstOrNull { it.recommended }

    ListScreen(title = "Settings", onBack = onBack) {
        Notices(listOfNotNull(notice))
        SectionHeader("Dictation")
        ListGroup {
            link("Speech model", current?.name ?: "Choose a model", R.drawable.ms_graphic_eq) { onOpen(Screen.Models) }
            choice("Language", languageLabel(dictation.language, languages), R.drawable.ms_language) { choosingLanguage = true }
            choice("Mic button", micLabel(keys.micMode), R.drawable.ms_mic) { model.updateKeyboard { it.copy(micMode = it.micMode.next()) } }
            toggle("Live text", "Shows words as you speak", R.drawable.ms_graphic_eq, keys.livePreview) { on -> model.updateKeyboard { it.copy(livePreview = on) } }
            toggle("Start dictation when the keyboard opens", "Starts listening as soon as you tap a text field", R.drawable.ms_mic_fill, keys.autoStart) { on -> model.updateKeyboard { it.copy(autoStart = on) } }
            toggle("Space after dictation", "Adds a space after inserted text", R.drawable.ms_keyboard, keys.trailingSpace) { on -> model.updateKeyboard { it.copy(trailingSpace = on) } }
            choice("Keep speech model ready", warmLabel(keys.warmMinutes), R.drawable.ms_timer) {
                model.updateKeyboard { it.copy(warmMinutes = KeyboardPrefs.WarmChoices.next(it.warmMinutes)) }
            }
            choice("Speech threads", if (dictation.threads == 0) "Auto" else "${dictation.threads} threads", R.drawable.ms_bolt_fill) {
                model.updateDictation { it.copy(threads = DictationPrefs.ThreadChoices.next(it.threads)) }
            }
        }
        GroupFooter("A ready model starts transcribing the moment you finish. It uses memory while the keyboard is idle.")
        SectionHeader("Cleanup")
        ListGroup {
            row { shape ->
                ToggleItem(
                    shape = shape,
                    headline = "AI cleanup",
                    supporting = when {
                        !available -> "Uses a downloaded cleanup model. Choose one in Models."
                        cleanup -> "On. Uses the system model first."
                        else -> "Uses the system model first"
                    },
                    supportingLines = 2,
                    icon = R.drawable.ms_auto_awesome,
                    checked = cleanup,
                    onCheckedChange = { model.setCleanup(it) },
                )
            }
            link("Cleanup style", presets.firstOrNull { it.id == dictation.profile }?.name ?: profileLabel(dictation.profile), R.drawable.ms_auto_awesome) { onOpen(Screen.Presets) }
            toggle("Tidy with rules", "Removes fillers and repeats, adds capitals and periods", R.drawable.ms_check, dictation.rules) { on -> model.updateDictation { it.copy(rules = on) } }
            toggle("Spoken punctuation", "Say “comma” or “new line” to write it", R.drawable.ms_keyboard, dictation.spokenPunctuation && dictation.rules, enabled = dictation.rules) { on -> model.updateDictation { it.copy(spokenPunctuation = on) } }
            link("Dictionary", "Names and terms to spell your way", R.drawable.ms_search) { onOpen(Screen.Dictionary) }
        }
        GroupFooter("Rules always run on this phone. The cleanup style guides the cleanup model.")
        SectionHeader("Keyboard")
        ListGroup {
            link("Keyboard", "Layout, size, sounds, haptics, clipboard, and microphone", R.drawable.ms_keyboard) { onOpen(Screen.Keyboard) }
        }
        SectionHeader("Connections")
        ListGroup {
            link("Online models", "OpenAI style endpoints for speech and cleanup", R.drawable.ms_language) { onOpen(Screen.Online) }
            link("Remote devices", "Use models on your computer or server", R.drawable.ms_computer) { onOpen(Screen.Remote) }
        }
        SectionHeader("Read aloud")
        ListGroup {
            link("Read aloud", "Voices and speed for spoken text", R.drawable.ms_graphic_eq) { onOpen(Screen.ReadAloud) }
        }
        SectionHeader("Data")
        ListGroup {
            link("Storage", if (storage > 0) sizeLabel(storage.toULong()) + " used" else "Models, history, audio, and cache", R.drawable.ms_deployed_code) { onOpen(Screen.Storage) }
            link("History", "Search, copy, and export dictations", R.drawable.ms_replay) { onOpen(Screen.History) }
        }
        SectionHeader("About")
        ListGroup {
            row { shape -> GroupItem(shape = shape, headline = "Version", supporting = BuildConfig.VERSION_NAME, icon = R.drawable.ms_check_circle) }
            row { shape ->
                GroupItem(
                    shape = shape,
                    headline = "Open-source licenses",
                    supporting = "Hushpen is licensed under AGPL-3.0-or-later.",
                    supportingLines = 2,
                    icon = R.drawable.ms_license,
                    modifier = Modifier.clickable(onClick = onLicenses),
                )
            }
        }
    }
    if (choosingLanguage) {
        LanguageDialog(
            prefs = dictation,
            languages = languages,
            onChoose = { code ->
                model.updateDictation { it.withLanguage(code) }
                choosingLanguage = false
            },
            onDismiss = { choosingLanguage = false },
        )
    }
}

private fun GroupScope.toggle(headline: String, supporting: String, icon: Int, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) = row { shape ->
    ToggleItem(shape = shape, headline = headline, supporting = supporting, supportingLines = 2, icon = icon, checked = checked, enabled = enabled, onCheckedChange = onChange)
}

private fun GroupScope.choice(headline: String, value: String, icon: Int, onClick: () -> Unit) = row { shape ->
    GroupItem(shape = shape, headline = headline, supporting = value, icon = icon, modifier = Modifier.clickable(onClick = onClick))
}

private fun GroupScope.link(headline: String, value: String, icon: Int, onClick: () -> Unit) = row { shape ->
    GroupItem(
        shape = shape,
        headline = headline,
        supporting = value,
        icon = icon,
        modifier = Modifier.clickable(onClick = onClick),
        trailing = { Icon(painterResource(R.drawable.ms_arrow_forward), contentDescription = null) },
    )
}

private inline fun <reified T : Enum<T>> T.next(): T = enumValues<T>().let { it[(ordinal + 1) % it.size] }

private fun <T> List<T>.next(current: T): T = getOrElse(indexOf(current) + 1) { first() }

private fun profileLabel(profile: String) = profile.replaceFirstChar { it.uppercase() }

private fun languageLabel(code: String, languages: List<SpeechLanguage>) = when {
    code == DictationPrefs.AUTO -> if (languages.size == 1) languages[0].name else "Auto"
    else -> languages.firstOrNull { it.code == code }?.name ?: "Auto. This model does not know the chosen language."
}

internal fun languageChoices(languages: List<SpeechLanguage>, recent: List<String>): List<SpeechLanguage> {
    val recents = recent.mapNotNull { code -> languages.firstOrNull { it.code == code } }
    return listOf(SpeechLanguage(DictationPrefs.AUTO, "Auto")) + recents + (languages - recents.toSet())
}

@Composable
private fun LanguageDialog(prefs: DictationPrefs, languages: List<SpeechLanguage>, onChoose: (String) -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Language") },
        text = {
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 420.dp)) {
                items(languageChoices(languages, prefs.recentLanguages), key = { it.code }) { language ->
                    ListItem(
                        headlineContent = { Text(language.name) },
                        leadingContent = { RadioButton(selected = language.code == prefs.language, onClick = null) },
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        modifier = Modifier.clickable { onChoose(language.code) },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Close") } },
    )
}

private fun micLabel(mode: MicMode) = when (mode) {
    MicMode.TapAndHold -> "Tap to start and stop, or hold to talk"
    MicMode.TapOnly -> "Tap to start and stop"
    MicMode.HoldOnly -> "Hold to talk, release to finish"
}

private fun warmLabel(minutes: Int) = when (minutes) {
    0 -> "Unload when the keyboard closes"
    1 -> "1 minute after the keyboard closes"
    else -> "$minutes minutes after the keyboard closes"
}
