package com.mandalsuraj.hushpen

import android.content.SharedPreferences
import androidx.compose.runtime.Immutable

@Immutable
data class DictationPrefs(
    val language: String = AUTO,
    val recentLanguages: List<String> = emptyList(),
    val rules: Boolean = true,
    val spokenPunctuation: Boolean = true,
    val profile: String = "general",
    val threads: Int = 0,
) {
    fun withLanguage(code: String) = copy(
        language = code,
        recentLanguages = if (code == AUTO) recentLanguages else (listOf(code) + (recentLanguages - code)).take(5),
    )

    internal fun write(editor: SharedPreferences.Editor): SharedPreferences.Editor = editor
        .putString("dictation.language", language)
        .putString("dictation.recentLanguages", recentLanguages.joinToString(","))
        .putBoolean("dictation.rules", rules)
        .putBoolean("dictation.spokenPunctuation", spokenPunctuation)
        .putString("dictation.profile", profile)
        .putInt("dictation.threads", threads)

    companion object {
        const val AUTO = "auto"
        val Profiles = listOf("general", "message", "email", "notes")
        val ThreadChoices = listOf(0, 2, 4, 6)

        internal fun read(preferences: SharedPreferences): DictationPrefs {
            val defaults = DictationPrefs()
            return DictationPrefs(
                language = preferences.getString("dictation.language", null)?.takeIf { it.isNotBlank() } ?: defaults.language,
                recentLanguages = preferences.getString("dictation.recentLanguages", "").orEmpty().split(',').filter { it.isNotBlank() }.take(5),
                rules = preferences.getBoolean("dictation.rules", defaults.rules),
                spokenPunctuation = preferences.getBoolean("dictation.spokenPunctuation", defaults.spokenPunctuation),
                profile = preferences.getString("dictation.profile", null)?.takeIf { it.isNotBlank() } ?: defaults.profile,
                threads = preferences.getInt("dictation.threads", defaults.threads).takeIf { it in ThreadChoices } ?: defaults.threads,
            )
        }
    }
}
