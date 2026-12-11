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
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.graphics.vector.rememberVectorPainter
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

internal enum class Panel { None, Quick, Clipboard, Presets, Language }

@Composable
fun HushpenKeyboard(
    model: KeyboardViewModel,
    enterKey: EnterKey,
    actions: KeyboardActions,
    systemBars: PaddingValues? = null,
    onAppearance: (dark: Boolean) -> Unit = {},
) {
    val state by model.state.collectAsState()
    val prefs by model.prefs.collectAsState()
    val systemDark = isSystemInDarkTheme()
    val dark = when (prefs.theme) {
        KeyboardTheme.System -> systemDark
        KeyboardTheme.Light -> false
        KeyboardTheme.Dark -> true
    }
    val style = if (dark) KeyboardStyle.Dark else KeyboardStyle.Light
    LaunchedEffect(dark) { onAppearance(dark) }
    val metrics = KeyMetrics.of(prefs.heightStep)
    val view = LocalView.current
    val feedback = remember(view) { KeyFeedback(view) }
    val scope = rememberCoroutineScope()
    val board = remember(style, metrics, feedback, actions, scope) { Board(style, metrics, feedback, actions, scope) }
    var panel by remember { mutableStateOf(Panel.None) }
    val show = remember { { next: Panel -> panel = if (panel == next) Panel.None else next } }
    SideEffect {
        feedback.prefs = prefs
        board.prefs = prefs
        board.borders = prefs.keyBorders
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
            .then(if (systemBars != null) Modifier.padding(systemBars) else Modifier.navigationBarsPadding())
            .onSizeChanged { board.width = it.width },
    ) {
        Row(Modifier.fillMaxWidth()) {
            if (prefs.oneHanded == OneHanded.Right) SideStrip(board, model, OneHanded.Left)
            Column(Modifier.weight(KeyMetrics.OneHandedWidth)) {
                if (prefs.resizeHandle) ResizeHandle(board, model)
                Toolbar(state, prefs, model, board, panel, show)
                if (panel == Panel.None) {
                    KeyArea(board, model, state.shift, state.capsLock, state.symbols, prefs, enterKey) { panel = Panel.Quick }
                } else {
                    PanelArea(panel, board, model, prefs, Modifier.height(metrics.areaHeight(if (prefs.numberRow) 5 else 4)), show)
                }
            }
            if (prefs.oneHanded == OneHanded.Left) SideStrip(board, model, OneHanded.Right)
        }
        PopupLayer(board)
    }
}

@Composable
private fun RowScope.SideStrip(board: Board, model: KeyboardViewModel, other: OneHanded) {
    Column(
        Modifier.weight(1f - KeyMetrics.OneHandedWidth).align(Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        ToolbarButton(board, painterResource(if (other == OneHanded.Left) R.drawable.ms_arrow_back else R.drawable.ms_arrow_forward), "Move keyboard to the other side", onClick = {
            model.update { it.copy(oneHanded = other) }
        })
        ToolbarButton(board, painterResource(R.drawable.ms_keyboard), "Full width keyboard", onClick = {
            model.update { it.copy(oneHanded = OneHanded.Off) }
        })
    }
}

@Composable
private fun ResizeHandle(board: Board, model: KeyboardViewModel) {
    val style = board.style
    var target by remember { mutableStateOf(-1) }
    val current by rememberUpdatedState(board.prefs.heightStep)
    Box(
        Modifier
            .fillMaxWidth()
            .height(KeyMetrics.HandleHeight)
            .clearAndSetSemantics {
                contentDescription = "Keyboard height"
                stateDescription = "${current + 1} of ${KeyboardPrefs.HeightSteps}"
                onClick(label = "Make taller") {
                    model.update { it.copy(heightStep = (it.heightStep + 1) % KeyboardPrefs.HeightSteps) }
                    true
                }
            }
            .pointerInput(board, model) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    val start = current
                    val step = KeyMetrics.ResizeStep.toPx()
                    try {
                        while (true) {
                            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                            change.consume()
                            if (!change.pressed) break
                            val next = (start + ((down.position.y - change.position.y) / step).roundToInt()).coerceIn(0, KeyboardPrefs.HeightSteps - 1)
                            if (next != target && (target >= 0 || next != start)) {
                                target = next
                                board.feedback.step()
                            }
                        }
                        val chosen = target
                        if (chosen >= 0 && chosen != start) model.update { it.copy(heightStep = chosen) }
                    } finally {
                        target = -1
                    }
                }
            }
            .drawBehind {
                val shown = target
                if (shown < 0) {
                    val width = 36.dp.toPx()
                    val height = 4.dp.toPx()
                    drawRoundRect(style.hint, Offset((size.width - width) / 2, (size.height - height) / 2), Size(width, height), CornerRadius(height / 2))
                } else {
                    val gap = 14.dp.toPx()
                    val left = (size.width - gap * (KeyboardPrefs.HeightSteps - 1)) / 2
                    for (index in 0 until KeyboardPrefs.HeightSteps) {
                        drawCircle(if (index == shown) style.action else style.hint, (if (index == shown) 4.5f else 3f).dp.toPx(), Offset(left + gap * index, size.height / 2))
                    }
                }
            },
    )
}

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
internal class KeyTouch {
    var cell = Rect.Zero
    var key = Rect.Zero
    var pending: String? = null
}

/** The callout over a pressed key, or the row of alternates when [items] is set. */
@Immutable
internal class KeyPopup(
    val owner: KeyTouch,
    val anchor: Rect,
    val label: String,
    val items: List<String>? = null,
    val selected: Int = 0,
    val left: Float = 0f,
    val cell: Float = 0f,
)

@Stable
internal class Board(
    val style: KeyboardStyle,
    val metrics: KeyMetrics,
    val feedback: KeyFeedback,
    val actions: KeyboardActions,
    private val scope: CoroutineScope,
) {
    var prefs = KeyboardPrefs()
    var borders by mutableStateOf(true)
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
    prefs: KeyboardPrefs,
    enterKey: EnterKey,
    openQuick: () -> Unit,
) {
    val style = board.style
    val metrics = board.metrics
    var more by remember { mutableStateOf(false) }
    LaunchedEffect(symbols) { if (!symbols) more = false }
    Column(
        Modifier
            .fillMaxWidth()
            .height(metrics.areaHeight(if (prefs.numberRow) 5 else 4))
            .padding(bottom = KeyMetrics.BottomInset),
    ) {
        if (prefs.numberRow) KeyRow { KeyboardLayout.Digits.forEach { CharKey(board, it, metrics.symbolSize) } }
        if (!symbols) {
            val upper = shift || capsLock
            val letters = KeyboardLayout.letters(prefs.layout)
            val page = if (upper) letters.upper else letters.rows
            val size = if (upper) metrics.upperSize else metrics.lowerSize
            val digits = prefs.numberHints && !prefs.numberRow
            KeyRow {
                page[0].forEachIndexed { index, key -> CharKey(board, key, size, hint = KeyboardLayout.hint(0, index, digits, prefs.symbolHints)) }
            }
            KeyRow {
                val pad = (10 - page[1].size) / 2f
                if (pad > 0f) Spacer(Modifier.weight(pad))
                page[1].forEachIndexed { index, key -> CharKey(board, key, size, hint = KeyboardLayout.hint(1, index, digits, prefs.symbolHints)) }
                if (pad > 0f) Spacer(Modifier.weight(pad))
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
                page[2].forEachIndexed { index, key -> CharKey(board, key, size, hint = KeyboardLayout.hint(2, index, digits, prefs.symbolHints)) }
                BackspaceKey(board)
            }
        } else {
            val first = if (prefs.numberRow) (if (more) KeyboardLayout.More[1] else KeyboardLayout.More[0]) else (if (more) KeyboardLayout.More[0] else KeyboardLayout.Numbers[0])
            val second = if (more && !prefs.numberRow) KeyboardLayout.More[1] else KeyboardLayout.Numbers[1]
            val third = KeyboardLayout.Numbers[2]
            KeyRow { first.forEach { CharKey(board, it, metrics.symbolSize) } }
            KeyRow { second.forEach { CharKey(board, it, metrics.symbolSize) } }
            KeyRow {
                TapKey(board, if (more) "Symbols" else "More symbols", weight = 1.5f, onTap = { more = !more }) {
                    KeyLabel(if (more) "123" else "#+=", style.label, metrics.wordSize)
                }
                third.forEach { CharKey(board, it, metrics.symbolSize, weight = 1.4f) }
                BackspaceKey(board)
            }
        }
        KeyRow {
            SymbolsKey(board, symbols, onTap = { model.symbols() }, onHold = openQuick)
            GlobeKey(board)
            SpaceKey(board)
            ReturnKey(board, enterKey)
        }
    }
}

@Composable
private fun RowScope.SymbolsKey(board: Board, symbols: Boolean, onTap: () -> Unit, onHold: () -> Unit) {
    val style = board.style
    KeyCell(
        board,
        if (symbols) "Letters" else "Symbols",
        style.function,
        style.functionPressed,
        weight = 1.25f,
        onHold = onHold,
        onTap = onTap,
        track = { _, id ->
            board.flush()
            board.feedback.key()
            onTap()
            if (withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitRelease(id) } == null) {
                board.feedback.longPress()
                onTap()
                onHold()
                awaitRelease(id)
            }
        },
    ) { KeyLabel(if (symbols) "ABC" else "123", style.label, board.metrics.wordSize) }
}

@Composable
private fun ColumnScope.KeyRow(content: @Composable RowScope.() -> Unit) {
    Row(Modifier.weight(1f).fillMaxWidth(), content = content)
}

@Composable
internal fun KeyLabel(text: String, color: Color, size: TextUnit, modifier: Modifier = Modifier) {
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
    val flatPressed = board.style.function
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
                    if (board.borders) {
                        drawRoundRect(shadow, topLeft = Offset(0f, 1.dp.toPx()), size = size, cornerRadius = radius)
                        drawRoundRect(if (pressed) pressedFill else fill, size = size, cornerRadius = radius)
                    } else if (pressed) {
                        drawRoundRect(flatPressed, size = size, cornerRadius = radius)
                    }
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
            KeyLabel(hint, style.hint, board.metrics.hintSize, Modifier.align(Alignment.TopEnd).padding(top = 2.dp, end = 3.dp))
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
            if (withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitRelease(id) } != null) {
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
    ) { KeyLabel("space", style.label, board.metrics.wordSize) }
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
        if (label != null) KeyLabel(label, tint, board.metrics.wordSize) else KeyIcon(enterKey.icon, tint)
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
    if (withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitRelease(id) } == null) {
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
    if (withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitRelease(id) } == null) {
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
    if (withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitRelease(id) } != null) return
    var repeats = 0
    while (true) {
        val words = repeats >= DELETE_WORD_AFTER
        if (words) board.actions.deleteWord() else board.actions.backspace()
        board.feedback.repeat()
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
private fun Toolbar(state: KeyboardState, prefs: KeyboardPrefs, model: KeyboardViewModel, board: Board, panel: Panel, show: (Panel) -> Unit) {
    val flow = state.phase in FlowPhases
    Row(
        Modifier
            .fillMaxWidth()
            .height(board.metrics.barHeight)
            .padding(horizontal = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        VoiceSlot(Modifier.weight(1f), state, prefs.micMode, model, board)
        if (!flow) {
            Row(Modifier.widthIn(max = 176.dp).horizontalScroll(rememberScrollState())) {
                prefs.pins.forEach { item -> PinButton(item, state, model, board, panel, show) }
            }
        }
    }
}

@Composable
private fun PinButton(item: ToolbarItem, state: KeyboardState, model: KeyboardViewModel, board: Board, panel: Panel, show: (Panel) -> Unit) {
    when (item) {
        ToolbarItem.Clipboard -> ToolbarButton(board, item.painter(), item.label, tonal = panel == Panel.Clipboard, onClick = { show(Panel.Clipboard) })
        ToolbarItem.Presets -> ToolbarButton(board, item.painter(), item.label, tonal = panel == Panel.Presets, onClick = { show(Panel.Presets) })
        ToolbarItem.Language -> ToolbarButton(board, item.painter(), item.label, tonal = panel == Panel.Language, onClick = { show(Panel.Language) })
        ToolbarItem.QuickSettings -> ToolbarButton(board, item.painter(), item.label, tonal = panel == Panel.Quick, onClick = { show(Panel.Quick) })
        ToolbarItem.PasteLast -> ToolbarButton(board, item.painter(), item.label, onClick = model::pasteLast)
        ToolbarItem.Undo -> ToolbarButton(board, item.painter(), item.label, enabled = state.canUndo, tonal = state.canUndo, onClick = board.actions.undo)
        ToolbarItem.Edit -> ToolbarButton(board, item.painter(), item.label, enabled = state.hasSelection && state.canDictate, onClick = model::editSelection)
        ToolbarItem.KeyboardPicker -> ToolbarButton(board, item.painter(), item.label, onClick = board.actions.showKeyboardPicker)
        ToolbarItem.ReadAloud -> if (state.canSpeak) {
            val painter = if (state.speaking) rememberVectorPainter(KeyIcons.Stop) else item.painter()
            ToolbarButton(board, painter, if (state.speaking) "Stop reading" else item.label, enabled = state.hasSelection || state.speaking, tonal = state.speaking, onClick = model::readAloud)
        }
    }
}

@Composable
internal fun ToolbarButton(board: Board, painter: Painter, description: String, onClick: () -> Unit, enabled: Boolean = true, tonal: Boolean = false) {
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
            painter,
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
                Listening(model)
                Spacer(Modifier.width(7.dp))
                PillButton("Finish", R.drawable.ms_check, Color.White, FlowFill) {
                    board.feedback.key()
                    model.toggle()
                }
            }
            "transcribing", "cleaning", "inserting" -> FlowPill(Modifier.padding(horizontal = 26.dp)) {
                Wave(ripple = true)
                if (state.editing) {
                    Spacer(Modifier.width(10.dp))
                    Text("Rewriting", color = FlowLabel, fontSize = 14.sp, fontWeight = FontWeight.Medium)
                }
            }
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

@Composable
private fun RowScope.Listening(model: KeyboardViewModel) {
    val partial by model.partial.collectAsState()
    if (partial.isBlank()) {
        Wave(ripple = false)
    } else {
        Text(
            partial,
            color = FlowLabel,
            fontSize = 14.sp,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.StartEllipsis,
            modifier = Modifier.weight(1f, fill = false).widthIn(min = 122.dp).clearAndSetSemantics {},
        )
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
        state.hasSelection -> Triple(R.drawable.ms_mic_fill, style.action, "Speak to edit selection")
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
internal fun Modifier.actionSemantics(description: String, enabled: Boolean, onClick: () -> Unit) = clearAndSetSemantics {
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
