package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

private const val DELETE_REPEAT_MS = 100L
private const val DELETE_WORD_MS = 180L
private const val DELETE_WORD_AFTER = 20
private const val SPACE = " "

/** One key's place on screen and the text it will type when its finger lifts. */
internal class KeyTouch {
    /** What a finger may touch: the key and half of the gaps around it. */
    var cell = Rect.Zero
    var key = Rect.Zero
    var pending: String? = null
}

@Stable
internal class Board(
    val style: KeyboardStyle,
    val metrics: KeyMetrics,
    val feedback: KeyFeedback,
    val editor: KeyboardActions,
    private val scope: CoroutineScope,
) {
    /** Set while the letters type into the emoji search instead of the editor. */
    var search: KeyboardActions? = null
    val actions: KeyboardActions get() = search ?: editor
    var prefs = KeyboardPrefs()
    val callouts get() = prefs.popups && metrics.callouts
    var borders by mutableStateOf(true)

    /** The whole keyboard, where popups may go, and the part with the keys. Both in the root. */
    var frame = Rect.Zero
    var keys by mutableStateOf(Rect.Zero)
    var popup by mutableStateOf<KeyPopup?>(null)
    var menu by mutableStateOf<KeyMenu?>(null)

    /** The key under a finger that came sliding from 123 or shift. */
    var under by mutableStateOf<KeyTouch?>(null)

    /** 1 while the space bar is a trackpad: the letters are gone and every key is pale. */
    val ghost = Animatable(0f)
    val typing = mutableMapOf<KeyTouch, String>()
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
        under = null
    }

    fun pale(on: Boolean) {
        scope.launch { ghost.animateTo(if (on) 1f else 0f, tween(160)) }
    }
}

@Composable
internal fun KeyArea(
    board: Board,
    model: KeyboardViewModel,
    state: KeyboardState,
    prefs: KeyboardPrefs,
    enterKey: EnterKey,
    openEmoji: () -> Unit,
    openSettings: () -> Unit,
    modifier: Modifier = Modifier,
    voice: Boolean = true,
) {
    val metrics = board.metrics
    var more by remember { mutableStateOf(false) }
    LaunchedEffect(state.symbols) { if (!state.symbols) more = false }
    Column(
        modifier
            .fillMaxWidth()
            .height(metrics.areaHeight(if (prefs.numberRow) 5 else 4))
            .onGloballyPositioned { board.keys = it.boundsInRoot() }
            .padding(start = metrics.side, end = metrics.side, bottom = KeyMetrics.BottomInset),
    ) {
        if (prefs.numberRow) KeyRow { KeyboardLayout.Digits.forEach { CharKey(board, it, metrics.symbolSize) } }
        if (state.symbols) SymbolRows(board, prefs.numberRow, more) { more = !more } else LetterRows(board, model, state, prefs)
        KeyRow {
            TapKey(board, if (state.symbols) "Letters" else "Symbols", weight = 1.25f, onTap = model::symbols, onTyped = model::letters) {
                KeyLabel(if (state.symbols) "ABC" else "123", board.style.label, metrics.wordSize)
            }
            EmojiKey(board, openEmoji) { keyMenu(board, openSettings) { side -> model.update { it.copy(oneHanded = side) } } }
            SpaceKey(board, if (voice) 5f else 6f)
            if (voice) VoiceKey(board, model, state, prefs.micMode)
            ReturnKey(board, enterKey)
        }
    }
}

@Composable
private fun ColumnScope.LetterRows(board: Board, model: KeyboardViewModel, state: KeyboardState, prefs: KeyboardPrefs) {
    val style = board.style
    val metrics = board.metrics
    val upper = state.shift || state.capsLock
    val letters = KeyboardLayout.letters(prefs.layout)
    val page = if (upper) letters.upper else letters.rows
    val digits = prefs.numberHints && !prefs.numberRow
    KeyRow {
        page[0].forEachIndexed { index, key -> CharKey(board, key, metrics.letterSize, hint = KeyboardLayout.hint(0, index, digits, prefs.symbolHints)) }
    }
    KeyRow {
        // The outer letters also take the half key of empty board beside them.
        val pad = (10 - page[1].size) / 2f
        page[1].forEachIndexed { index, key ->
            val lead = if (index == 0) pad else 0f
            val trail = if (index == page[1].lastIndex) pad else 0f
            CharKey(board, key, metrics.letterSize, 1f + lead + trail, lead, trail, KeyboardLayout.hint(1, index, digits, prefs.symbolHints))
        }
    }
    KeyRow {
        TapKey(
            board, "Shift", weight = 1.5f, trail = SIDE_KEY_SPACE, state = if (state.capsLock) "Caps lock" else if (state.shift) "On" else "Off",
            onTap = model::shiftTap,
        ) {
            KeyIcon(board, if (state.capsLock) R.drawable.f7_capslock_fill else if (state.shift) R.drawable.f7_shift_fill else R.drawable.f7_shift, style.label)
        }
        page[2].forEachIndexed { index, key -> CharKey(board, key, metrics.letterSize, hint = KeyboardLayout.hint(2, index, digits, prefs.symbolHints)) }
        BackspaceKey(board)
    }
}

@Composable
private fun ColumnScope.SymbolRows(board: Board, numberRow: Boolean, more: Boolean, flip: () -> Unit) {
    val size = board.metrics.symbolSize
    val first = if (numberRow) KeyboardLayout.More[if (more) 1 else 0] else if (more) KeyboardLayout.More[0] else KeyboardLayout.Numbers[0]
    val second = if (more && !numberRow) KeyboardLayout.More[1] else KeyboardLayout.Numbers[1]
    KeyRow { first.forEach { CharKey(board, it, size) } }
    KeyRow { second.forEach { CharKey(board, it, size) } }
    KeyRow {
        TapKey(board, if (more) "Symbols" else "More symbols", weight = 1.5f, trail = SIDE_KEY_SPACE, onTap = flip) {
            KeyLabel(if (more) "123" else "#+=", board.style.label, board.metrics.wordSize)
        }
        KeyboardLayout.Numbers[2].forEach { CharKey(board, it, size, weight = 1.4f) }
        BackspaceKey(board)
    }
}

/** Shift and delete are a little narrower than their cell, as Apple's are. */
private const val SIDE_KEY_SPACE = .1875f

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
internal fun KeyIcon(board: Board, icon: Int, tint: Color, size: Dp = board.metrics.iconSize) {
    Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(size))
}

/** Puts the key inside its touch cell of [weight] key widths. [lead] and [trail] of those are empty board. */
private fun Modifier.face(metrics: KeyMetrics, weight: Float, lead: Float, trail: Float) = layout { measurable, constraints ->
    val unit = constraints.maxWidth / weight
    val side = metrics.gap.toPx() / 2
    val left = (lead * unit + side).roundToInt()
    val right = (constraints.maxWidth - trail * unit - side).roundToInt()
    val top = (metrics.rowGap.toPx() / 2).roundToInt()
    val face = measurable.measure(Constraints.fixed((right - left).coerceAtLeast(0), (constraints.maxHeight - top * 2).coerceAtLeast(0)))
    layout(constraints.maxWidth, constraints.maxHeight) { face.place(left, top) }
}

/**
 * One key. Its touch area fills the cell, so the gaps between keys still type, and its pressed
 * state is read only while drawing, so a press recomposes nothing unless the content asks for it.
 */
@Composable
internal fun RowScope.KeyCell(
    board: Board,
    description: String,
    fill: Color = board.style.key,
    pressedFill: Color = board.style.functionPressed,
    weight: Float = 1f,
    lead: Float = 0f,
    trail: Float = 0f,
    types: String? = null,
    state: String? = null,
    enabled: Boolean = true,
    onHold: (() -> Unit)? = null,
    onTap: () -> Unit,
    track: suspend AwaitPointerEventScope.(KeyTouch, PointerId) -> Unit,
    content: @Composable BoxScope.(pressed: () -> Boolean) -> Unit,
) {
    val style = board.style
    val touch = remember { KeyTouch() }
    var held by remember { mutableStateOf(false) }
    val tap by rememberUpdatedState(onTap)
    val hold by rememberUpdatedState(onHold)
    val tracker by rememberUpdatedState(track)
    val canHold = onHold != null
    if (types != null) {
        DisposableEffect(board, types) {
            board.typing[touch] = types
            onDispose { board.typing.remove(touch) }
        }
    }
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
                if (!enabled) {
                    disabled()
                    return@clearAndSetSemantics
                }
                onClick {
                    // A finger closes the emoji menu on its way to a key; a screen reader goes straight to the key.
                    board.menu = null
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
                    held = true
                    val run = tracker
                    try {
                        run(touch, down.id)
                    } finally {
                        held = false
                        board.release(touch)
                    }
                }
            }
            .face(board.metrics, weight, lead, trail),
    ) {
        Box(
            Modifier
                .matchParentSize()
                .onGloballyPositioned { touch.key = it.boundsInRoot() }
                .drawBehind {
                    val down = held || board.under === touch
                    val shown = if (down) pressedFill else if (!board.borders && fill == style.key) Color.Transparent else fill
                    val pale = board.ghost.value
                    drawRoundRect(if (pale > 0f) lerp(shown, style.ghost, pale) else shown, cornerRadius = CornerRadius(KeyMetrics.Radius.toPx()))
                }
                // The space bar trackpad hides every label; a layer does that without recomposing.
                .graphicsLayer { alpha = 1f - board.ghost.value },
            contentAlignment = Alignment.Center,
        ) { content { held || board.under === touch } }
    }
}

@Composable
private fun RowScope.CharKey(board: Board, text: String, size: TextUnit, weight: Float = 1f, lead: Float = 0f, trail: Float = 0f, hint: String? = null) {
    val style = board.style
    val choices = remember(text, hint) { KeyboardLayout.choices(text, hint) }
    KeyCell(
        board,
        text,
        pressedFill = style.keyPressed,
        weight = weight,
        lead = lead,
        trail = trail,
        types = text,
        onTap = {
            board.feedback.key()
            board.actions.type(text)
        },
        track = { touch, id -> trackChar(board, touch, id, text, choices) },
    ) {
        KeyLabel(text, style.label, size)
        if (hint != null) KeyLabel(hint, style.hint, board.metrics.hintSize, Modifier.align(Alignment.TopEnd).padding(top = 3.dp, end = 4.dp))
    }
}

/**
 * Shift, 123 and #+= act the moment they are touched. The same finger can slide on to a key and
 * type it by lifting there; [onTyped] then brings the letters back.
 */
@Composable
internal fun RowScope.TapKey(
    board: Board,
    description: String,
    weight: Float,
    onTap: () -> Unit,
    trail: Float = 0f,
    state: String? = null,
    onTyped: () -> Unit = {},
    content: @Composable BoxScope.(pressed: () -> Boolean) -> Unit,
) {
    KeyCell(
        board,
        description,
        weight = weight,
        trail = trail,
        state = state,
        onTap = onTap,
        track = { touch, id ->
            board.flush()
            board.feedback.key()
            onTap()
            val text = awaitSlide(board, touch, id)
            if (text != null) {
                board.actions.type(text)
                onTyped()
            }
        },
        content = content,
    )
}

@Composable
internal fun RowScope.BackspaceKey(board: Board, weight: Float = 1.5f, lead: Float = SIDE_KEY_SPACE, fill: Color = board.style.key) {
    val style = board.style
    KeyCell(
        board,
        "Backspace",
        fill,
        weight = weight,
        lead = lead,
        onTap = {
            board.feedback.delete()
            board.actions.backspace()
        },
        track = { _, id -> trackBackspace(board, id) },
    ) { pressed -> KeyIcon(board, if (pressed()) R.drawable.f7_delete_left_fill else R.drawable.f7_delete_left, style.label) }
}

/** Android draws its own keyboard switch under ours. A hold here covers phones that do not. */
@Composable
private fun RowScope.EmojiKey(board: Board, open: () -> Unit, menuOf: () -> KeyMenu) {
    KeyCell(
        board,
        "Emoji",
        weight = 1.25f,
        onHold = { board.menu = menuOf().apply { held = false } },
        onTap = open,
        track = { touch, id ->
            board.flush()
            board.feedback.key()
            when (withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitLift(touch, id) }) {
                true -> open()
                false -> Unit
                null -> {
                    board.feedback.longPress()
                    val menu = menuOf()
                    board.menu = menu
                    trackMenu(board, menu, touch, id)
                }
            }
        },
    ) { KeyIcon(board, R.drawable.f7_smiley, board.style.label) }
}

@Composable
private fun RowScope.SpaceKey(board: Board, weight: Float) {
    KeyCell(
        board,
        "Space",
        weight = weight,
        onTap = {
            board.feedback.space()
            board.actions.space()
        },
        track = { touch, id -> trackSpace(board, touch, id) },
    ) {}
}

@Composable
private fun RowScope.ReturnKey(board: Board, enterKey: EnterKey) {
    val style = board.style
    KeyCell(
        board,
        enterKey.description,
        if (enterKey.action) style.action else style.key,
        // Apple's blue key turns plain under the finger.
        if (enterKey.action) style.key else style.functionPressed,
        weight = 1.5f,
        onTap = {
            board.feedback.enter()
            board.actions.enter()
        },
        track = { touch, id ->
            board.flush()
            board.feedback.enter()
            if (awaitLift(touch, id)) board.actions.enter()
        },
    ) { pressed -> KeyIcon(board, enterKey.icon, if (enterKey.action && !pressed()) style.onAction else style.label) }
}

/** Waits until this pointer lifts, wherever it moved, so a sloppy tap still counts. */
internal suspend fun AwaitPointerEventScope.awaitRelease(id: PointerId) {
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return
        change.consume()
        if (!change.pressed) return
    }
}

/** True when the finger lifts on the key it started on. */
internal suspend fun AwaitPointerEventScope.awaitLift(touch: KeyTouch, id: PointerId): Boolean {
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return false
        val cancelled = change.isConsumed
        change.consume()
        if (!change.pressed) return !cancelled && touch.cell.inflate(viewConfiguration.touchSlop).contains(touch.cell.topLeft + change.position)
    }
}

/** Follows a finger off this key. Returns the text of the key it lifts on. */
private suspend fun AwaitPointerEventScope.awaitSlide(board: Board, touch: KeyTouch, id: PointerId): String? {
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return null
        val cancelled = change.isConsumed
        change.consume()
        val at = touch.cell.topLeft + change.position
        val over = if (touch.cell.contains(at)) null else board.typing.keys.firstOrNull { it.cell.contains(at) }
        if (!change.pressed) return if (cancelled || over == null) null else board.typing[over]
        if (over === board.under) continue
        board.under = over
        val text = over?.let { board.typing[it] }
        if (text != null) board.feedback.key()
        board.popup = if (text != null && board.callouts) KeyPopup(touch, over.key, text) else null
    }
}

private suspend fun AwaitPointerEventScope.trackChar(board: Board, touch: KeyTouch, id: PointerId, text: String, choices: Choices?) {
    board.begin(touch, text)
    board.feedback.key()
    if (board.callouts) board.popup = KeyPopup(touch, touch.key, text)
    if (withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitRelease(id) } == null) {
        // A null pending text means another key went down and this one already typed.
        if (touch.pending != null && choices != null) choose(board, touch, id, choices) else awaitRelease(id)
    }
    board.commit(touch)
}

/** Shows the accents over the key and follows the finger; the caller types the choice. */
internal suspend fun AwaitPointerEventScope.choose(board: Board, touch: KeyTouch, id: PointerId, choices: Choices) {
    board.feedback.longPress()
    val frame = ChoiceFrame(choices, touch.key, board.frame, this)
    var chosen = choices.start
    fun show() {
        touch.pending = choices.items[chosen]
        board.popup = KeyPopup(touch, touch.key, choices.items[chosen], choices, chosen, frame)
    }
    show()
    var started = Float.NaN
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return
        change.consume()
        if (!change.pressed) return
        if (touch.pending == null) continue
        val at = touch.cell.topLeft + change.position
        // The popup may sit beside the finger at a screen edge, so nothing changes until the finger really moves.
        if (started.isNaN()) started = at.x
        if (chosen == choices.start && abs(at.x - started) < viewConfiguration.touchSlop / 2 && at.y > touch.key.top - frame.pitch / 2) continue
        val next = frame.at(at)
        if (next != chosen) {
            chosen = next
            board.feedback.step()
            show()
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
    board.pale(true)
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
        board.pale(false)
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
