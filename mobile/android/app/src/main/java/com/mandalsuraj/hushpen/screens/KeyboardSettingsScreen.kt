package com.mandalsuraj.hushpen.screens

import androidx.compose.animation.core.animate
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ime.GIF_NOTICE
import com.mandalsuraj.hushpen.ime.GifSource
import com.mandalsuraj.hushpen.ime.HapticStrength
import com.mandalsuraj.hushpen.ime.KeyFeedback
import com.mandalsuraj.hushpen.ime.KeyLayout
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import com.mandalsuraj.hushpen.ime.KeyboardTheme
import com.mandalsuraj.hushpen.ime.OneHanded
import com.mandalsuraj.hushpen.ime.ToolbarItem
import com.mandalsuraj.hushpen.ime.VoicePicture
import com.mandalsuraj.hushpen.ime.label
import com.mandalsuraj.hushpen.ime.placed
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.PastIcon
import com.mandalsuraj.hushpen.ui.RowLine
import com.mandalsuraj.hushpen.ui.Section
import com.mandalsuraj.hushpen.ui.SettingsPage
import com.mandalsuraj.hushpen.ui.sections
import com.mandalsuraj.hushpen.ui.tap
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

@Composable
fun KeyboardSettingsScreen(model: SettingsViewModel, onLanguage: () -> Unit, onBack: (() -> Unit)?) {
    val notice by model.notice.collectAsStateWithLifecycle()
    SettingsPage("Keyboard", onBack, keyboardSections(model), others = dictationSections(model, onLanguage), notice)
}

@Composable
internal fun keyboardSections(model: SettingsViewModel): List<Section> {
    val keys by model.keyboardPrefs.collectAsStateWithLifecycle()
    val recentEmoji by model.recentEmoji.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val motor = remember { KeyFeedback.motor(context) != null }
    val device = deviceKind()
    val update = { change: (KeyboardPrefs) -> KeyboardPrefs -> model.updateKeyboard(change); Unit }
    return sections {
        section("Sound and Vibration") {
            toggle("Key Sounds", keys.sound, "Silent while the $device is on vibrate", "click") { on -> update { it.copy(sound = on) } }
            slider("Sound Volume", KeyboardPrefs.VolumeChoices, keys.soundVolume, { "$it%" }, "click loud", enabled = keys.sound) { volume -> update { it.copy(soundVolume = volume) } }
            toggle("Vibration", keys.haptics && motor, if (motor) null else "This device has no vibration motor.", "haptic", enabled = motor) { on -> update { it.copy(haptics = on) } }
            segments("Strength", HapticStrength.entries.map { it to if (it == HapticStrength.Light) "Subtle" else it.name }, keys.hapticStrength, "vibration haptic", enabled = keys.haptics && motor) { strength -> update { it.copy(hapticStrength = strength) } }
        }
        section("Size and Layout") {
            toggle("Number Row", keys.numberRow, "Digits above the letters") { on -> update { it.copy(numberRow = on) } }
            segments("Theme", KeyboardTheme.entries.map { it to if (it == KeyboardTheme.System) "Auto" else it.name }, keys.theme, "appearance color") { theme -> update { it.copy(theme = theme) } }
            stepper("Height", List(KeyboardPrefs.HeightSteps) { it }, keys.heightStep, { "${it + 1} of ${KeyboardPrefs.HeightSteps}" }, words = "size tall") { step -> update { it.copy(heightStep = step) } }
            segments("One-Handed", listOf(OneHanded.Left to "Left", OneHanded.Off to "Off", OneHanded.Right to "Right"), keys.oneHanded) { side -> update { it.copy(oneHanded = side) } }
            menu("Layout", KeyLayout.entries, keys.layout, { it.name.uppercase() }) { layout -> update { it.copy(layout = layout) } }
            row("Voice Picture", "dictation wave animation " + VoicePicture.entries.joinToString(" ") { it.label }) { VoicePictureRow(keys.voicePicture) { picture -> update { it.copy(voicePicture = picture) } } }
        }
        section("Tools in the Bar", "Drag a tool by its lines to change the order. In the keyboard, hold a tool and drag it.") {
            row("Tools in the Bar", "toolbar " + keys.pins.joinToString(" ") { it.label }) { PinnedTools(keys.pins) { pins -> update { it.copy(pins = pins) } } }
        }
        section("More Tools") {
            (ToolbarItem.entries - keys.pins.toSet()).forEach { item ->
                row(item.label, "toolbar add", line = PastIcon) { ToolRow(item.label, R.drawable.f7_plus_circle_fill, LocalIos.current.green, "Add ${item.label}", { update { it.togglePin(item) } }) }
            }
            button("Reset Toolbar", enabled = keys.pins != KeyboardPrefs.DefaultPins) { update { it.copy(pins = KeyboardPrefs.DefaultPins) } }
        }
        section("Typing") {
            toggle("Auto-Capitalization", keys.autoCap) { on -> update { it.copy(autoCap = on) } }
            toggle("Suggestions", keys.suggestions, "Words from Android's spell checker over the keys", "predictive words spelling") { on -> update { it.copy(suggestions = on) } }
            toggle(
                "Auto-Correction", keys.autoCorrect && keys.suggestions,
                if (keys.suggestions) "Apply Android’s recommended spelling when you press space" else "Turn on Suggestions first",
                "autocorrect spelling", enabled = keys.suggestions,
            ) { on -> update { it.copy(autoCorrect = on) } }
            toggle("Key Preview", keys.popups, "A large letter above your finger", "character popup shows") { on -> update { it.copy(popups = on) } }
            toggle("Double Space Types a Period", keys.doubleSpace, words = "\".\" shortcut double tap space bar") { on -> update { it.copy(doubleSpace = on) } }
            toggle("Move the Cursor with the Space Bar", keys.trackpad, "Slide or briefly hold, then drag across text or between lines", "trackpad") { on -> update { it.copy(trackpad = on) } }
            toggle("Enable Caps Lock", keys.capsLock, words = "double tap shift") { on -> update { it.copy(capsLock = on) } }
            toggle(
                "Hold for Numbers", keys.numberHints && !keys.numberRow, if (keys.numberRow) "Off while the number row shows" else "On the letters of the top row",
                "hints long press digits", enabled = !keys.numberRow,
            ) { on -> update { it.copy(numberHints = on) } }
            toggle("Hold for Symbols", keys.symbolHints, "On the letters of the lower rows", "hints long press") { on -> update { it.copy(symbolHints = on) } }
        }
        section("Clipboard", "Keeps what you copy while Hushpen is your keyboard. Copied passwords are never kept. Pinned clips are never deleted automatically.") {
            toggle("Clipboard History", keys.clipboard) { on -> update { it.copy(clipboard = on) } }
            toggle("Save Images", keys.clipImages && keys.clipboard, words = "clipboard pictures", enabled = keys.clipboard) { on -> update { it.copy(clipImages = on) } }
        }
        section("Emoji") {
            danger("Clear Recent Emoji", "Clear recent emoji?", null, "Clear", enabled = recentEmoji.isNotEmpty()) { model.clearRecentEmoji() }
        }
        if (GifSource.open != null) section("GIFs", GIF_NOTICE) {
            toggle("GIF Search", keys.gifs, words = "klipy emoji stickers") { on -> update { it.copy(gifs = on) } }
        }
        advanced {
            toggle("Drag to Resize", keys.resizeHandle, "Drag the top edge of the keyboard to change its height", "size height handle") { on -> update { it.copy(resizeHandle = on) } }
            toggle("Key Borders", keys.keyBorders, words = "layout") { on -> update { it.copy(keyBorders = on) } }
            slider("Long Press Delay", KeyboardPrefs.LongPressChoices, keys.longPressMs, { "$it ms" }, "typing hold time") { delay -> update { it.copy(longPressMs = delay) } }
            menu("Clips to Keep", KeyboardPrefs.ClipCountChoices, keys.clipMaxItems, { "$it Clips" }, words = "clipboard at most", enabled = keys.clipboard) { most -> update { it.copy(clipMaxItems = most) } }
            menu("Delete Clips After", KeyboardPrefs.ClipAgeChoices, keys.clipMaxAgeDays, ::ageLabel, words = "clipboard clear", enabled = keys.clipboard) { days -> update { it.copy(clipMaxAgeDays = days) } }
            danger("Clear Clipboard History\u2026", "Clear clipboard history?", "Every saved clip is deleted, pinned ones too.", "Clear Clipboard") { model.clearClipboard() }
        }
    }
}

private val ToolHeight = 52.dp

/** The tools of the bar in their order. A finger on the lines at the right moves one, the red mark takes it out. */
@Composable
private fun PinnedTools(pins: List<ToolbarItem>, onPins: (List<ToolbarItem>) -> Unit) {
    if (pins.isEmpty()) return ListRow("No Tools", titleColor = LocalIos.current.secondary)
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val save by rememberUpdatedState(onPins)
    var order by remember(pins) { mutableStateOf(pins) }
    var held by remember { mutableStateOf<ToolbarItem?>(null) }
    var shift by remember { mutableFloatStateOf(0f) }
    LazyColumn(Modifier.height(ToolHeight * order.size), userScrollEnabled = false) {
        items(order, key = { it }) { item ->
            val up = held == item
            val place = order.indexOf(item)
            ToolRow(
                item.label, R.drawable.f7_minus_circle_fill, LocalIos.current.red, "Remove ${item.label}", { save(order - item) },
                Modifier
                    .zIndex(if (up) 1f else 0f)
                    .then(if (up) Modifier.graphicsLayer { translationY = shift; shadowElevation = 14.dp.toPx() } else Modifier.animateItem(fadeInSpec = null, fadeOutSpec = null))
                    .semantics {
                        customActions = listOfNotNull(
                            if (place > 0) CustomAccessibilityAction("Move up") { save(order.placed(item, place - 1)); true } else null,
                            if (place < order.lastIndex) CustomAccessibilityAction("Move down") { save(order.placed(item, place + 1)); true } else null,
                        )
                    },
                Modifier.pointerInput(item) {
                    detectDragGestures(
                        onDragStart = { if (held == null) { held = item; shift = 0f; haptics.performHapticFeedback(HapticFeedbackType.LongPress) } },
                        onDragEnd = { if (held == item) scope.launch { animate(shift, 0f) { value, _ -> shift = value }; held = null; save(order) } },
                        onDragCancel = { if (held == item) { held = null; order = pins } },
                    ) { change, by ->
                        change.consume()
                        if (held != item) return@detectDragGestures
                        val from = order.indexOf(item)
                        val to = (from + ((shift + by.y) / ToolHeight.toPx()).roundToInt()).coerceIn(order.indices)
                        shift += by.y - (to - from) * ToolHeight.toPx()
                        if (to != from) {
                            order = order.placed(item, to)
                            haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                        }
                    }
                },
                line = place < order.lastIndex && !up,
            )
        }
    }
}

/** A tool with its round mark at the left, and with [grip] the three lines that a finger drags. */
@Composable
private fun ToolRow(name: String, mark: Int, color: Color, action: String, onMark: () -> Unit, modifier: Modifier = Modifier, grip: Modifier? = null, line: Boolean = false) {
    val ios = LocalIos.current
    val frame = LocalPageFrame.current
    // Solid, because a dragged row goes over the others.
    Box(modifier.fillMaxWidth().height(ToolHeight).background(if (frame.list) ios.page else ios.item)) {
        Row(Modifier.fillMaxHeight(), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.width(frame.inset + PastIcon).fillMaxHeight().tap(onClick = onMark).semantics { contentDescription = action }, contentAlignment = Alignment.CenterStart) {
                Icon(painterResource(mark), contentDescription = null, tint = color, modifier = Modifier.padding(start = frame.inset).size(24.dp))
            }
            Text(name, maxLines = 1, modifier = Modifier.weight(1f))
            if (grip != null) Box(grip.width(frame.inset + PastIcon).fillMaxHeight(), contentAlignment = Alignment.CenterEnd) {
                Icon(painterResource(R.drawable.f7_line_horizontal_3), contentDescription = null, tint = ios.tertiary, modifier = Modifier.padding(end = frame.inset).size(24.dp))
            }
        }
        if (line) Box(Modifier.align(Alignment.BottomStart)) { RowLine(frame.inset + PastIcon) }
    }
}

private fun ageLabel(days: Int) = when (days) {
    0 -> "Never"
    1 -> "1 Day"
    else -> "$days Days"
}
