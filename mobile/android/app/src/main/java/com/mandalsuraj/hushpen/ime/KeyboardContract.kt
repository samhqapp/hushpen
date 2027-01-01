package com.mandalsuraj.hushpen.ime

import android.content.SharedPreferences
import android.text.InputType
import android.view.inputmethod.EditorInfo
import androidx.compose.runtime.Immutable
import com.mandalsuraj.hushpen.R
import java.io.File

enum class KeyboardTheme { System, Light, Dark }
enum class HapticStrength { Light, Medium, Strong }
enum class MicMode { TapAndHold, TapOnly, HoldOnly }
enum class OneHanded { Off, Left, Right }
enum class KeyLayout { Qwerty, Qwertz, Azerty }
enum class ToolbarItem { Clipboard, Undo, Redo, Presets, Language, PasteLast, ReadAloud, Edit, KeyboardPicker }

@Immutable
data class KeyboardPrefs(
    val sound: Boolean = true,
    val haptics: Boolean = true,
    val hapticStrength: HapticStrength = HapticStrength.Light,
    val popups: Boolean = true,
    val autoCap: Boolean = true,
    val doubleSpace: Boolean = true,
    val suggestions: Boolean = true,
    val autoCorrect: Boolean = false,
    val capsLock: Boolean = true,
    val trackpad: Boolean = true,
    val numberHints: Boolean = false,
    val theme: KeyboardTheme = KeyboardTheme.System,
    val micMode: MicMode = MicMode.TapAndHold,
    val autoStart: Boolean = false,
    val warmMinutes: Int = 5,
    val trailingSpace: Boolean = true,
    val heightStep: Int = 2,
    val resizeHandle: Boolean = true,
    val oneHanded: OneHanded = OneHanded.Off,
    val numberRow: Boolean = false,
    val longPressMs: Int = 300,
    val keyBorders: Boolean = true,
    val soundVolume: Int = 40,
    val symbolHints: Boolean = false,
    val layout: KeyLayout = KeyLayout.Qwerty,
    val pins: List<ToolbarItem> = DefaultPins,
    val cue: Boolean = false,
    val maxMinutes: Int = 6,
    val muteOthers: Boolean = false,
    val livePreview: Boolean = true,
    val clipboard: Boolean = true,
    val clipImages: Boolean = true,
    val clipMaxItems: Int = 200,
    val clipMaxAgeDays: Int = 30,
    val noiseSuppressor: Boolean = false,
    val autoGain: Boolean = false,
    val echoCanceler: Boolean = false,
    val inputGain: Int = 100,
    /** The GIF search asks a service on the internet, so it waits for the user's yes. */
    val gifs: Boolean = false,
    val voicePicture: VoicePicture = VoicePicture.Liquid,
) {
    fun togglePin(item: ToolbarItem) = copy(pins = if (item in pins) pins - item else pins + item)

    fun movePin(item: ToolbarItem, by: Int): KeyboardPrefs {
        val from = pins.indexOf(item)
        val to = from + by
        if (from < 0 || to !in pins.indices) return this
        return copy(pins = pins.toMutableList().apply { add(to, removeAt(from)) })
    }

    fun resized(by: Int) = copy(heightStep = (heightStep + by).coerceIn(0, HeightSteps - 1))

    internal fun write(editor: SharedPreferences.Editor): SharedPreferences.Editor = editor
        .putBoolean("kb.sound", sound)
        .putBoolean("haptics", haptics)
        .putString("kb.hapticStrength", hapticStrength.name)
        .putBoolean("kb.popups", popups)
        .putBoolean("kb.autoCap", autoCap)
        .putBoolean("kb.doubleSpace", doubleSpace)
        .putBoolean("kb.suggestions", suggestions)
        .putBoolean("kb.autoCorrect", autoCorrect)
        .putBoolean("kb.capsLock", capsLock)
        .putBoolean("kb.trackpad", trackpad)
        .putBoolean("kb.numberHints", numberHints)
        .putString("kb.theme", theme.name)
        .putString("kb.micMode", micMode.name)
        .putBoolean("kb.autoStart", autoStart)
        .putInt("kb.warmMinutes", warmMinutes)
        .putBoolean("kb.trailingSpace", trailingSpace)
        .putInt("kb.heightStep", heightStep)
        .putBoolean("kb.resizeHandle", resizeHandle)
        .putString("kb.oneHanded", oneHanded.name)
        .putBoolean("kb.numberRow", numberRow)
        .putInt("kb.longPressMs", longPressMs)
        .putBoolean("kb.keyBorders", keyBorders)
        .putInt("kb.soundVolume", soundVolume)
        .putBoolean("kb.symbolHints", symbolHints)
        .putString("kb.layout", layout.name)
        .putString("kb.pins", encodePins(pins))
        .putBoolean("kb.cue", cue)
        .putInt("kb.maxMinutes", maxMinutes)
        .putBoolean("kb.muteOthers", muteOthers)
        .putBoolean("kb.livePreview", livePreview)
        .putBoolean("kb.clipboard", clipboard)
        .putBoolean("kb.clipImages", clipImages)
        .putInt("kb.clipMaxItems", clipMaxItems)
        .putInt("kb.clipMaxAgeDays", clipMaxAgeDays)
        .putBoolean("kb.noiseSuppressor", noiseSuppressor)
        .putBoolean("kb.autoGain", autoGain)
        .putBoolean("kb.echoCanceler", echoCanceler)
        .putInt("kb.inputGain", inputGain)
        .putBoolean("kb.gifs", gifs)
        .putString("kb.voicePicture", voicePicture.name)

    companion object {
        const val HeightSteps = 5
        val WarmChoices = listOf(0, 1, 5, 15)
        val LongPressChoices = listOf(200, 250, 300, 400, 500, 650)
        val MaxMinuteChoices = listOf(3, 6, 10, 15)
        val VolumeChoices = listOf(10, 25, 40, 60, 80, 100)
        val ClipCountChoices = listOf(50, 100, 200, 500)
        val ClipAgeChoices = listOf(1, 7, 30, 90, 0)
        val GainChoices = listOf(50, 75, 100, 150, 200, 300)
        val DefaultPins = listOf(ToolbarItem.Clipboard, ToolbarItem.Undo, ToolbarItem.Redo, ToolbarItem.Presets, ToolbarItem.Language)

        fun encodePins(pins: List<ToolbarItem>) = pins.joinToString(",") { it.name }

        fun decodePins(text: String?): List<ToolbarItem> = if (text == null) DefaultPins else text.split(',')
            .mapNotNull { name -> ToolbarItem.entries.firstOrNull { it.name == name } }.distinct()

        internal fun read(preferences: SharedPreferences): KeyboardPrefs {
            val d = KeyboardPrefs()
            fun flag(key: String, default: Boolean) = preferences.getBoolean(key, default)
            fun pick(key: String, choices: List<Int>, default: Int) = preferences.getInt(key, default).takeIf { it in choices } ?: default
            return KeyboardPrefs(
                sound = flag("kb.sound", d.sound),
                haptics = flag("haptics", d.haptics),
                hapticStrength = enumOr(preferences.getString("kb.hapticStrength", null), d.hapticStrength),
                popups = flag("kb.popups", d.popups),
                autoCap = flag("kb.autoCap", d.autoCap),
                doubleSpace = flag("kb.doubleSpace", d.doubleSpace),
                suggestions = flag("kb.suggestions", d.suggestions),
                autoCorrect = flag("kb.autoCorrect", d.autoCorrect),
                capsLock = flag("kb.capsLock", d.capsLock),
                trackpad = flag("kb.trackpad", d.trackpad),
                numberHints = flag("kb.numberHints", d.numberHints),
                theme = enumOr(preferences.getString("kb.theme", null), d.theme),
                micMode = enumOr(preferences.getString("kb.micMode", null), d.micMode),
                autoStart = flag("kb.autoStart", d.autoStart),
                warmMinutes = preferences.getInt("kb.warmMinutes", d.warmMinutes).coerceIn(0, 60),
                trailingSpace = flag("kb.trailingSpace", d.trailingSpace),
                heightStep = preferences.getInt("kb.heightStep", d.heightStep).coerceIn(0, HeightSteps - 1),
                resizeHandle = flag("kb.resizeHandle", d.resizeHandle),
                oneHanded = enumOr(preferences.getString("kb.oneHanded", null), d.oneHanded),
                numberRow = flag("kb.numberRow", d.numberRow),
                longPressMs = preferences.getInt("kb.longPressMs", d.longPressMs).coerceIn(150, 1000),
                keyBorders = flag("kb.keyBorders", d.keyBorders),
                soundVolume = preferences.getInt("kb.soundVolume", d.soundVolume).coerceIn(0, 100),
                symbolHints = flag("kb.symbolHints", d.symbolHints),
                layout = enumOr(preferences.getString("kb.layout", null), d.layout),
                pins = decodePins(preferences.getString("kb.pins", null)),
                cue = flag("kb.cue", d.cue),
                maxMinutes = pick("kb.maxMinutes", MaxMinuteChoices, d.maxMinutes),
                muteOthers = flag("kb.muteOthers", d.muteOthers),
                livePreview = flag("kb.livePreview", d.livePreview),
                clipboard = flag("kb.clipboard", d.clipboard),
                clipImages = flag("kb.clipImages", d.clipImages),
                clipMaxItems = pick("kb.clipMaxItems", ClipCountChoices, d.clipMaxItems),
                clipMaxAgeDays = pick("kb.clipMaxAgeDays", ClipAgeChoices, d.clipMaxAgeDays),
                noiseSuppressor = flag("kb.noiseSuppressor", d.noiseSuppressor),
                autoGain = flag("kb.autoGain", d.autoGain),
                echoCanceler = flag("kb.echoCanceler", d.echoCanceler),
                inputGain = preferences.getInt("kb.inputGain", d.inputGain).coerceIn(25, 400),
                gifs = flag("kb.gifs", d.gifs),
                // "Row" was the picture that rose from the keys.
                voicePicture = enumOr(preferences.getString("kb.voicePicture", null).let { if (it == "Row") VoicePicture.Top.name else it }, d.voicePicture),
            )
        }

        private inline fun <reified T : Enum<T>> enumOr(name: String?, default: T): T =
            enumValues<T>().firstOrNull { it.name == name } ?: default
    }
}

interface KeyboardEditor {
    fun selectedText(): String
    /** Where the selection starts, or -1 when the app did not say. */
    fun selectionStart(): Int

    /** Only when [original] is still selected, and at [start]: the same words can stand in a text twice. */
    fun replaceSelection(original: String, start: Int, text: String): Boolean

    /** The selected text [original] gets new words part by part, with [placePart] for each one and [endParts] at the end. */
    fun beginParts(original: String)
    fun placePart(part: String, text: String): PartPlace

    /** Undo then brings back the whole text as it was. False when no part changed it. */
    fun endParts(): Boolean
    fun paste(text: String): Boolean
    suspend fun pasteImage(file: File, mime: String): Boolean
}

/** What the return key shows for the focused editor. [HushpenInputMethod] decides what it does. */
@Immutable
data class EnterKey(val description: String, val icon: Int, val action: Boolean = false) {
    companion object {
        val Return = EnterKey("Return", R.drawable.f7_return)

        fun of(info: EditorInfo?): EnterKey {
            if (info == null || info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0) return Return
            info.actionLabel?.toString()?.takeIf { it.isNotBlank() }?.let { return EnterKey(it, R.drawable.f7_return, action = true) }
            return when (info.imeOptions and EditorInfo.IME_MASK_ACTION) {
                EditorInfo.IME_ACTION_GO -> EnterKey("Go", R.drawable.f7_arrow_right, action = true)
                EditorInfo.IME_ACTION_SEARCH -> EnterKey("Search", R.drawable.f7_search, action = true)
                EditorInfo.IME_ACTION_SEND -> EnterKey("Send", R.drawable.f7_arrow_up, action = true)
                EditorInfo.IME_ACTION_NEXT -> EnterKey("Next", R.drawable.f7_chevron_right)
                EditorInfo.IME_ACTION_PREVIOUS -> EnterKey("Previous", R.drawable.f7_chevron_left)
                EditorInfo.IME_ACTION_DONE -> EnterKey("Done", R.drawable.f7_checkmark, action = true)
                else -> Return
            }
        }
    }
}

internal enum class KeyField { Text, Email, Url, Web, Numeric }

@Immutable
internal data class EditorTraits(val learns: Boolean = true, val opening: Opening = Opening(), val field: KeyField = KeyField.Text) {
    companion object {
        private val TextPasswords = setOf(
            InputType.TYPE_TEXT_VARIATION_PASSWORD, InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
        )

        /** A field for words. Some apps leave the class out, such as Google's Contacts for a name. */
        fun text(inputType: Int): Boolean = (inputType and InputType.TYPE_MASK_CLASS).let { it == InputType.TYPE_CLASS_TEXT || it == 0 }

        fun password(inputType: Int): Boolean {
            val variation = inputType and InputType.TYPE_MASK_VARIATION
            return if (text(inputType)) variation in TextPasswords
            else variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD && inputType and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_NUMBER
        }

        fun learns(inputType: Int, imeOptions: Int): Boolean =
            !password(inputType) && imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING == 0

        fun field(inputType: Int, options: Int): KeyField {
            if (!text(inputType)) return when (inputType and InputType.TYPE_MASK_CLASS) {
                InputType.TYPE_CLASS_NUMBER, InputType.TYPE_CLASS_PHONE, InputType.TYPE_CLASS_DATETIME -> KeyField.Numeric
                else -> KeyField.Text
            }
            return when (inputType and InputType.TYPE_MASK_VARIATION) {
                InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS -> KeyField.Email
                InputType.TYPE_TEXT_VARIATION_URI -> KeyField.Url
                InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT -> if (options and EditorInfo.IME_MASK_ACTION == EditorInfo.IME_ACTION_SEARCH) KeyField.Web else KeyField.Text
                else -> KeyField.Text
            }
        }

        fun of(info: EditorInfo, opening: Opening) =
            EditorTraits(learns(info.inputType, info.imeOptions), opening, field(info.inputType, info.imeOptions))

        fun tablet(smallestWidthDp: Int): Boolean = smallestWidthDp >= 600
    }
}

/** What the keys can change by themselves. */
internal interface KeyModel {
    fun update(change: (KeyboardPrefs) -> KeyboardPrefs)
    fun shiftTap()
    fun symbols()
    fun letters()
    fun toggle()
    fun finish()
    fun holdDown()
    fun holdUp()
}

/** Another keyboard the user has turned on, by the name Android shows for it. */
@Immutable
data class OtherKeyboard(val id: String, val name: String)

class KeyboardActions(
    val type: (String) -> Boolean,
    val space: () -> Unit,
    val backspace: () -> Unit,
    val deleteWord: () -> Unit,
    val enter: () -> Unit,
    val moveCursor: (Int) -> Unit,
    val otherKeyboards: () -> List<OtherKeyboard>,
    val switchTo: (OtherKeyboard) -> Unit,
    val showKeyboardPicker: () -> Unit,
    val undo: () -> Unit,
    /** Both leave the keyboard: every keyboard setting, and Hushpen itself for what only the app can fix. */
    val openSettings: () -> Unit,
    val openApp: () -> Unit,
    val hide: () -> Unit = {},
    val redo: () -> Unit = {},
    /** Leaves the keyboard too, for the app's Models page. */
    val openModels: () -> Unit = {},
    /** A tapped suggestion takes the place of the word at the cursor. */
    val pickWord: (String) -> Unit = {},
    val moveLines: (Int) -> Unit = {},
    /** Leaves the keyboard too, for the whole Settings page of the app. */
    val openAllSettings: () -> Unit = {},
) {
    /** The same keys, typing into a search field of the keyboard. The editor stays as it is. */
    fun into(field: () -> String, change: (String) -> Unit, done: () -> Unit) = KeyboardActions(
        type = { change(field() + it); true },
        space = { change(field() + " ") },
        backspace = { change(field().let { text -> text.dropLast(if (text.isNotEmpty() && text.last().isLowSurrogate()) 2 else 1) }) },
        deleteWord = { change(field().trimEnd().dropLastWhile { !it.isWhitespace() }) },
        enter = done,
        moveCursor = {},
        otherKeyboards = otherKeyboards,
        switchTo = switchTo,
        showKeyboardPicker = showKeyboardPicker,
        undo = {},
        openSettings = openSettings,
        openApp = openApp,
        hide = hide,
        openModels = openModels,
        openAllSettings = openAllSettings,
    )
}
