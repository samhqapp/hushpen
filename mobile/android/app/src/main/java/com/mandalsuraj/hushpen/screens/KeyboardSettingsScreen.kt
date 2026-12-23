package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ime.HapticStrength
import com.mandalsuraj.hushpen.ime.KeyLayout
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.MicMode
import com.mandalsuraj.hushpen.ime.MicTuner
import com.mandalsuraj.hushpen.ime.OneHanded
import com.mandalsuraj.hushpen.ime.ToolbarItem
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardStore
import com.mandalsuraj.hushpen.ime.label
import com.mandalsuraj.hushpen.ime.next
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.GroupScope
import com.mandalsuraj.hushpen.ui.HushpenSwitch
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.SectionHeader
import com.mandalsuraj.hushpen.ui.ToggleItem
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

@Composable
fun KeyboardSettingsScreen(repository: PhoneRepository, onBack: () -> Unit) {
    val keys by repository.keyboardPrefs.collectAsStateWithLifecycle()
    val recentEmoji by repository.recentEmoji.collectAsStateWithLifecycle()
    val context = LocalContext.current.applicationContext
    val scope = rememberCoroutineScope()
    val saving = remember { Mutex() }
    var notice by rememberSaveable { mutableStateOf<String?>(null) }
    var testing by remember { mutableStateOf(false) }
    val update: ((KeyboardPrefs) -> KeyboardPrefs) -> Unit = remember(repository) {
        { change ->
            scope.launch {
                try {
                    saving.withLock { repository.setKeyboardPrefs(change(repository.keyboardPrefs.value)) }
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    notice = error.message ?: "The setting was not saved."
                }
            }
        }
    }

    ListScreen(title = "Keyboard", onBack = onBack) {
        Notices(listOfNotNull(notice))
        SectionHeader("Size and layout")
        ListGroup {
            choice("Height", "${keys.heightStep + 1} of ${KeyboardPrefs.HeightSteps}", R.drawable.ms_keyboard) { update { it.copy(heightStep = (it.heightStep + 1) % KeyboardPrefs.HeightSteps) } }
            toggle("Resize handle", "Drag the bar above the keyboard up or down to resize it", R.drawable.ms_keyboard, keys.resizeHandle) { on -> update { it.copy(resizeHandle = on) } }
            choice("One handed mode", oneHandedLabel(keys.oneHanded), R.drawable.ms_keyboard_tab) { update { it.copy(oneHanded = it.oneHanded.next()) } }
            choice("Layout", keys.layout.name.uppercase(), R.drawable.ms_language) { update { it.copy(layout = it.layout.next()) } }
            toggle("Number row", "Always show digits above the letters", R.drawable.ms_keyboard, keys.numberRow) { on -> update { it.copy(numberRow = on) } }
            toggle("Key borders", "Draw each key as its own button", R.drawable.ms_keyboard, keys.keyBorders) { on -> update { it.copy(keyBorders = on) } }
            choice("Appearance", keys.theme.name, R.drawable.ms_settings) { update { it.copy(theme = it.theme.next()) } }
        }
        SectionHeader("Typing")
        ListGroup {
            toggle("Character preview", "Shows a key above your finger", R.drawable.ms_keyboard, keys.popups) { on -> update { it.copy(popups = on) } }
            choice("Long press delay", "${keys.longPressMs} ms", R.drawable.ms_timer) { update { it.copy(longPressMs = KeyboardPrefs.LongPressChoices.after(it.longPressMs)) } }
            toggle("Number hints", "Hold a top row letter for its digit", R.drawable.ms_keyboard, keys.numberHints && !keys.numberRow, enabled = !keys.numberRow) { on -> update { it.copy(numberHints = on) } }
            toggle("Symbol hints", "Hold a letter in the lower rows for a symbol", R.drawable.ms_keyboard, keys.symbolHints) { on -> update { it.copy(symbolHints = on) } }
            toggle("Auto capitalization", "Capitalizes the start of each sentence", R.drawable.ms_shift, keys.autoCap) { on -> update { it.copy(autoCap = on) } }
            toggle("Caps lock", "Double tap shift to lock capitals", R.drawable.ms_shift_lock, keys.capsLock) { on -> update { it.copy(capsLock = on) } }
            toggle("Period shortcut", "Double tap space for a period and a space", R.drawable.ms_keyboard, keys.doubleSpace) { on -> update { it.copy(doubleSpace = on) } }
            toggle("Space bar trackpad", "Hold space and slide to move the cursor", R.drawable.ms_keyboard_tab, keys.trackpad) { on -> update { it.copy(trackpad = on) } }
        }
        SectionHeader("Sound and vibration")
        ListGroup {
            toggle("Key sounds", "Click when you tap a key, silent in vibrate mode", R.drawable.ms_graphic_eq, keys.sound) { on -> update { it.copy(sound = on) } }
            choice("Sound volume", "${keys.soundVolume}%", R.drawable.ms_graphic_eq) { update { it.copy(soundVolume = KeyboardPrefs.VolumeChoices.after(it.soundVolume)) } }
            toggle("Vibration", "A short tick on each key", R.drawable.ms_vibration, keys.haptics) { on -> update { it.copy(haptics = on) } }
            choice("Vibration strength", strengthLabel(keys.hapticStrength), R.drawable.ms_vibration) { update { it.copy(hapticStrength = it.hapticStrength.next()) } }
            toggle("Dictation sounds", "A short tone when listening starts and stops", R.drawable.ms_graphic_eq, keys.cue) { on -> update { it.copy(cue = on) } }
        }
        SectionHeader("Toolbar")
        ListGroup {
            (keys.pins + (ToolbarItem.entries - keys.pins.toSet())).forEach { item ->
                val place = keys.pins.indexOf(item)
                row { shape ->
                    GroupItem(
                        shape = shape,
                        headline = item.label,
                        supporting = if (place >= 0) "Pinned, place ${place + 1}" else "Not pinned",
                        trailing = {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                if (place >= 0) {
                                    Mover("Move ${item.label} earlier", 90f, place > 0) { update { it.movePin(item, -1) } }
                                    Mover("Move ${item.label} later", 270f, place < keys.pins.lastIndex) { update { it.movePin(item, 1) } }
                                }
                                HushpenSwitch(checked = place >= 0, onCheckedChange = { update { it.togglePin(item) } })
                            }
                        },
                    )
                }
            }
            choice("Reset toolbar", "Puts back the buttons Hushpen started with", R.drawable.ms_replay) { update { it.copy(pins = KeyboardPrefs.DefaultPins) } }
            row { shape ->
                GroupItem(
                    shape = shape,
                    headline = "Clear recent emoji",
                    supporting = if (recentEmoji.isEmpty()) "No recent emoji" else recentEmoji.take(8).joinToString(" "),
                    icon = R.drawable.ms_mood,
                    modifier = Modifier.clickable(enabled = recentEmoji.isNotEmpty()) {
                        scope.launch {
                            try {
                                repository.clearRecentEmoji()
                            } catch (error: CancellationException) {
                                throw error
                            } catch (error: Exception) {
                                notice = error.message ?: "Recent emoji were not cleared."
                            }
                        }
                    },
                )
            }
        }
        GroupFooter("Pinned buttons sit beside the mic, in this order. You can also open Tools inside the keyboard, hold a button and drag it to the bar.")
        SectionHeader("Dictation")
        ListGroup {
            choice("Mic button", micLabel(keys.micMode), R.drawable.ms_mic) { update { it.copy(micMode = it.micMode.next()) } }
            toggle("Start dictation when the keyboard opens", "Starts listening as soon as you tap a text field", R.drawable.ms_graphic_eq, keys.autoStart) { on -> update { it.copy(autoStart = on) } }
            toggle("Show words while you talk", "Shows live text in the bar above the keys", R.drawable.ms_auto_awesome, keys.livePreview) { on -> update { it.copy(livePreview = on) } }
            toggle("Space after dictation", "Adds a space after inserted text", R.drawable.ms_keyboard, keys.trailingSpace) { on -> update { it.copy(trailingSpace = on) } }
            choice("Longest recording", "${keys.maxMinutes} minutes", R.drawable.ms_timer) { update { it.copy(maxMinutes = KeyboardPrefs.MaxMinuteChoices.after(it.maxMinutes)) } }
            toggle("Pause other audio", "Pauses music and videos while you dictate", R.drawable.ms_graphic_eq, keys.muteOthers) { on -> update { it.copy(muteOthers = on) } }
            choice("Keep the model ready", warmLabel(keys.warmMinutes), R.drawable.ms_timer) { update { it.copy(warmMinutes = KeyboardPrefs.WarmChoices.after(it.warmMinutes)) } }
        }
        SectionHeader("Microphone")
        ListGroup {
            toggle("Noise suppression", "Reduces steady background noise", R.drawable.ms_mic, keys.noiseSuppressor) { on -> update { it.copy(noiseSuppressor = on) } }
            toggle("Automatic gain", "Evens out quiet and loud speech", R.drawable.ms_mic, keys.autoGain) { on -> update { it.copy(autoGain = on) } }
            toggle("Echo canceler", "Removes sound coming from the phone speaker", R.drawable.ms_mic, keys.echoCanceler) { on -> update { it.copy(echoCanceler = on) } }
            choice("Input gain", "${keys.inputGain}%", R.drawable.ms_graphic_eq) { update { it.copy(inputGain = KeyboardPrefs.GainChoices.after(it.inputGain)) } }
            row { shape ->
                GroupItem(
                    shape = shape,
                    headline = "Find best settings",
                    supporting = if (testing) notice ?: "Listening" else "Talk normally for about 7 seconds",
                    supportingLines = 2,
                    icon = R.drawable.ms_auto_awesome,
                    modifier = Modifier.clickable(enabled = !testing) {
                        testing = true
                        scope.launch {
                            notice = try {
                                val trials = MicTuner.run(context) { step, count -> notice = "Keep talking. Test $step of $count" }
                                val best = MicTuner.best(trials)
                                if (best == null || !MicTuner.heard(trials)) {
                                    "No speech was heard. Nothing changed."
                                } else {
                                    saving.withLock {
                                        repository.setKeyboardPrefs(repository.keyboardPrefs.value.copy(noiseSuppressor = best.noiseSuppressor, autoGain = best.autoGain, echoCanceler = best.echoCanceler, inputGain = best.gain))
                                    }
                                    "Best settings applied."
                                }
                            } catch (error: CancellationException) {
                                throw error
                            } catch (error: Exception) {
                                error.message ?: "The mic test failed."
                            } finally {
                                testing = false
                            }
                        }
                    },
                )
            }
        }
        GroupFooter("The test records four short clips on this phone, compares their voice level and background noise, then deletes them.")
        SectionHeader("Clipboard")
        ListGroup {
            toggle("Clipboard history", "Saves what you copy while this keyboard is open", R.drawable.ms_content_paste, keys.clipboard) { on -> update { it.copy(clipboard = on) } }
            toggle("Save images", "Keeps copied images with small previews", R.drawable.ms_content_paste, keys.clipImages && keys.clipboard, enabled = keys.clipboard) { on -> update { it.copy(clipImages = on) } }
            choice("Keep at most", "${keys.clipMaxItems} clips", R.drawable.ms_content_paste) { update { it.copy(clipMaxItems = KeyboardPrefs.ClipCountChoices.after(it.clipMaxItems)) } }
            choice("Delete clips after", ageLabel(keys.clipMaxAgeDays), R.drawable.ms_timer) { update { it.copy(clipMaxAgeDays = KeyboardPrefs.ClipAgeChoices.after(it.clipMaxAgeDays)) } }
            choice("Clear clipboard history", "Deletes every saved clip, pinned ones too", R.drawable.ms_delete) {
                scope.launch {
                    notice = try {
                        withContext(Dispatchers.IO) { ClipboardStore(context).use { it.clear(keepPinned = false) } }
                        "Clipboard history cleared."
                    } catch (error: CancellationException) {
                        throw error
                    } catch (error: Exception) {
                        error.message ?: "The clipboard was not cleared."
                    }
                }
            }
        }
        GroupFooter("Pinned clips are never deleted automatically.")
    }
}

@Composable
private fun Mover(description: String, turn: Float, enabled: Boolean, onClick: () -> Unit) {
    IconButton(onClick = onClick, enabled = enabled) {
        Icon(painterResource(R.drawable.ms_arrow_back), contentDescription = description, modifier = Modifier.size(20.dp).rotate(turn))
    }
}

private fun GroupScope.toggle(headline: String, supporting: String, icon: Int, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) = row { shape ->
    ToggleItem(shape = shape, headline = headline, supporting = supporting, supportingLines = 2, icon = icon, checked = checked, enabled = enabled, onCheckedChange = onChange)
}

private fun GroupScope.choice(headline: String, value: String, icon: Int, onClick: () -> Unit) = row { shape ->
    GroupItem(shape = shape, headline = headline, supporting = value, icon = icon, modifier = Modifier.clickable(onClick = onClick))
}

private fun <T> List<T>.after(current: T): T = getOrElse(indexOf(current) + 1) { first() }

private fun oneHandedLabel(mode: OneHanded) = when (mode) {
    OneHanded.Off -> "Off"
    OneHanded.Left -> "Keys on the left"
    OneHanded.Right -> "Keys on the right"
}

private fun strengthLabel(strength: HapticStrength) = when (strength) {
    HapticStrength.Light -> "Subtle"
    HapticStrength.Medium -> "Medium"
    HapticStrength.Strong -> "Strong"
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

private fun ageLabel(days: Int) = when (days) {
    0 -> "Never"
    1 -> "1 day"
    else -> "$days days"
}
