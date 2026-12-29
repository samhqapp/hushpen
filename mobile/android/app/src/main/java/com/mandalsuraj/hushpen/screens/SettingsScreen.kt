package com.mandalsuraj.hushpen.screens

import android.content.Intent
import androidx.compose.foundation.clickable
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.BuildConfig
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.data.HistoryPrefs
import com.mandalsuraj.hushpen.ime.languageName
import com.mandalsuraj.hushpen.ui.GroupScope
import com.mandalsuraj.hushpen.ui.IosAlert
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.PastIcon
import com.mandalsuraj.hushpen.ui.ReadyMark
import com.mandalsuraj.hushpen.ui.SectionsScope
import com.mandalsuraj.hushpen.ui.SettingsPage
import com.mandalsuraj.hushpen.ui.sections

/** The Settings tab: what is used most at the top, and what few people change closed at the end. A search also finds the rows of the Keyboard and Dictation pages. [open] is the page beside the list. */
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
    val languages by model.speechLanguages.collectAsStateWithLifecycle()
    val missing by model.needsCleanupModel.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    var shorter by remember { mutableStateOf<Int?>(null) }
    val speech = models.filter { it.kind == ModelKind.SPEECH }
    // No name until the model is on the phone, and nothing at all while the list loads.
    val current = speech.firstOrNull { it.id == selected && it.status == ModelStatus.READY }?.name ?: "None".takeIf { speech.isNotEmpty() }
    val device = deviceKind()
    val context = LocalContext.current
    val keyboardReady = setup.keyboardEnabled && setup.keyboardSelected
    val offered = models.any { it.kind == ModelKind.CLEANUP }
    val cleanupNote = when {
        missing && offered -> "Needs a cleanup model. Until you download one, only Tidy with Rules runs."
        missing -> "This $device has too little memory for a cleanup model. A computer or a server can do it: see Remote Devices and Online Models under Advanced."
        available -> "Uses Android's built-in AI model while Hushpen is on screen, and the downloaded cleanup model in other apps."
        else -> "Uses the downloaded cleanup model."
    }

    // At the top until both work. After that there is nothing to do here, so it goes down the page.
    fun SectionsScope.setupRows() = section("Setup") {
        permission("Microphone", R.drawable.f7_mic, if (setup.microphoneGranted) "Allowed" else "Allow", setup.microphoneGranted, actions.allowMicrophone)
        permission(
            "Hushpen Keyboard", R.drawable.f7_keyboard, if (!setup.keyboardEnabled) "Turn On" else if (!setup.keyboardSelected) "Switch" else "On",
            keyboardReady, if (setup.keyboardEnabled) actions.pickKeyboard else actions.turnOnKeyboard,
        )
    }

    val page = sections {
        val works = setup.microphoneGranted && keyboardReady
        if (!works) setupRows()
        section {
            link("Language", languageName(dictation.language, languages), words = "speech dictation", icon = R.drawable.ms_translate, open = open == Screen.Language) { onOpen(Screen.Language) }
            link("Models", current, words = "speech text cleanup download", icon = R.drawable.f7_cube_box, open = open == Screen.Models) { onOpen(Screen.Models) }
            link("Keyboard Settings", icon = R.drawable.f7_gear_alt, open = open == Screen.Keyboard) { onOpen(Screen.Keyboard) }
            link("Dictation", words = "microphone", icon = R.drawable.f7_waveform, open = open == Screen.Dictation) { onOpen(Screen.Dictation) }
        }
        section("Cleanup", "The rules run on this $device without AI. AI Cleanup follows the chosen preset.") {
            toggle("AI Cleanup", cleanup, cleanupNote, icon = R.drawable.f7_text_badge_checkmark) { model.setCleanup(it) }
            if (missing && offered) link("Download a Cleanup Model", words = "ai", icon = R.drawable.f7_arrow_down_circle) { onOpen(Screen.Models) }
            link("Cleanup Preset", presets.firstOrNull { it.id == dictation.profile }?.name, words = "style prompt", icon = R.drawable.f7_text_quote, open = open == Screen.Presets) { onOpen(Screen.Presets) }
            link("Dictionary", words = "names terms words spelling", icon = R.drawable.f7_book, open = open == Screen.Dictionary) { onOpen(Screen.Dictionary) }
            toggle("Tidy with Rules", dictation.rules, "Removes fillers and repeats, adds capitals and periods", icon = R.drawable.f7_textformat) { on -> model.updateDictation { it.copy(rules = on) } }
            toggle(
                "Spoken Punctuation", dictation.spokenPunctuation && dictation.rules, if (dictation.rules) "Say \"comma\" or \"new line\"" else "Needs Tidy with Rules",
                "comma new line", R.drawable.f7_quote_bubble, enabled = dictation.rules,
            ) { on -> model.updateDictation { it.copy(spokenPunctuation = on) } }
        }
        section {
            link("Read Aloud", words = "voices speed speak models", icon = R.drawable.f7_speaker_2, open = open == Screen.ReadAloud) { onOpen(Screen.ReadAloud) }
        }
        section("History", "History stays on this $device and is never sent anywhere.") {
            menu("Keep History", HistoryPrefs.KeepChoices, history.keepDays, ::keepLabel, icon = R.drawable.f7_clock) { days ->
                if (days != 0 && (history.keepDays == 0 || days < history.keepDays)) shorter = days else model.updateHistory { it.copy(keepDays = days) }
            }
            link("Storage", if (storage > 0) sizeLabel(storage.toULong()) else null, words = "space cache audio delete models", icon = R.drawable.f7_tray, open = open == Screen.Storage) { onOpen(Screen.Storage) }
        }
        section("Stats", "Your typing speed in words per minute. Stats uses it to work out the time dictation saved you.") {
            stepper("Typing Speed", HistoryPrefs.SpeedChoices, history.typingSpeed, { "$it" }, "words a minute time saved", R.drawable.f7_timer) { speed -> model.updateHistory { it.copy(typingSpeed = speed) } }
        }
        if (works) setupRows()
        section("About", "Hushpen is licensed under AGPL-3.0-or-later.") {
            link("Open-Source Licenses", icon = R.drawable.f7_doc_text, onClick = onLicenses)
            link("Privacy Policy", words = "data", icon = R.drawable.f7_checkmark_shield) { runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, PRIVACY.toUri())) } }
            reading("Version", BuildConfig.VERSION_NAME, icon = R.drawable.f7_info_circle)
        }
        advanced {
            link("Remote Devices", words = "computer desktop pair encrypted sync", icon = R.drawable.f7_desktopcomputer, open = open == Screen.Remote) { onOpen(Screen.Remote) }
            link("Online Models", words = "server endpoint api key", icon = R.drawable.f7_globe, open = open == Screen.Online) { onOpen(Screen.Online) }
            danger("Clear History\u2026", "Clear all history?", "Every dictation is removed from this $device. This cannot be undone.", "Clear History") { model.clearHistory() }
        }
    }
    // The Language row is on this page already.
    SettingsPage("Settings", onBack = null, page, others = keyboardSections(model) + dictationSections(model, onLanguage = null), notice)

    // The question Apple's Messages asks before a shorter time deletes what is older.
    val days = remember(shorter != null) { shorter ?: 0 }
    IosAlert(
        shorter != null, "Delete Older Dictations?", "Every dictation older than ${keepLabel(days).lowercase()} is deleted from this $device. This cannot be undone.", "Delete",
        onConfirm = { model.updateHistory { it.copy(keepDays = days) } }, onClose = { shorter = null },
    )
}

private const val PRIVACY = "https://hushpen.samhq.app/privacy"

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
