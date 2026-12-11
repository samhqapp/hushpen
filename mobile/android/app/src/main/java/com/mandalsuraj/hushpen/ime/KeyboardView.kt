package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.readable
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.roundToInt

/** An iOS-style keyboard with the Hushpen voice bar in the row above the keys. */
@Composable
fun HushpenKeyboard(model: KeyboardViewModel, enterKey: EnterKey, actions: KeyboardActions) {
    val state by model.state.collectAsState()
    val prefs by model.prefs.collectAsState()
    val systemDark = isSystemInDarkTheme()
    val dark = when (prefs.theme) {
        KeyboardTheme.System -> systemDark
        KeyboardTheme.Light -> false
        KeyboardTheme.Dark -> true
    }
    val style = if (dark) KeyboardStyle.Dark else KeyboardStyle.Light
    val view = LocalView.current
    val feedback = remember(view) { KeyFeedback(view) }
    val scope = rememberCoroutineScope()
    val board = remember(style, feedback, actions, scope) { Board(style, feedback, actions, scope) }
    SideEffect {
        feedback.prefs = prefs
        board.prefs = prefs
    }
    LaunchedEffect(state.phase) {
        when (state.phase) {
            "done" -> feedback.confirm()
            "failed" -> feedback.reject()
        }
    }

    Box(
        Modifier
            .fillMaxWidth()
            .background(style.board)
            .navigationBarsPadding()
            .onSizeChanged { board.width = it.width },
    ) {
        Column(Modifier.fillMaxWidth()) {
            Toolbar(state, prefs.micMode, model, board)
            KeyArea(board, model, state.shift, state.capsLock, state.symbols, prefs.numberHints, enterKey)
        }
        PopupLayer(board)
    }
}

private const val LONG_PRESS_MS = 400L
private const val HOLD_ONLY_MS = 150L
private const val DELETE_REPEAT_MS = 100L
private const val DELETE_WORD_MS = 180L
private const val DELETE_WORD_AFTER = 20
private const val SPACE = " "
private val FlowPhases = setOf("listening", "transcribing", "cleaning", "inserting", "cancelled")
private val FlowFill = Color(0xFF1F1F1F)
private val FlowEdge = Color(0xFF353535)
private val FlowButton = Color.White.copy(alpha = .14f)
private val FlowLabel = Color.White.copy(alpha = .85f)
private val PopupShape = RoundedCornerShape(8.dp)
private val ChoiceShape = RoundedCornerShape(KeyMetrics.Radius)

/** One key's place on screen and the text it will type when its finger lifts. */
private class KeyTouch {
    var cell = Rect.Zero
    var key = Rect.Zero
    var pending: String? = null
}

/** The callout over a pressed key, or the row of alternates when [items] is set. */
@Immutable
private class KeyPopup(
    val owner: KeyTouch,
    val anchor: Rect,
    val label: String,
    val items: List<String>? = null,
    val selected: Int = 0,
    val left: Float = 0f,
    val cell: Float = 0f,
)

/** What every key shares. Only the popup layer and the key labels read its state. */
@Stable
private class Board(
    val style: KeyboardStyle,
    val feedback: KeyFeedback,
    val actions: KeyboardActions,
    private val scope: CoroutineScope,
) {
    var prefs = KeyboardPrefs()
    var width = 0
    var popup by mutableStateOf<KeyPopup?>(null)
    val labelAlpha = Animatable(1f)
    private var open: KeyTouch? = null

    /** A new key went down: the key still held types first, so fast rolls keep their order. */
    fun begin(touch: KeyTouch, text: String) {
        flush()
        touch.pending = text
        open = touch
    }

    fun flush() {
        val touch = open ?: return
        open = null
        commit(touch)
    }

    fun commit(touch: KeyTouch) {
        val text = touch.pending ?: return
        touch.pending = null
        if (text == SPACE) actions.space() else actions.type(text)
    }

    /** Ends a key's gesture without typing, as when the gesture is cancelled. */
    fun release(touch: KeyTouch) {
        touch.pending = null
        if (open === touch) open = null
        if (popup?.owner === touch) popup = null
    }

    fun hideLabels(hidden: Boolean) {
        scope.launch { labelAlpha.animateTo(if (hidden) 0f else 1f, tween(120)) }
    }
}

@Composable
private fun KeyArea(
    board: Board,
    model: KeyboardViewModel,
    shift: Boolean,
    capsLock: Boolean,
    symbols: Boolean,
    numberHints: Boolean,
    enterKey: EnterKey,
) {
    val style = board.style
    var more by remember { mutableStateOf(false) }
    LaunchedEffect(symbols) { if (!symbols) more = false }
    Column(
        Modifier
            .fillMaxWidth()
            .height(KeyMetrics.AreaHeight)
            .padding(bottom = KeyMetrics.BottomInset),
    ) {
        if (!symbols) {
            val upper = shift || capsLock
            val page = if (upper) KeyboardLayout.Upper else KeyboardLayout.Lower
            val size = if (upper) KeyMetrics.UpperSize else KeyMetrics.LowerSize
            KeyRow {
                page[0].forEachIndexed { index, key ->
                    CharKey(board, key, size, hint = if (numberHints) KeyboardLayout.Digits[index] else null)
                }
            }
            KeyRow {
                Spacer(Modifier.weight(.5f))
                page[1].forEach { CharKey(board, it, size) }
                Spacer(Modifier.weight(.5f))
            }
            KeyRow {
                TapKey(
                    board,
                    "Shift",
                    weight = 1.5f,
                    state = if (capsLock) "Caps lock" else if (shift) "On" else "Off",
                    fill = if (upper) style.shiftOn else style.function,
                    onTap = { model.shiftTap() },
                ) {
                    val icon = when {
                        capsLock -> R.drawable.ms_shift_lock
                        shift -> R.drawable.ms_shift_fill
                        else -> R.drawable.ms_shift
                    }
                    KeyIcon(icon, if (upper) style.onShiftOn else style.label)
                }
                page[2].forEach { CharKey(board, it, size) }
                BackspaceKey(board)
            }
        } else {
            val page = if (more) KeyboardLayout.More else KeyboardLayout.Numbers
            KeyRow { page[0].forEach { CharKey(board, it, KeyMetrics.SymbolSize) } }
            KeyRow { page[1].forEach { CharKey(board, it, KeyMetrics.SymbolSize) } }
            KeyRow {
                TapKey(board, if (more) "Symbols" else "More symbols", weight = 1.5f, onTap = { more = !more }) {
                    KeyLabel(if (more) "123" else "#+=", style.label, KeyMetrics.WordSize)
                }
                page[2].forEach { CharKey(board, it, KeyMetrics.SymbolSize, weight = 1.4f) }
                BackspaceKey(board)
            }
        }
        KeyRow {
            TapKey(board, if (symbols) "Letters" else "Symbols", weight = 1.25f, onTap = { model.symbols() }) {
                KeyLabel(if (symbols) "ABC" else "123", style.label, KeyMetrics.WordSize)
            }
            GlobeKey(board)
            SpaceKey(board)
            ReturnKey(board, enterKey)
        }
    }
}

@Composable
private fun ColumnScope.KeyRow(content: @Composable RowScope.() -> Unit) {
    Row(Modifier.weight(1f).fillMaxWidth(), content = content)
}

@Composable
private fun KeyLabel(text: String, color: Color, size: TextUnit, modifier: Modifier = Modifier) {
    Text(
        text,
        modifier,
        color = color,
        fontSize = size,
        lineHeight = size,
        fontWeight = FontWeight.Normal,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Clip,
    )
}

@Composable
private fun KeyIcon(icon: Int, tint: Color) {
    Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(24.dp))
}

/**
 * One key. Its touch area fills the cell, so the gaps between keys still type, and its pressed
 * state is read only while drawing, so a press recomposes nothing.
 */
@Composable
private fun RowScope.KeyCell(
    board: Board,
    description: String,
    fill: Color,
    pressedFill: Color,
    weight: Float = 1f,
    state: String? = null,
    onHold: (() -> Unit)? = null,
    onTap: () -> Unit,
    track: suspend AwaitPointerEventScope.(KeyTouch, PointerId) -> Unit,
    content: @Composable BoxScope.() -> Unit,
) {
    val touch = remember { KeyTouch() }
    var pressed by remember { mutableStateOf(false) }
    val tap by rememberUpdatedState(onTap)
    val hold by rememberUpdatedState(onHold)
    val tracker by rememberUpdatedState(track)
    val shadow = board.style.shadow
    val canHold = onHold != null
    Box(
        Modifier
            .weight(weight)
            .fillMaxHeight()
            .onGloballyPositioned { touch.cell = it.boundsInRoot() }
            // The IME window needs explicit semantics: a plain clickable never got the click.
            .clearAndSetSemantics {
                contentDescription = description
                role = Role.Button
                if (state != null) stateDescription = state
                onClick {
                    board.flush()
                    tap()
                    true
                }
                if (canHold) {
                    onLongClick {
                        hold?.invoke()
                        true
                    }
                }
            }
            .pointerInput(board) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    pressed = true
                    val run = tracker
                    try {
                        run(touch, down.id)
                    } finally {
                        pressed = false
                        board.release(touch)
                    }
                }
            }
            .padding(horizontal = KeyMetrics.Gap / 2, vertical = KeyMetrics.RowGap / 2),
    ) {
        Box(
            Modifier
                .fillMaxSize()
                .onGloballyPositioned { touch.key = it.boundsInRoot() }
                .drawBehind {
                    val radius = CornerRadius(KeyMetrics.Radius.toPx())
                    drawRoundRect(shadow, topLeft = Offset(0f, 1.dp.toPx()), size = size, cornerRadius = radius)
                    drawRoundRect(if (pressed) pressedFill else fill, size = size, cornerRadius = radius)
                }
                // The space bar trackpad hides every label; a layer does that without recomposing.
                .graphicsLayer { alpha = board.labelAlpha.value },
            contentAlignment = Alignment.Center,
            content = content,
        )
    }
}

@Composable
private fun RowScope.CharKey(board: Board, text: String, size: TextUnit, hint: String? = null, weight: Float = 1f) {
    val style = board.style
    val alternates = remember(text, hint) { KeyboardLayout.alternates(text, hint) }
    KeyCell(
        board,
        text,
        style.key,
        style.key,
        weight = weight,
        onTap = {
            board.feedback.key()
            board.actions.type(text)
        },
        track = { touch, id -> trackChar(board, touch, id, text, alternates) },
    ) {
        KeyLabel(text, style.label, size)
        if (hint != null) {
            KeyLabel(hint, style.hint, KeyMetrics.HintSize, Modifier.align(Alignment.TopEnd).padding(top = 2.dp, end = 3.dp))
        }
    }
}

/** A function key that acts the moment it is touched, as shift and 123 do on iOS. */
@Composable
private fun RowScope.TapKey(
    board: Board,
    description: String,
    weight: Float,
    onTap: () -> Unit,
    state: String? = null,
    fill: Color = board.style.function,
    content: @Composable BoxScope.() -> Unit,
) {
    KeyCell(
        board,
        description,
        fill,
        board.style.functionPressed,
        weight = weight,
        state = state,
        onTap = onTap,
        track = { _, id ->
            board.flush()
            board.feedback.key()
            onTap()
            awaitRelease(id)
        },
        content = content,
    )
}

@Composable
private fun RowScope.BackspaceKey(board: Board) {
    val style = board.style
    KeyCell(
        board,
        "Backspace",
        style.function,
        style.functionPressed,
        weight = 1.5f,
        onTap = {
            board.feedback.delete()
            board.actions.backspace()
        },
        track = { _, id -> trackBackspace(board, id) },
    ) { KeyIcon(R.drawable.ms_backspace, style.label) }
}

@Composable
private fun RowScope.GlobeKey(board: Board) {
    val style = board.style
    KeyCell(
        board,
        "Next keyboard",
        style.function,
        style.functionPressed,
        weight = 1.25f,
        onHold = { board.actions.showKeyboardPicker() },
        onTap = { board.actions.switchKeyboard() },
        track = { _, id ->
            board.flush()
            board.feedback.key()
            if (withTimeoutOrNull(LONG_PRESS_MS) { awaitRelease(id) } != null) {
                board.actions.switchKeyboard()
            } else {
                board.feedback.longPress()
                board.actions.showKeyboardPicker()
                awaitRelease(id)
            }
        },
    ) { KeyIcon(R.drawable.ms_language, style.label) }
}

@Composable
private fun RowScope.SpaceKey(board: Board) {
    val style = board.style
    KeyCell(
        board,
        "Space",
        style.key,
        style.keyPressed,
        weight = 5f,
        onTap = {
            board.feedback.space()
            board.actions.space()
        },
        track = { touch, id -> trackSpace(board, touch, id) },
    ) { KeyLabel("space", style.label, KeyMetrics.WordSize) }
}

@Composable
private fun RowScope.ReturnKey(board: Board, enterKey: EnterKey) {
    val style = board.style
    val tint = if (enterKey.action) style.onAction else style.label
    KeyCell(
        board,
        enterKey.description,
        if (enterKey.action) style.action else style.function,
        if (enterKey.action) style.actionPressed else style.functionPressed,
        weight = 2.5f,
        onTap = {
            board.feedback.enter()
            board.actions.enter()
        },
        track = { _, id ->
            board.flush()
            board.feedback.enter()
            awaitRelease(id)
            board.actions.enter()
        },
    ) {
        val label = enterKey.label
        if (label != null) KeyLabel(label, tint, KeyMetrics.WordSize) else KeyIcon(enterKey.icon, tint)
    }
}

/** Waits until this pointer lifts, wherever it moved, so a sloppy tap still counts. */
private suspend fun AwaitPointerEventScope.awaitRelease(id: PointerId) {
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return
        change.consume()
        if (!change.pressed) return
    }
}

private suspend fun AwaitPointerEventScope.trackChar(board: Board, touch: KeyTouch, id: PointerId, text: String, alternates: List<String>) {
    board.begin(touch, text)
    board.feedback.key()
    if (board.prefs.popups) board.popup = KeyPopup(touch, touch.key, text)
    if (withTimeoutOrNull(LONG_PRESS_MS) { awaitRelease(id) } == null) {
        // A null pending text means another key went down and this one already typed.
        if (touch.pending != null && alternates.isNotEmpty()) chooseAlternate(board, touch, id, alternates) else awaitRelease(id)
    }
    board.commit(touch)
}

/** Shows the alternates over the key and follows the finger; the caller types the choice. */
private suspend fun AwaitPointerEventScope.chooseAlternate(board: Board, touch: KeyTouch, id: PointerId, alternates: List<String>) {
    board.feedback.longPress()
    val key = touch.key
    val cell = key.width + KeyMetrics.Gap.toPx()
    val rowWidth = cell * alternates.size
    // The first choice sits over the key, so the row grows toward the middle of the board.
    val growLeft = key.center.x > board.width / 2f
    val items = if (growLeft) alternates.asReversed() else alternates
    val start = if (growLeft) key.center.x + cell / 2 - rowWidth else key.center.x - cell / 2
    val left = start.coerceIn(0f, (board.width - rowWidth).coerceAtLeast(0f))
    var selected = ((key.center.x - left) / cell).toInt().coerceIn(0, items.lastIndex)
    touch.pending = items[selected]
    board.popup = KeyPopup(touch, key, items[selected], items, selected, left, cell)
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return
        change.consume()
        if (!change.pressed) return
        if (touch.pending == null) continue
        val index = ((touch.cell.left + change.position.x - left) / cell).toInt().coerceIn(0, items.lastIndex)
        if (index != selected) {
            selected = index
            touch.pending = items[index]
            board.popup = KeyPopup(touch, key, items[index], items, index, left, cell)
        }
    }
}

private suspend fun AwaitPointerEventScope.trackSpace(board: Board, touch: KeyTouch, id: PointerId) {
    board.begin(touch, SPACE)
    board.feedback.space()
    if (withTimeoutOrNull(LONG_PRESS_MS) { awaitRelease(id) } == null) {
        if (touch.pending != null && board.prefs.trackpad) {
            touch.pending = null
            trackCursor(board, id)
        } else {
            awaitRelease(id)
        }
    }
    board.commit(touch)
}

/** The space bar as a trackpad: each step of sideways travel moves the cursor one character. */
private suspend fun AwaitPointerEventScope.trackCursor(board: Board, id: PointerId) {
    board.feedback.longPress()
    board.hideLabels(true)
    try {
        val step = KeyMetrics.TrackpadStep.toPx()
        var anchor = Float.NaN
        while (true) {
            val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return
            change.consume()
            if (!change.pressed) return
            val x = change.position.x
            if (anchor.isNaN()) {
                anchor = x
                continue
            }
            val steps = ((x - anchor) / step).toInt()
            if (steps != 0) {
                anchor += steps * step
                val direction = if (steps > 0) 1 else -1
                repeat(abs(steps)) { board.actions.moveCursor(direction) }
                board.feedback.trackpad()
            }
        }
    } finally {
        board.hideLabels(false)
    }
}

/** One delete on touch, then repeats, then whole words once the hold has run long. */
private suspend fun AwaitPointerEventScope.trackBackspace(board: Board, id: PointerId) {
    board.flush()
    board.feedback.delete()
    board.actions.backspace()
    if (withTimeoutOrNull(LONG_PRESS_MS) { awaitRelease(id) } != null) return
    var repeats = 0
    while (true) {
        val words = repeats >= DELETE_WORD_AFTER
        if (words) board.actions.deleteWord() else board.actions.backspace()
        board.feedback.delete()
        repeats++
        if (withTimeoutOrNull(if (words) DELETE_WORD_MS else DELETE_REPEAT_MS) { awaitRelease(id) } != null) return
    }
}

@Composable
private fun PopupLayer(board: Board) {
    val popup = board.popup ?: return
    val style = board.style
    val density = LocalDensity.current
    val items = popup.items
    if (items == null) {
        val height = 58.dp
        val (x, y, width) = with(density) {
            val w = popup.anchor.width + 16.dp.toPx()
            val left = (popup.anchor.center.x - w / 2).coerceIn(0f, (board.width - w).coerceAtLeast(0f))
            val top = (popup.anchor.top - height.toPx() - 2.dp.toPx()).coerceAtLeast(0f)
            Triple(left.roundToInt(), top.roundToInt(), w.toDp())
        }
        Box(
            Modifier
                .offset { IntOffset(x, y) }
                .size(width, height)
                .shadow(3.dp, PopupShape)
                .background(style.popup, PopupShape)
                .clearAndSetSemantics {},
            contentAlignment = Alignment.Center,
        ) { KeyLabel(popup.label, style.label, KeyMetrics.PopupSize) }
    } else {
        val height = 54.dp
        val (y, cell) = with(density) {
            (popup.anchor.top - height.toPx() - 4.dp.toPx()).coerceAtLeast(0f).roundToInt() to popup.cell.toDp()
        }
        val x = popup.left.roundToInt()
        Row(
            Modifier
                .offset { IntOffset(x, y) }
                .height(height)
                .shadow(3.dp, PopupShape)
                .background(style.popup, PopupShape)
                .clearAndSetSemantics {},
        ) {
            items.forEachIndexed { index, item ->
                val chosen = index == popup.selected
                Box(
                    Modifier
                        .width(cell)
                        .fillMaxHeight()
                        .padding(3.dp)
                        .background(if (chosen) style.action else Color.Transparent, ChoiceShape),
                    contentAlignment = Alignment.Center,
                ) { KeyLabel(item, if (chosen) style.onAction else style.label, KeyMetrics.AlternateSize) }
            }
        }
    }
}

@Composable
private fun Toolbar(state: KeyboardState, micMode: MicMode, model: KeyboardViewModel, board: Board) {
    val flow = state.phase in FlowPhases
    Row(
        Modifier
            .fillMaxWidth()
            .height(KeyMetrics.BarHeight)
            .padding(horizontal = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (flow) {
            Spacer(Modifier.size(44.dp, 40.dp))
        } else {
            ToolbarButton(board, R.drawable.ms_settings, "Hushpen settings", onClick = board.actions.openApp)
        }
        VoiceSlot(Modifier.weight(1f), state, micMode, model, board)
        if (flow) {
            Spacer(Modifier.size(44.dp, 40.dp))
        } else {
            ToolbarButton(board, R.drawable.ms_undo, "Undo", enabled = state.canUndo, tonal = state.canUndo, onClick = board.actions.undo)
        }
    }
}

@Composable
private fun ToolbarButton(board: Board, icon: Int, description: String, onClick: () -> Unit, enabled: Boolean = true, tonal: Boolean = false) {
    val style = board.style
    Box(
        Modifier
            .size(44.dp, 40.dp)
            .actionSemantics(description, enabled, onClick)
            .clip(CircleShape)
            .background(if (tonal) style.function else Color.Transparent)
            .clickable(enabled = enabled, role = Role.Button) {
                board.feedback.key()
                onClick()
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painterResource(icon),
            contentDescription = null,
            tint = if (tonal) style.label else style.icon,
            modifier = Modifier.size(22.dp).alpha(if (enabled) 1f else .36f),
        )
    }
}

/**
 * The voice bar, and the flow bar that replaces it while a dictation runs. Its gesture lives on
 * this slot, which stays put while the content swaps, so a hold keeps going under the finger.
 */
@Composable
private fun VoiceSlot(modifier: Modifier, state: KeyboardState, micMode: MicMode, model: KeyboardViewModel, board: Board) {
    val canStart by rememberUpdatedState(state.phase !in FlowPhases || state.phase == "cancelled")
    val mode by rememberUpdatedState(micMode)
    var pressed by remember { mutableStateOf(false) }
    Box(
        modifier
            .fillMaxHeight()
            .semantics {
                contentDescription = "Mic"
                text = AnnotatedString("Dictation: ${state.phase}")
                stateDescription = phaseName(state.phase)
                liveRegion = LiveRegionMode.Polite
                role = Role.Button
                onClick(label = if (state.phase == "listening") "Finish" else "Talk") {
                    model.toggle()
                    true
                }
            }
            .pointerInput(model, board) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    if (!canStart) return@awaitEachGesture
                    down.consume()
                    pressed = true
                    board.flush()
                    board.feedback.key()
                    try {
                        when (mode) {
                            MicMode.TapOnly -> {
                                awaitRelease(down.id)
                                model.toggle()
                            }
                            // A short wait tells a hold from a brush, and keeps the first word.
                            MicMode.HoldOnly -> {
                                if (withTimeoutOrNull(HOLD_ONLY_MS) { awaitRelease(down.id) } == null) holdToTalk(board, model, down.id)
                            }
                            MicMode.TapAndHold -> {
                                if (withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) { awaitRelease(down.id) } != null) {
                                    model.toggle()
                                } else {
                                    holdToTalk(board, model, down.id)
                                }
                            }
                        }
                    } finally {
                        pressed = false
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        when (state.phase) {
            "listening" -> FlowPill {
                PillButton("Cancel", R.drawable.ms_close, FlowButton, FlowLabel) {
                    board.feedback.key()
                    model.cancel()
                }
                Spacer(Modifier.width(7.dp))
                Wave(ripple = false)
                Spacer(Modifier.width(7.dp))
                PillButton("Finish", R.drawable.ms_check, Color.White, FlowFill) {
                    board.feedback.key()
                    model.toggle()
                }
            }
            "transcribing", "cleaning", "inserting" -> FlowPill(Modifier.padding(horizontal = 26.dp)) { Wave(ripple = true) }
            "cancelled" -> FlowPill {
                Box(Modifier.size(40.dp), contentAlignment = Alignment.Center) {
                    Box(Modifier.size(30.dp).background(FlowButton, CircleShape), contentAlignment = Alignment.Center) {
                        Icon(painterResource(R.drawable.ms_close), contentDescription = null, tint = Color.White.copy(alpha = .5f), modifier = Modifier.size(16.dp))
                    }
                }
                Spacer(Modifier.width(4.dp))
                Text("Cancelled", color = FlowLabel, fontSize = 14.sp, fontWeight = FontWeight.Medium)
                Spacer(Modifier.width(8.dp))
                PillButton("Recover", R.drawable.ms_replay, FlowButton, FlowLabel) {
                    board.feedback.key()
                    model.recover()
                }
            }
            else -> VoiceBar(state, micMode, board.style, pressed)
        }
    }
}

private suspend fun AwaitPointerEventScope.holdToTalk(board: Board, model: KeyboardViewModel, id: PointerId) {
    board.feedback.longPress()
    model.holdDown()
    try {
        awaitRelease(id)
    } finally {
        model.holdUp()
    }
}

private fun phaseName(phase: String) = when (phase) {
    "listening" -> "Listening"
    "transcribing" -> "Transcribing"
    "cleaning" -> "Cleaning up"
    "inserting" -> "Inserting"
    "done" -> "Inserted"
    "cancelled" -> "Cancelled"
    "failed" -> "Failed"
    else -> "Ready"
}

/** Rust sends error codes; the bar shows a short sentence. A countdown is stale once listening ends. */
private fun barNotice(raw: String): String? = when {
    raw.isBlank() || raw.endsWith("seconds left.") -> null
    raw == "ENGINE_NO_SPEECH" -> "No speech heard"
    raw == "ENGINE_NO_MODEL" -> "Download a speech model in Hushpen"
    raw.startsWith("MIC_") || raw.startsWith("CAPTURE_") -> "The microphone stopped"
    raw.startsWith("INSERT_") -> "The text could not be inserted"
    raw.matches(Regex("[A-Z_]+")) -> "Dictation failed"
    else -> readable(raw).removeSuffix(".")
}

@Composable
private fun VoiceBar(state: KeyboardState, micMode: MicMode, style: KeyboardStyle, pressed: Boolean) {
    val notice = barNotice(state.notice)
    val (icon, tint, label) = when {
        state.phase == "done" -> Triple(R.drawable.ms_check, style.action, "Inserted")
        notice != null -> Triple(R.drawable.ms_error, style.error, notice)
        state.phase == "failed" -> Triple(R.drawable.ms_error, style.error, "Dictation failed")
        !state.canDictate -> Triple(R.drawable.ms_mic_fill, style.label.copy(alpha = .5f), "Dictation is off in password fields")
        else -> Triple(
            R.drawable.ms_mic_fill,
            style.action,
            when (micMode) {
                MicMode.TapAndHold -> "Tap or hold to talk"
                MicMode.TapOnly -> "Tap to talk"
                MicMode.HoldOnly -> "Hold to talk"
            },
        )
    }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 4.dp)
            .height(40.dp)
            .clip(CircleShape)
            .background(if (pressed) style.functionPressed else style.function)
            .padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(20.dp))
        Text(
            label,
            color = style.label,
            fontSize = 14.sp,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
    }
}

/** The desktop flow bar pill. It stays dark in both appearances, as on the desktop. */
@Composable
private fun FlowPill(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    CompositionLocalProvider(LocalContentColor provides Color.White) {
        Row(
            Modifier
                .height(40.dp)
                .clip(CircleShape)
                .background(FlowFill)
                .border(.5.dp, FlowEdge, CircleShape)
                .then(modifier),
            verticalAlignment = Alignment.CenterVertically,
            content = content,
        )
    }
}

/**
 * Sets the button's accessibility click itself. In the IME window an accessibility click on a
 * plain clickable never reached its lambda, while explicit semantics work, as on the keys.
 */
private fun Modifier.actionSemantics(description: String, enabled: Boolean, onClick: () -> Unit) = clearAndSetSemantics {
    contentDescription = description
    role = Role.Button
    if (enabled) {
        onClick {
            onClick()
            true
        }
    } else {
        disabled()
    }
}

@Composable
private fun PillButton(description: String, icon: Int, fill: Color, tint: Color, onClick: () -> Unit) {
    Box(
        Modifier
            .size(40.dp)
            .actionSemantics(description, true, onClick)
            .clip(CircleShape)
            .clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(30.dp).background(fill, CircleShape), contentAlignment = Alignment.Center) {
            Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(16.dp))
        }
    }
}

private const val WAVE_BARS = 18
private val WaveHeights = floatArrayOf(
    .42f, .7f, .95f, .6f, .82f, 1f, .66f, .5f, .88f, .58f, .36f, .76f,
    .92f, .54f, .7f, .44f, .84f, .6f, .94f, .48f, .72f, .38f, .8f, .64f,
)

/** Listening bars swing on their own beat; the processing ripple runs short bars up and down. */
@Composable
private fun Wave(ripple: Boolean) {
    val period = if (ripple) 1300 else 1800
    val clock = rememberInfiniteTransition(label = "wave")
    val time by clock.animateFloat(0f, period.toFloat(), infiniteRepeatable(tween(period, easing = LinearEasing)), label = "time")
    Canvas(Modifier.size(width = 122.dp, height = 20.dp)) {
        val bar = 3.dp.toPx()
        val gap = 4.dp.toPx()
        val count = WAVE_BARS
        for (index in 0 until count) {
            val phase = ((time + (index * 137) % 900) % period) / period
            val height = if (ripple) {
                size.height * .28f * (1f + 1.1f * (.5f - .5f * cos(2 * PI * phase).toFloat()))
            } else {
                val edge = minOf(index, count - 1 - index)
                val full = when (edge) {
                    0 -> .7f
                    1 -> .85f
                    2 -> .95f
                    else -> WaveHeights[(index * 5) % WaveHeights.size]
                }
                val swing = if (phase < .5f) phase * 2 else 2 - phase * 2
                size.height * full * (.5f + .5f * swing * swing * (3 - 2 * swing))
            }
            drawRoundRect(
                color = Color.White.copy(alpha = .9f),
                topLeft = Offset(index * (bar + gap), (size.height - height) / 2),
                size = Size(bar, height),
                cornerRadius = CornerRadius(bar / 2),
            )
        }
    }
}
