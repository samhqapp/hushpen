package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.ui.IosColors

/** Colors read from Apple's iOS 27 keyboard. Every key has the same fill, letters and functions alike. */
@Immutable
internal class KeyboardStyle(
    val dark: Boolean,
    val board: Color,
    /** The hairline along the top of the board. */
    val edge: Color,
    val key: Color,
    /** A letter under a finger. Its callout shows the letter bigger. */
    val keyPressed: Color,
    /** Space, delete, return, shift and 123 under a finger. */
    val functionPressed: Color,
    /** Every key while the space bar works as a trackpad. */
    val ghost: Color,
    val label: Color,
    val hint: Color,
    val action: Color,
    val onAction: Color,
    val error: Color,
    val icon: Color,
    val popup: Color,
    /** The chosen accent or menu row, on a popup. */
    val picked: Color,
    /** The chosen emoji category, on the board. */
    val tab: Color,
    val field: Color,
    /** The voice key and voice pill until the speech model is ready. */
    val waiting: Color,
    val onWaiting: Color,
    val shimmer: Color,
    /** Switches, segments and grouped rows inside the keyboard. */
    val controls: IosColors,
) {
    companion object {
        val Light = KeyboardStyle(
            dark = false,
            board = Color(0xFFE2E3E8),
            edge = Color.Transparent,
            key = Color(0xFFFFFFFF),
            keyPressed = Color(0xFFDDDDDD),
            functionPressed = Color(0xFFC4C5C9),
            ghost = Color(0xFFF1F2F6),
            label = Color(0xFF000000),
            hint = Color(0x993C3C43),
            action = Color(0xFF007AFF),
            onAction = Color(0xFFFFFFFF),
            error = Color(0xFFFF3B30),
            icon = Color(0xFF3C3C43),
            popup = Color(0xFFFFFFFF),
            picked = Color(0xFFE4E4E6),
            tab = Color(0xFFBDBFCA),
            field = Color(0xFFEFF0F5),
            waiting = Color(0xFFC4C5C9),
            onWaiting = Color(0xFF6C6C70),
            shimmer = Color(0xB3FFFFFF),
            controls = IosColors.Light.copy(page = Color(0xFFE2E3E8)),
        )
        val Dark = KeyboardStyle(
            dark = true,
            board = Color(0xFF222223),
            edge = Color(0xFF38383B),
            key = Color(0xFF464646),
            keyPressed = Color(0xFF696969),
            functionPressed = Color(0xFF838383),
            ghost = Color(0xFF38383A),
            label = Color(0xFFFFFFFF),
            hint = Color(0x99EBEBF5),
            action = Color(0xFF007AFF),
            onAction = Color(0xFFFFFFFF),
            error = Color(0xFFFF453A),
            icon = Color(0xFFD1D1D6),
            popup = Color(0xFF4A4A4B),
            picked = Color(0xFF6E6E71),
            tab = Color(0xFF464648),
            field = Color(0xFF3B3B3C),
            waiting = Color(0xFF38383A),
            onWaiting = Color(0xFF98989D),
            shimmer = Color(0x29FFFFFF),
            controls = IosColors.Dark.copy(
                page = Color(0xFF222223), item = Color(0xFF363638), fill = Color(0xFF48484B), separator = Color(0xFF4A4A4D),
                track = Color(0xFF4A4A4D), off = Color(0xFF636366), chosen = Color(0xFF7C7C81),
            ),
        )
    }
}

@Composable
internal fun Modifier.shimmer(on: Boolean, color: Color): Modifier {
    if (!on) return this
    val sweep = rememberInfiniteTransition(label = "shimmer")
    val progress = sweep.animateFloat(-.4f, 1.4f, infiniteRepeatable(tween(1100, easing = LinearEasing)), label = "sweep")
    return drawWithContent {
        drawContent()
        val center = size.width * progress.value
        val band = size.width * .35f + size.height
        drawRect(
            Brush.linearGradient(
                listOf(Color.Transparent, color, Color.Transparent),
                start = Offset(center - band, 0f),
                end = Offset(center + band, size.height),
            ),
        )
    }
}

/** A phone, a phone on its side, a tablet, and a tablet on its side. Apple has its own rows for each. */
internal enum class KeyScreen {
    Phone, Short, Tablet, Wide;

    companion object {
        fun of(tablet: Boolean, widthDp: Int, heightDp: Int) = when {
            tablet -> if (widthDp > heightDp) Wide else Tablet
            heightDp < 480 -> Short
            else -> Phone
        }
    }
}

/** Sizes read from Apple's keyboards: an iPhone 402 pt wide, and an iPad 834 pt wide in both directions. */
@Immutable
internal data class KeyMetrics(
    private val row: Int,
    /** The row height at which letters have Apple's iPhone size. */
    private val base: Float,
    val gap: Dp,
    val rowGap: Dp,
    val side: Dp,
    val barHeight: Dp,
    /** An iPad shows no bigger letter over a pressed key. */
    val callouts: Boolean = true,
) {
    val rowHeight get() = row.dp
    private val scale get() = row / base
    private val half get() = 1 + (scale - 1) / 2
    val letterSize get() = (25 * scale).sp
    val symbolSize get() = (22 * scale).sp
    val wordSize get() = (18 * half).sp
    val iconSize get() = (22.5f * half).dp
    val hintSize get() = (10 * half).sp

    fun areaHeight(rows: Int) = rowHeight * rows + BottomInset

    companion object {
        private val Phone = intArrayOf(46, 50, 54, 60, 66)
        private val Short = intArrayOf(36, 38, 40, 43, 46)
        private val Tablet = intArrayOf(54, 59, 64, 70, 76)
        private val Wide = intArrayOf(70, 78, 86, 93, 100)

        /** The middle step is Apple's own height. */
        fun of(step: Int, screen: KeyScreen = KeyScreen.Phone): KeyMetrics {
            val at = step.coerceIn(0, KeyboardPrefs.HeightSteps - 1)
            return when (screen) {
                KeyScreen.Phone -> KeyMetrics(Phone[at], 54f, 6.3.dp, 11.dp, 3.85.dp, (42 + at * 2).dp)
                KeyScreen.Short -> KeyMetrics(Short[at], 54f, 6.3.dp, 7.dp, 3.85.dp, 40.dp)
                KeyScreen.Tablet -> KeyMetrics(Tablet[at], 62f, 10.dp, 9.dp, 4.dp, 50.dp, callouts = false)
                KeyScreen.Wide -> KeyMetrics(Wide[at], 74f, 14.dp, 12.dp, 8.dp, 50.dp, callouts = false)
            }
        }

        val Radius = 9.dp
        val BottomInset = 2.dp
        val HandleHeight = 14.dp
        val TrackpadStep = 9.dp
        val ResizeStep = 22.dp
        val BoardRadius = 26.dp
        val Board = RoundedCornerShape(topStart = BoardRadius, topEnd = BoardRadius)

        /** Clear space over the board for the callouts of the top row. Touches there go to the app behind it. */
        val Headroom = 20.dp

        // The callout floats above its key. Accents use the same height, with a picked cell inside.
        val CalloutWidth = 58.dp
        val CalloutHeight = 67.dp
        val CalloutGap = 3.dp
        val CalloutRadius = 16.dp
        val CalloutSize = 36.sp
        val AccentCell = 37.5.dp
        val AccentPadding = 10.dp
        val AccentRadius = 21.dp
        val AccentPick = 11.dp
        val AccentSize = 23.sp

        // The menu over the emoji key.
        val MenuWidth = 228.dp
        val MenuRow = 50.dp
        val MenuPadding = 12.5.dp
        val MenuInset = 4.7.dp
        val MenuRadius = 30.dp

        /** Apple gives the keys 320 of 402 points. */
        const val OneHandedWidth = .796f

        /** From this width the quick settings sit beside the keys, so every change shows at once. */
        val SideBySide = 600.dp
        val SidePanel = 330.dp
    }
}
