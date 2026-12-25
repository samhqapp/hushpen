package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.languageName
import com.mandalsuraj.hushpen.ui.ListGroup

/** The settings people change from day to day, on Home. They are the same ones as in Settings, not copies. */
@Composable
internal fun QuickSettings(model: SettingsViewModel, onOpen: (Screen) -> Unit) {
    val keys by model.keyboardPrefs.collectAsStateWithLifecycle()
    val dictation by model.dictationPrefs.collectAsStateWithLifecycle()
    val cleanup by model.cleanupEnabled.collectAsStateWithLifecycle()
    val languages by model.speechLanguages.collectAsStateWithLifecycle()
    val models by model.models.collectAsStateWithLifecycle()
    val selected by model.selectedModel.collectAsStateWithLifecycle()
    val missing by model.needsCleanupModel.collectAsStateWithLifecycle()
    val remote by model.remoteSpeech.collectAsStateWithLifecycle()
    val offered = models.any { it.kind == ModelKind.CLEANUP }
    val update = { change: (KeyboardPrefs) -> KeyboardPrefs -> model.updateKeyboard(change); Unit }
    val speech = models.filter { it.kind == ModelKind.SPEECH }
    val current = speech.firstOrNull { it.id == selected && it.status == ModelStatus.READY }?.name ?: "None".takeIf { speech.isNotEmpty() }
    Column(Modifier.testTag("home.quick")) {
        ListGroup {
            link("Language", languageName(dictation.language, languages), icon = R.drawable.f7_globe) { onOpen(Screen.Language) }
            link("Speech Model", current, icon = R.drawable.f7_cube_box) { onOpen(Screen.Models) }
            toggle("AI Cleanup", cleanup, if (!missing) null else if (offered) "Needs a cleanup model" else "Too little memory for a cleanup model", icon = R.drawable.f7_text_badge_checkmark) { model.setCleanup(it) }
            if (missing && offered) link("Download a Cleanup Model", icon = R.drawable.f7_arrow_down_circle) { onOpen(Screen.Models) }
            toggle("Live Text", keys.livePreview && !remote, "Off while a computer or a server does speech".takeIf { remote }, icon = R.drawable.f7_waveform, enabled = !remote) { on -> update { it.copy(livePreview = on) } }
            toggle("Dictation Sounds", keys.cue, icon = R.drawable.f7_speaker_2) { on -> update { it.copy(cue = on) } }
            link("Dictionary", icon = R.drawable.f7_book) { onOpen(Screen.Dictionary) }
            link("Keyboard Settings", icon = R.drawable.f7_keyboard) { onOpen(Screen.Keyboard) }
        }
    }
}
