package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The iOS keyboard colors. Approximations to tune against an iPhone screenshot. */
@Immutable
internal class KeyboardStyle(
    val board: Color,
    val key: Color,
    /** The space bar under a finger. Letter keys show the callout instead. */
    val keyPressed: Color,
    val function: Color,
    val functionPressed: Color,
    val shiftOn: Color,
    val onShiftOn: Color,
    val label: Color,
    val hint: Color,
    val shadow: Color,
    val action: Color,
    val actionPressed: Color,
    val onAction: Color,
    val error: Color,
    val icon: Color,
    val popup: Color,
    val micIdle: Color,
    val shimmer: Color,
) {
    companion object {
        val Light = KeyboardStyle(
            board = Color(0xFFD1D4DA),
            key = Color(0xFFFFFFFF),
            keyPressed = Color(0xFFABB1BB),
            function = Color(0xFFABB1BB),
            functionPressed = Color(0xFFFFFFFF),
            shiftOn = Color(0xFFFFFFFF),
            onShiftOn = Color(0xFF000000),
            label = Color(0xFF000000),
            hint = Color(0x993C3C43),
            shadow = Color(0xFF898A8D),
            action = Color(0xFF007AFF),
            actionPressed = Color(0xFF4DA2FF),
            onAction = Color(0xFFFFFFFF),
            error = Color(0xFFFF3B30),
            icon = Color(0xB3000000),
            popup = Color(0xFFFFFFFF),
            micIdle = Color(0xFF6C6C70),
            shimmer = Color(0xB3FFFFFF),
        )
        val Dark = KeyboardStyle(
            board = Color(0xFF2B2B2D),
            key = Color(0xFF6B6B6E),
            keyPressed = Color(0xFF464649),
            function = Color(0xFF464649),
            functionPressed = Color(0xFF6B6B6E),
            shiftOn = Color(0xFFD4D4D6),
            onShiftOn = Color(0xFF000000),
            label = Color(0xFFFFFFFF),
            hint = Color(0x99EBEBF5),
            shadow = Color(0x73000000),
            action = Color(0xFF0A84FF),
            actionPressed = Color(0xFF54A9FF),
            onAction = Color(0xFFFFFFFF),
            error = Color(0xFFFF453A),
            icon = Color(0xB3FFFFFF),
            popup = Color(0xFF7C7C80),
            micIdle = Color(0xFFAEAEB2),
            shimmer = Color(0x29FFFFFF),
        )
    }
}

internal fun micTint(state: KeyboardState, style: KeyboardStyle): Color = when {
    !state.canDictate -> style.micIdle.copy(alpha = .5f)
    state.voice == Voice.Ready -> style.action
    else -> style.micIdle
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

@Immutable
internal class KeyMetrics private constructor(step: Int) {
    val rowHeight = RowHeights[step].dp
    val barHeight = (46 + step * 2).dp
    val scale = RowHeights[step] / 54f
    val lowerSize = (24 * scale).sp
    val upperSize = (22 * scale).sp
    val symbolSize = (22 * scale).sp
    val wordSize = (16 * (1 + (scale - 1) / 2)).sp
    val hintSize = (10 * (1 + (scale - 1) / 2)).sp

    fun areaHeight(rows: Int) = rowHeight * rows + BottomInset

    companion object {
        private val RowHeights = intArrayOf(48, 54, 60, 66, 72)
        private val All = Array(RowHeights.size, ::KeyMetrics)
        fun of(step: Int) = All[step.coerceIn(0, All.lastIndex)]

        val Radius = 11.dp
        val Gap = 6.dp
        val RowGap = 8.dp
        val BottomInset = 2.dp
        val HandleHeight = 14.dp
        val TrackpadStep = 9.dp
        val ResizeStep = 22.dp
        val PopupSize = 36.sp
        val AlternateSize = 24.sp
        const val OneHandedWidth = .82f
    }
}
