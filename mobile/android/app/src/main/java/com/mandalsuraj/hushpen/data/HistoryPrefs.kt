package com.mandalsuraj.hushpen.data

import android.content.SharedPreferences
import androidx.compose.runtime.Immutable

/** How long dictations stay on the phone (0 is forever), and the typing speed that "time saved" is measured against. */
@Immutable
data class HistoryPrefs(val keepDays: Int = 0, val typingSpeed: Int = 40) {
    internal fun write(editor: SharedPreferences.Editor): SharedPreferences.Editor = editor
        .putInt("history.keepDays", keepDays)
        .putInt("history.typingSpeed", typingSpeed)

    companion object {
        val KeepChoices = listOf(0, 365, 90, 30)
        val SpeedChoices = (10..200 step 5).toList()

        internal fun read(preferences: SharedPreferences): HistoryPrefs {
            val defaults = HistoryPrefs()
            return HistoryPrefs(
                keepDays = preferences.getInt("history.keepDays", defaults.keepDays).takeIf { it in KeepChoices } ?: defaults.keepDays,
                typingSpeed = preferences.getInt("history.typingSpeed", defaults.typingSpeed).takeIf { it in SpeedChoices } ?: defaults.typingSpeed,
            )
        }
    }
}
