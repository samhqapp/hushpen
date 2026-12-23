package com.mandalsuraj.hushpen.ime

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.R

internal object KeyIcons {
    val Edit by lazy { icon("M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z") }
    val Speaker by lazy { icon("M3 9v6h4l5 5V4L7 9H3zM16.5 12c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z") }
    val Tune by lazy { icon("M3 17v2h6v-2H3zM3 5v2h10V5H3zm10 16v-2h8v-2h-8v-2h-2v6h2zM7 9v2H3v2h4v2h2V9H7zm14 4v-2H11v2h10zm-6-4h2V7h4V5h-4V3h-2v6z") }
    val Stop by lazy { icon("M6 6h12v12H6z") }
    val Insert by lazy { icon("M5 20h14v-2H5v2zM19 9h-4V3H9v6H5l7 7 7-7z") }
    val Minus by lazy { icon("M5 11h14v2H5z") }
    val Plus by lazy { icon("M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z") }

    private fun icon(path: String) = ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
        .addPath(addPathNodes(path), fill = SolidColor(Color.Black))
        .build()
}

internal val ToolbarItem.label: String
    get() = when (this) {
        ToolbarItem.Clipboard -> "Clipboard"
        ToolbarItem.PasteLast -> "Paste last dictation"
        ToolbarItem.Presets -> "Cleanup presets"
        ToolbarItem.Language -> "Language"
        ToolbarItem.Undo -> "Undo"
        ToolbarItem.ReadAloud -> "Read aloud"
        ToolbarItem.Edit -> "Edit by voice"
        ToolbarItem.QuickSettings -> "Quick settings"
        ToolbarItem.KeyboardPicker -> "Switch keyboard"
        ToolbarItem.Emoji -> "Emoji"
        ToolbarItem.KeyboardSettings -> "Keyboard settings"
    }

@Composable
internal fun ToolbarItem.painter(): Painter = when (this) {
    ToolbarItem.Clipboard -> painterResource(R.drawable.ms_content_paste)
    ToolbarItem.PasteLast -> rememberVectorPainter(KeyIcons.Insert)
    ToolbarItem.Presets -> painterResource(R.drawable.ms_auto_awesome)
    ToolbarItem.Language -> painterResource(R.drawable.ms_language)
    ToolbarItem.Undo -> painterResource(R.drawable.ms_undo)
    ToolbarItem.ReadAloud -> rememberVectorPainter(KeyIcons.Speaker)
    ToolbarItem.Edit -> rememberVectorPainter(KeyIcons.Edit)
    ToolbarItem.QuickSettings -> rememberVectorPainter(KeyIcons.Tune)
    ToolbarItem.KeyboardPicker -> painterResource(R.drawable.ms_keyboard)
    ToolbarItem.Emoji -> painterResource(R.drawable.ms_mood)
    ToolbarItem.KeyboardSettings -> painterResource(R.drawable.ms_settings)
}
