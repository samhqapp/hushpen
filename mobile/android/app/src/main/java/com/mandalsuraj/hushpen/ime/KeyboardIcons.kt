package com.mandalsuraj.hushpen.ime

import com.mandalsuraj.hushpen.R

internal val ToolbarItem.label: String
    get() = when (this) {
        ToolbarItem.Clipboard -> "Clipboard"
        ToolbarItem.Undo -> "Undo"
        ToolbarItem.Redo -> "Redo"
        ToolbarItem.Presets -> "Cleanup Preset"
        ToolbarItem.Language -> "Language"
        ToolbarItem.PasteLast -> "Paste Last Dictation"
        ToolbarItem.ReadAloud -> "Read Aloud"
        ToolbarItem.Edit -> "Edit by Voice"
        ToolbarItem.KeyboardPicker -> "Switch Keyboard"
    }

/** The same name in one or two short words, for the tray in the quick settings. */
internal val ToolbarItem.short: String
    get() = when (this) {
        ToolbarItem.PasteLast -> "Paste Last"
        ToolbarItem.Edit -> "Edit"
        ToolbarItem.KeyboardPicker -> "Keyboards"
        else -> label
    }

internal val ToolbarItem.icon: Int
    get() = when (this) {
        ToolbarItem.Clipboard -> R.drawable.ms_content_paste
        ToolbarItem.Undo -> R.drawable.f7_arrow_uturn_left
        ToolbarItem.Redo -> R.drawable.f7_arrow_uturn_right
        ToolbarItem.Presets -> R.drawable.f7_text_badge_checkmark
        ToolbarItem.Language -> R.drawable.ms_translate
        ToolbarItem.PasteLast -> R.drawable.f7_text_insert
        ToolbarItem.ReadAloud -> R.drawable.f7_speaker_2
        ToolbarItem.Edit -> R.drawable.f7_pencil
        ToolbarItem.KeyboardPicker -> R.drawable.f7_keyboard
    }
