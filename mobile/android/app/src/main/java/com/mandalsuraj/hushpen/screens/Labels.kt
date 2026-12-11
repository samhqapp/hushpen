package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.HostUnloadRule
import com.mandalsuraj.hushpen.core.Model
import kotlin.math.roundToLong

enum class Screen(val title: String) {
    Home("Hushpen"),
    Models("Models"),
    History("History"),
    Settings("Settings"),
    Dictionary("Dictionary"),
    Storage("Storage"),
    Keyboard("Keyboard"),
    Online("Online models"),
    Remote("Remote devices"),
    Presets("Cleanup presets"),
    ReadAloud("Read aloud");

    val railLabel get() = if (this == Home) "Home" else title

    val parent get() = if (this in TopLevel) this else Settings

    val railIcon get() = when (this) {
        Home -> R.drawable.ms_mic
        Models -> R.drawable.ms_deployed_code
        History -> R.drawable.ms_replay
        else -> R.drawable.ms_settings
    }

    companion object {
        val TopLevel = listOf(Home, Models, History, Settings)
    }
}

internal fun ruleName(rule: HostUnloadRule): String = when (rule) {
    HostUnloadRule.KeepLoaded -> "Keep loaded"
    is HostUnloadRule.AfterIdle -> if (rule.minutes == 1u) "After 1 idle minute" else "After ${rule.minutes} idle minutes"
    HostUnloadRule.WhenMemoryLow -> "When memory is low"
    HostUnloadRule.WhileServerModeOpen -> "While Server mode is open"
}

internal fun ruleChoice(rule: HostUnloadRule): String = when (rule) {
    is HostUnloadRule.AfterIdle -> "After idle time"
    else -> ruleName(rule)
}

/** Rust identifies a paired desktop only by its public key, shown as lowercase hex. */
internal fun sizeLabel(bytes: ULong): String {
    val value = bytes.toDouble()
    return if (value >= 1e9) String.format("%.1f GB", value / 1e9) else "${(value / 1e6).roundToLong()} MB"
}

internal fun speechPurpose(model: Model): String = when {
    model.name.startsWith("Parakeet", ignoreCase = true) -> "English and 24 European languages"
    model.name.startsWith("Whisper", ignoreCase = true) -> "Other languages and slower phones"
    else -> "Speech to text"
}
