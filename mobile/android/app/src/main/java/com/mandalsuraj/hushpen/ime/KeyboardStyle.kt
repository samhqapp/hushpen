package com.mandalsuraj.hushpen.ime

import androidx.compose.runtime.Immutable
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
        )
    }
}

/** iOS key sizes. A row is one 43dp key plus the 11dp gap; a cell is a key plus the 6dp gap. */
internal object KeyMetrics {
    val Radius = 5.dp
    val Gap = 6.dp
    val RowGap = 11.dp
    val RowHeight = 54.dp
    val BottomInset = 2.dp
    val AreaHeight = RowHeight * 4 + BottomInset
    val BarHeight = 48.dp
    val TrackpadStep = 9.dp

    val LowerSize = 24.sp
    val UpperSize = 22.sp
    val SymbolSize = 22.sp
    val WordSize = 16.sp
    val HintSize = 10.sp
    val PopupSize = 36.sp
    val AlternateSize = 24.sp
}
