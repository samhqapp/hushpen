package com.mandalsuraj.hushpen.ime

import android.view.inputmethod.EditorInfo
import androidx.compose.runtime.Immutable
import com.mandalsuraj.hushpen.R

enum class KeyboardTheme { System, Light, Dark }
enum class HapticStrength { Light, Medium, Strong }
enum class MicMode { TapAndHold, TapOnly, HoldOnly }

/** Every keyboard option. The repository stores it; the view and the input method read it. */
@Immutable
data class KeyboardPrefs(
    val sound: Boolean = false,
    val haptics: Boolean = true,
    val hapticStrength: HapticStrength = HapticStrength.Medium,
    val popups: Boolean = true,
    val autoCap: Boolean = true,
    val doubleSpace: Boolean = true,
    val capsLock: Boolean = true,
    val trackpad: Boolean = true,
    val numberHints: Boolean = false,
    val theme: KeyboardTheme = KeyboardTheme.System,
    val micMode: MicMode = MicMode.TapAndHold,
    val autoStart: Boolean = false,
    val warmMinutes: Int = 5,
    val trailingSpace: Boolean = true,
) {
    companion object {
        val WarmChoices = listOf(0, 1, 5, 15)
    }
}

/** What the return key shows for the focused editor. [HushpenInputMethod] decides what it does. */
@Immutable
data class EnterKey(val description: String, val icon: Int, val label: String? = null, val action: Boolean = false) {
    companion object {
        val Return = EnterKey("Enter", R.drawable.ms_keyboard_return, "return")

        fun of(info: EditorInfo?): EnterKey {
            if (info == null || info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0) return Return
            info.actionLabel?.toString()?.takeIf { it.isNotBlank() }?.let { return EnterKey(it, R.drawable.ms_keyboard_return, it, action = true) }
            return when (info.imeOptions and EditorInfo.IME_MASK_ACTION) {
                EditorInfo.IME_ACTION_GO -> EnterKey("Go", R.drawable.ms_arrow_forward, "go", action = true)
                EditorInfo.IME_ACTION_SEARCH -> EnterKey("Search", R.drawable.ms_search, "search", action = true)
                EditorInfo.IME_ACTION_SEND -> EnterKey("Send", R.drawable.ms_send, "send", action = true)
                EditorInfo.IME_ACTION_NEXT -> EnterKey("Next", R.drawable.ms_keyboard_tab, "next")
                EditorInfo.IME_ACTION_PREVIOUS -> EnterKey("Previous", R.drawable.ms_keyboard_tab_rtl, "previous")
                EditorInfo.IME_ACTION_DONE -> EnterKey("Done", R.drawable.ms_check, "done", action = true)
                else -> Return
            }
        }
    }
}

class KeyboardActions(
    val type: (String) -> Unit,
    val space: () -> Unit,
    val backspace: () -> Unit,
    val deleteWord: () -> Unit,
    val enter: () -> Unit,
    val moveCursor: (Int) -> Unit,
    val switchKeyboard: () -> Unit,
    val showKeyboardPicker: () -> Unit,
    val undo: () -> Unit,
    val openApp: () -> Unit,
)
