package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.BuildConfig
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.data.HistoryPrefs
import com.mandalsuraj.hushpen.ui.GroupScope
import com.mandalsuraj.hushpen.ui.IosAlert
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.PastIcon
import com.mandalsuraj.hushpen.ui.ReadyMark
import com.mandalsuraj.hushpen.ui.SettingsPage
import com.mandalsuraj.hushpen.ui.sections

/** The Settings tab in the iPhone app's order. A search also finds the rows of the Keyboard and Dictation pages. [open] is the page beside the list. */
@Composable
fun SettingsScreen(model: SettingsViewModel, onboarding: OnboardingViewModel, actions: SetupActions, open: Screen?, onOpen: (Screen) -> Unit, onLicenses: () -> Unit) {
    val setup by onboarding.state.collectAsStateWithLifecycle()
    val cleanup by model.cleanupEnabled.collectAsStateWithLifecycle()
    val available by model.systemAvailable.collectAsStateWithLifecycle()
    val dictation by model.dictationPrefs.collectAsStateWithLifecycle()
    val history by model.historyPrefs.collectAsStateWithLifecycle()
    val models by model.models.collectAsStateWithLifecycle()
    val selected by model.selectedModel.collectAsStateWithLifecycle()
    val presets by model.presets.collectAsStateWithLifecycle()
    val storage by model.storageBytes.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    var shorter by remember { mutableStateOf<Int?>(null) }
    val speech = models.filter { it.kind == ModelKind.SPEECH }
    // No name until the model is on the phone, and nothing at all while the list loads.
    val current = speech.firstOrNull { it.id == selected && it.status == ModelStatus.READY }?.name ?: "None".takeIf { speech.isNotEmpty() }
    val device = deviceKind()

    val page = sections {
        section("Keyboard") {
            permission("Microphone", R.drawable.f7_mic, if (setup.microphoneGranted) "Allowed" else "Allow", setup.microphoneGranted, actions.allowMicrophone)
            permission(
                "Hushpen Keyboard", R.drawable.f7_keyboard,
                if (!setup.keyboardEnabled) "Turn On" else if (!setup.keyboardSelected) "Switch" else "On",
                setup.keyboardEnabled && setup.keyboardSelected,
                if (setup.keyboardEnabled) actions.pickKeyboard else actions.turnOnKeyboard,
            )
            link("Keyboard Settings", icon = R.drawable.f7_gear_alt, open = open == Screen.Keyboard) { onOpen(Screen.Keyboard) }
            link("Dictation", icon = R.drawable.f7_waveform, open = open == Screen.Dictation) { onOpen(Screen.Dictation) }
        }
        section("Models") {
            link("Models", current, words = "speech text cleanup download", icon = R.drawable.f7_cube_box, open = open == Screen.Models) { onOpen(Screen.Models) }
            link("Read Aloud", words = "voices speed speak", icon = R.drawable.f7_speaker_2, open = open == Screen.ReadAloud) { onOpen(Screen.ReadAloud) }
            link("Online Models", words = "server endpoint api key", icon = R.drawable.f7_globe, open = open == Screen.Online) { onOpen(Screen.Online) }
            link("Remote Devices", words = "computer desktop pair", icon = R.drawable.f7_desktopcomputer, open = open == Screen.Remote) { onOpen(Screen.Remote) }
        }
        section("Cleanup", "Rules always run on this $device. The preset guides the cleanup model.") {
            toggle("AI Cleanup", cleanup, if (available) "Uses the system model first." else "Uses a downloaded cleanup model. Choose one in Models.", icon = R.drawable.f7_text_badge_checkmark) { model.setCleanup(it) }
            link("Preset", presets.firstOrNull { it.id == dictation.profile }?.name, words = "style prompt", icon = R.drawable.f7_text_quote, open = open == Screen.Presets) { onOpen(Screen.Presets) }
            toggle("Tidy with Rules", dictation.rules, "Removes fillers and repeats, adds capitals and periods", icon = R.drawable.f7_textformat) { on -> model.updateDictation { it.copy(rules = on) } }
            toggle(
                "Spoken Punctuation", dictation.spokenPunctuation && dictation.rules, "Say \"comma\" or \"new line\"",
                icon = R.drawable.f7_quote_bubble, enabled = dictation.rules,
            ) { on -> model.updateDictation { it.copy(spokenPunctuation = on) } }
            link("Dictionary", words = "names terms words spelling", icon = R.drawable.f7_book, open = open == Screen.Dictionary) { onOpen(Screen.Dictionary) }
        }
        section("History", "History stays on this $device and is never sent anywhere.") {
            menu("Keep History", HistoryPrefs.KeepChoices, history.keepDays, ::keepLabel, icon = R.drawable.f7_clock) { days ->
                if (days != 0 && (history.keepDays == 0 || days < history.keepDays)) shorter = days else model.updateHistory { it.copy(keepDays = days) }
            }
            link("Storage", if (storage > 0) sizeLabel(storage.toULong()) else null, words = "space cache audio delete", icon = R.drawable.f7_tray, open = open == Screen.Storage) { onOpen(Screen.Storage) }
            danger("Clear History\u2026", "Clear all history?", "Every dictation is removed from this $device. This cannot be undone.", "Clear History") { model.clearHistory() }
        }
        section("Stats", "The words you type in a minute. Stats compares your dictations with it for the time saved.") {
            stepper("Typing Speed", HistoryPrefs.SpeedChoices, history.typingSpeed, { "$it" }, "words a minute time saved", R.drawable.f7_timer) { speed -> model.updateHistory { it.copy(typingSpeed = speed) } }
        }
        section("About", "Hushpen is licensed under AGPL-3.0-or-later.") {
            link("Open-Source Licenses", icon = R.drawable.f7_doc_text, onClick = onLicenses)
            reading("Version", BuildConfig.VERSION_NAME, icon = R.drawable.f7_info_circle)
        }
    }
    SettingsPage("Settings", onBack = null, page, others = keyboardSections(model) + dictationSections(model) { onOpen(Screen.Language) }, notice)

    // The question Apple's Messages asks before a shorter time deletes what is older.
    val days = remember(shorter != null) { shorter ?: 0 }
    IosAlert(
        shorter != null, "Delete Older Dictations?", "Every dictation older than ${keepLabel(days).lowercase()} is deleted from this $device. This cannot be undone.", "Delete",
        onConfirm = { model.updateHistory { it.copy(keepDays = days) } }, onClose = { shorter = null }, destructive = true,
    )
}

private fun keepLabel(days: Int) = when (days) {
    0 -> "Forever"
    365 -> "1 Year"
    90 -> "3 Months"
    else -> "1 Month"
}

/** What Android has to allow: a green check once it does, else a blue word that opens the right place. */
private fun GroupScope.permission(title: String, icon: Int, state: String, granted: Boolean, onClick: () -> Unit) = row(title, state, line = PastIcon) {
    if (granted) {
        ListRow(title, Modifier.semantics(mergeDescendants = true) { }, icon = icon, value = state) { ReadyMark("") }
    } else {
        ListRow(title, Modifier.clickable(role = Role.Button, onClick = onClick), icon = icon) { Text(state, color = LocalIos.current.tint, maxLines = 1) }
    }
}
