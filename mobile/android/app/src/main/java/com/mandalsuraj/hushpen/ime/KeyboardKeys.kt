package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animate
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
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.FirstBaseline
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
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import com.mandalsuraj.hushpen.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

private const val DELETE_REPEAT_MS = 100L
private const val DELETE_WORD_MS = 180L
private const val DELETE_WORD_AFTER = 20

/** How far out of its key, in parts of the key, a finger goes before the letter changes. A fast finger rolls a little while it types. */
private const val HOLD_ON = .4f
private const val SPACE = " "
private val SpaceText = KeyText(SPACE)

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
    /** Whether shift is on right now, which can be earlier than the keys show it. */
    private val upper: () -> Boolean = { false },
) {
    /** Set while the letters type into the emoji search instead of the editor. */
    var search: KeyboardActions? = null
    val actions: KeyboardActions get() = search ?: editor
    var prefs = KeyboardPrefs()
    val callouts get() = prefs.popups && metrics.pad == null
    var borders by mutableStateOf(true)

    /** The whole keyboard, where popups may go, and the part with the keys. Both in the root. */
    var frame = Rect.Zero
    var keys by mutableStateOf(Rect.Zero)
    var popup by mutableStateOf<KeyPopup?>(null)
    var menu by mutableStateOf<KeyMenu?>(null)

    /** The key under a finger that came sliding from another one, and the letter it came from, which looks up again. */
    var under by mutableStateOf<KeyTouch?>(null)
    var left by mutableStateOf<KeyTouch?>(null)

    /** 1 while the space bar is a trackpad: the letters are gone and every key is pale. */
    val ghost = Animatable(0f)
    val typing = mutableMapOf<KeyTouch, KeyText>()
    private var open: KeyTouch? = null

    fun text(key: KeyText) = if (upper()) key.high else key.low

    /**
     * A new key went down: the key still held types first, so fast rolls keep their order. Only then it is
     * clear whether this one is a capital: "The" rolled quickly has its T still down when the h comes.
     */
    fun begin(touch: KeyTouch, key: KeyText): String {
        flush()
        val text = text(key)
        touch.pending = text
        open = touch
        return text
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
        if (left === touch) left = null
        under = null
    }

    fun pale(on: Boolean) {
        scope.launch { ghost.animateTo(if (on) 1f else 0f, tween(160)) }
    }

    fun letGo(pull: Pull) {
        if (pull.part > 0f) scope.launch { animate(pull.part, 0f, animationSpec = tween(140)) { value, _ -> pull.part = value } }
    }
}

/** A tablet key under a finger that moves down: from 0, the letter, to 1, the [sign] in its place. Read only while drawing. */
@Stable
internal class Pull(val sign: String) {
    var part by mutableFloatStateOf(0f)
}

@Composable
internal fun KeyArea(
    board: Board,
    model: KeyModel,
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
    val flip = { more = !more }
    val emoji: @Composable RowScope.(Float) -> Unit = { weight ->
        EmojiKey(board, weight, openEmoji) { keyMenu(board, openSettings) { side -> model.update { it.copy(oneHanded = side) } } }
    }
    Column(
        modifier
            .fillMaxWidth()
            .height(metrics.areaHeight(if (prefs.numberRow) 5 else 4))
            .onGloballyPositioned { board.keys = it.boundsInRoot() }
            .padding(start = metrics.side, end = metrics.side, bottom = KeyMetrics.BottomInset),
    ) {
        if (metrics.pad != null) {
            PadRows(board, model, state, prefs, enterKey, more, flip, voice, emoji)
            return@Column
        }
        if (prefs.numberRow) KeyRow { KeyboardLayout.NumberRow.forEach { CharKey(board, it) } }
        if (state.symbols) SymbolRows(board, prefs.numberRow, more, flip) else LetterRows(board, model, state, prefs)
        KeyRow {
            SymbolsKey(board, model, state, 1.25f)
            emoji(1.25f)
            SpaceKey(board, if (voice) 5f else 6.25f)
            if (voice) VoiceKey(board, model, state, prefs.micMode, 1.25f)
            ReturnKey(board, enterKey, 1.25f)
        }
    }
}

@Composable
private fun ColumnScope.LetterRows(board: Board, model: KeyModel, state: KeyboardState, prefs: KeyboardPrefs) {
    val upper = state.shift || state.capsLock
    val rows = KeyboardLayout.letters(prefs.layout).rows
    val digits = prefs.numberHints && !prefs.numberRow
    KeyRow {
        rows[0].forEachIndexed { index, key -> CharKey(board, key, upper, hint = KeyboardLayout.hint(0, index, digits, prefs.symbolHints)) }
    }
    KeyRow {
        // The outer letters also take the half key of empty board beside them.
        val pad = (10 - rows[1].size) / 2f
        rows[1].forEachIndexed { index, key ->
            val lead = if (index == 0) pad else 0f
            val trail = if (index == rows[1].lastIndex) pad else 0f
            CharKey(board, key, upper, 1f + lead + trail, lead, trail, KeyboardLayout.hint(1, index, digits, prefs.symbolHints))
        }
    }
    KeyRow {
        ShiftKey(board, model, state, 1.5f, SIDE_KEY_SPACE)
        rows[2].forEachIndexed { index, key -> CharKey(board, key, upper, hint = KeyboardLayout.hint(2, index, digits, prefs.symbolHints)) }
        BackspaceKey(board)
    }
}

@Composable
private fun ColumnScope.SymbolRows(board: Board, numberRow: Boolean, more: Boolean, flip: () -> Unit) {
    val first = if (numberRow) KeyboardLayout.More[if (more) 1 else 0] else if (more) KeyboardLayout.More[0] else KeyboardLayout.Numbers[0]
    val second = if (more && !numberRow) KeyboardLayout.More[1] else KeyboardLayout.Numbers[1]
    KeyRow { first.forEach { CharKey(board, KeyText(it)) } }
    KeyRow { second.forEach { CharKey(board, KeyText(it)) } }
    KeyRow {
        MoreKey(board, more, flip, 1.5f, SIDE_KEY_SPACE)
        KeyboardLayout.Numbers[2].forEach { CharKey(board, KeyText(it), weight = 1.4f) }
        BackspaceKey(board)
    }
}

/** The rows of a tablet, 12.5 letters wide. The keys at both ends of the bottom row are as wide as Tab and delete over them. */
@Composable
private fun ColumnScope.PadRows(
    board: Board, model: KeyModel, state: KeyboardState, prefs: KeyboardPrefs, enterKey: EnterKey,
    more: Boolean, flip: () -> Unit, voice: Boolean, emoji: @Composable RowScope.(Float) -> Unit,
) {
    val upper = state.shift || state.capsLock
    val rows = if (state.symbols) KeyboardLayout.padSigns(more, prefs.numberRow) else KeyboardLayout.pad(KeyboardLayout.letters(prefs.layout), !prefs.numberRow)
    val keys: @Composable RowScope.(PadRow) -> Unit = { row -> row.keys.forEachIndexed { index, key -> PadChar(board, key, upper, row.signs.getOrNull(index)) } }
    if (prefs.numberRow) KeyRow { KeyboardLayout.NumberRow.forEach { PadChar(board, it, upper, null, 1.25f) } }
    KeyRow {
        PadTap(board, "Tab", R.drawable.tab_arrow, 1.25f) { board.actions.pad(PadKey.Tab) }
        keys(rows[0])
        BackspaceKey(board, 1.25f, 0f)
    }
    KeyRow {
        // A French middle row has ten letters, so the keys beside it are narrower.
        val spare = 10 - rows[1].keys.size
        val side = 1.1f + .45f * spare
        // Pale while this keyboard knows of nothing to undo or redo. The app can know of more, so the key works all the same.
        val ink = { known: Boolean -> if (known) board.style.label else board.style.label.copy(alpha = .3f) }
        when {
            !state.symbols -> TapKey(board, "Caps lock", side, model::capsLock, state = if (state.capsLock) "On" else "Off") {
                KeyIcon(board, if (state.capsLock) R.drawable.f7_capslock_fill else R.drawable.f7_capslock, board.style.label)
            }
            more -> PadTap(board, "Redo", R.drawable.f7_arrow_uturn_right, side, tint = ink(state.undone)) { board.actions.pad(PadKey.Redo) }
            else -> PadTap(board, "Undo", R.drawable.f7_arrow_uturn_left, side, tint = ink(state.changed)) { board.actions.pad(PadKey.Undo) }
        }
        keys(rows[1])
        ReturnKey(board, enterKey, 1.4f + .55f * spare)
    }
    KeyRow {
        val turn: @Composable RowScope.(Float) -> Unit = { weight -> if (state.symbols) MoreKey(board, more, flip, weight) else ShiftKey(board, model, state, weight) }
        turn(2f)
        keys(rows[2])
        turn(1.5f)
    }
    KeyRow {
        emoji(PAD_SIDE)
        SymbolsKey(board, model, state, PAD_SIDE)
        if (voice) VoiceKey(board, model, state, prefs.micMode, PAD_SIDE)
        SpaceKey(board, 12.5f - PAD_SIDE * if (voice) 5 else 4)
        SymbolsKey(board, model, state, PAD_SIDE)
        PadTap(board, "Hide keyboard", R.drawable.f7_keyboard_chevron_compact_down, PAD_SIDE) { board.actions.pad(PadKey.Hide) }
    }
}

/** How many letters wide each function key in the bottom row of a tablet is. */
private const val PAD_SIDE = 1.25f

@Composable
private fun RowScope.ShiftKey(board: Board, model: KeyModel, state: KeyboardState, weight: Float, trail: Float = 0f) = TapKey(
    board, "Shift", weight, model::shiftTap, trail, if (state.capsLock) "Caps lock" else if (state.shift) "On" else "Off",
) {
    // A tablet has its own key for caps lock, and only that one shows it.
    KeyIcon(board, if (state.capsLock && board.metrics.pad == null) R.drawable.f7_capslock_fill else if (state.shift) R.drawable.f7_shift_fill else R.drawable.f7_shift, board.style.label)
}

@Composable
private fun RowScope.MoreKey(board: Board, more: Boolean, flip: () -> Unit, weight: Float, trail: Float = 0f) =
    TapKey(board, if (more) "Symbols" else "More symbols", weight, flip, trail) {
        // On a phone both are smaller than the word in the bottom row, as Apple's are.
        KeyWord(board, if (more) "123" else "#+=", if (board.metrics.pad != null) 1f else if (more) .91f else .78f)
    }

@Composable
private fun RowScope.SymbolsKey(board: Board, model: KeyModel, state: KeyboardState, weight: Float) =
    TapKey(board, if (state.symbols) "Letters" else "Symbols", weight, model::symbols, onTyped = model::letters) {
        KeyWord(board, if (state.symbols) "ABC" else if (board.metrics.pad == null) "123" else ".?123")
    }

@Composable
private fun KeyWord(board: Board, text: String, part: Float = 1f) {
    val size = board.metrics.wordSize * part
    KeyLabel(text, board.style.label, size, Modifier.centered(text, size), raised = true, style = LocalTextStyle.current.merge(Word))
}

/** With its kerning the font pulls the period of ".?123" under the question mark. */
private val Word = TextStyle(letterSpacing = 0.em, fontFeatureSettings = "'kern' 0")

/** Shift and delete are a little narrower than their cell, as Apple's are. */
private const val SIDE_KEY_SPACE = .1875f

@Composable
private fun ColumnScope.KeyRow(content: @Composable RowScope.() -> Unit) {
    Row(Modifier.weight(1f).fillMaxWidth(), content = content)
}

/** [raised] sets a sign as Apple's iPhone does, which leaves only the colon low. */
@Composable
internal fun KeyLabel(text: String, color: Color, size: TextUnit, modifier: Modifier = Modifier, raised: Boolean = false, style: TextStyle = LocalTextStyle.current) {
    // The font's own bar is far taller than Apple's. This letter is a bar as high as a capital, and Apple's is a little more.
    val bar = text == "|"
    Text(
        if (bar) "\u01C0" else text,
        modifier,
        color = color,
        fontSize = if (bar) size * (if (raised) 1.14f else 1.27f) else size,
        lineHeight = size,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Clip,
        style = if (raised && text != ":") style.merge(TextStyle(fontFeatureSettings = listOfNotNull(style.fontFeatureSettings, "'case'").joinToString())) else style,
    )
}

@Composable
internal fun KeyIcon(board: Board, icon: Int, tint: Color, size: Dp = board.metrics.iconSize) {
    val shown = Thin[icon].takeIf { board.metrics.pad != null } ?: icon
    // Apple's arrow on "Next" is narrower than the one of the icon library.
    val shape = if (icon == R.drawable.f7_chevron_right || icon == R.drawable.f7_chevron_left) Modifier.scale(.75f, 1f) else Modifier
    Icon(painterResource(shown), contentDescription = null, tint = tint, modifier = Modifier.size(size).then(shape))
}

/** The lines on a tablet's keys are thinner than on a phone's. */
private val Thin = mapOf(
    R.drawable.f7_shift to R.drawable.f7_shift_light,
    R.drawable.f7_delete_left to R.drawable.f7_delete_left_light,
    R.drawable.f7_return to R.drawable.f7_return_light,
    R.drawable.f7_arrow_uturn_left to R.drawable.f7_arrow_uturn_left_light,
)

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
    types: KeyText? = null,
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
                    val down = held && board.left !== touch || board.under === touch
                    val shown = if (down) pressedFill else if (!board.borders && (fill == style.key || fill == style.function)) Color.Transparent else fill
                    val pale = board.ghost.value
                    val corner = CornerRadius(board.metrics.radius.toPx())
                    if (board.borders && fill != Color.Transparent) drawRoundRect(style.shadow, Offset(0f, KeyMetrics.KeyEdge.toPx()), size, corner)
                    drawRoundRect(if (pale > 0f) lerp(shown, style.ghost, pale) else shown, cornerRadius = corner)
                }
                // The space bar trackpad hides every label; a layer does that without recomposing.
                .graphicsLayer { alpha = 1f - board.ghost.value },
            contentAlignment = Alignment.Center,
        ) { content { held && board.left !== touch || board.under === touch } }
    }
}

@Composable
private fun RowScope.CharKey(
    board: Board, key: KeyText, upper: Boolean = false, weight: Float = 1f, lead: Float = 0f, trail: Float = 0f, hint: String? = null,
) {
    val style = board.style
    val metrics = board.metrics
    val text = if (upper) key.high else key.low
    KeyCell(
        board,
        text,
        pressedFill = style.keyPressed,
        weight = weight,
        lead = lead,
        trail = trail,
        types = key,
        onTap = {
            board.feedback.key()
            board.actions.type(board.text(key))
        },
        track = { touch, id -> trackChar(board, touch, id, key, hint) },
    ) {
        val size = metrics.size(text)
        KeyLabel(text, style.label, size, Modifier.centered(text, size), raised = true)
        if (hint != null) KeyLabel(hint, style.hint, metrics.hintSize, Modifier.align(Alignment.TopEnd).padding(top = 3.dp, end = 4.dp))
    }
}

/** A key of a tablet. With a [sign] it types that one when it is pulled down. */
@Composable
private fun RowScope.PadChar(board: Board, key: KeyText, upper: Boolean, sign: String?, weight: Float = 1f) {
    val style = board.style
    val text = if (upper) key.high else key.low
    val pull = remember(sign) { sign?.let(::Pull) }
    KeyCell(
        board,
        text,
        pressedFill = style.padPressed,
        weight = weight,
        types = key,
        onTap = {
            board.feedback.key()
            board.actions.type(board.text(key))
        },
        track = { touch, id -> trackChar(board, touch, id, key, null, pull) },
    ) {
        // Alone on its key a comma is bigger than a letter, or it would look lost there.
        val stop = key in KeyboardLayout.PadStops
        val size = board.metrics.size(text) * if (stop) 1.2f else 1f
        val still = Modifier.centered(text, size, lift = if (stop) .22f else 0f)
        if (pull == null) KeyLabel(text, style.label, size, still, raised = true) else PadLabels(board, text, size, still, pull)
    }
}

/** The letter in the middle, and its sign small in the upper right corner. The further the key is pulled down, the more the sign takes the letter's place. */
@Composable
private fun PadLabels(board: Board, text: String, size: TextUnit, still: Modifier, pull: Pull) {
    val style = board.style
    val metrics = board.metrics
    val inset = metrics.pad?.sign ?: return
    KeyLabel(
        text, style.label, size,
        Modifier.graphicsLayer {
            alpha = 1f - pull.part
            translationY = pull.part * this.size.height * .3f
            compositingStrategy = CompositingStrategy.ModulateAlpha
        }.then(still),
        raised = true,
    )
    val grown = metrics.size(pull.sign).value / metrics.hintSize.value
    KeyLabel(
        pull.sign, style.label, metrics.hintSize,
        Modifier.layout { measurable, constraints ->
            val label = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
            val capital = metrics.hintSize.toPx() * CAPITAL
            layout(constraints.maxWidth, constraints.maxHeight) {
                val x = constraints.maxWidth - inset.width.roundToPx() - label.width
                val y = (inset.height.toPx() + capital).roundToInt() - label[FirstBaseline]
                val middle = label[FirstBaseline] - capital / 2
                label.placeWithLayer(x, y) {
                    alpha = style.sign + (1f - style.sign) * pull.part
                    scaleX = 1f + (grown - 1f) * pull.part
                    scaleY = scaleX
                    translationX = pull.part * ((constraints.maxWidth - label.width) / 2f - x)
                    translationY = pull.part * (constraints.maxHeight / 2f - y - middle)
                    transformOrigin = TransformOrigin(.5f, middle / label.height)
                    compositingStrategy = CompositingStrategy.ModulateAlpha
                }
            }
        },
        raised = true,
    )
}

/** How high Inter draws a small letter without its stems, and a capital, a digit or a sign, as parts of the font size. */
private const val SMALL = .546f
private const val CAPITAL = .727f

/**
 * Stands the ink of a label in the middle of its key. The font's own line has more room over the letters than under them, so a
 * plain centered text is off. Small letters go by their middle part, so `p` and `d` stay on the line of `o`.
 * [lift] raises what hardly has any height of its own, as a part of the font size.
 */
private fun Modifier.centered(text: String, size: TextUnit, lift: Float = 0f) = layout { measurable, constraints ->
    val label = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
    val under = size.toPx() * ((if (text[0].isLowerCase()) SMALL else CAPITAL) / 2 - lift)
    layout(constraints.maxWidth, constraints.maxHeight) {
        label.place((constraints.maxWidth - label.width) / 2, (constraints.maxHeight / 2f + under).roundToInt() - label[FirstBaseline])
    }
}

/** A tablet key that acts when the finger lifts on it. */
@Composable
internal fun RowScope.PadTap(
    board: Board, description: String, icon: Int, weight: Float, fill: Color = board.style.function, tint: Color = board.style.label, onTap: () -> Unit,
) = KeyCell(
    board,
    description,
    fill,
    weight = weight,
    onTap = {
        board.feedback.modifier()
        onTap()
    },
    track = { touch, id ->
        board.flush()
        board.feedback.modifier()
        if (awaitLift(touch, id)) onTap()
    },
) { KeyIcon(board, icon, tint) }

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
        board.style.function,
        weight = weight,
        trail = trail,
        state = state,
        onTap = onTap,
        track = { touch, id ->
            board.flush()
            board.feedback.modifier()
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

/** On the emoji page it is [bare]: an icon with no key around it, a little bigger and grayer. */
@Composable
internal fun RowScope.BackspaceKey(board: Board, weight: Float = 1.5f, lead: Float = SIDE_KEY_SPACE, bare: Boolean = false) {
    val style = board.style
    KeyCell(
        board,
        "Backspace",
        if (bare) Color.Transparent else style.function,
        weight = weight,
        lead = lead,
        onTap = {
            board.feedback.delete()
            board.actions.backspace()
        },
        track = { _, id -> trackBackspace(board, id) },
    ) { pressed ->
        KeyIcon(
            board, if (pressed()) R.drawable.f7_delete_left_fill else R.drawable.f7_delete_left,
            if (bare) style.icon else style.label, board.metrics.iconSize * if (bare) 1.055f else 1f,
        )
    }
}

/** Android draws its own keyboard switch under ours. A hold here covers phones that do not. */
@Composable
private fun RowScope.EmojiKey(board: Board, weight: Float, open: () -> Unit, menuOf: () -> KeyMenu) {
    KeyCell(
        board,
        "Emoji",
        board.style.function,
        weight = weight,
        onHold = { board.menu = menuOf().apply { held = false } },
        onTap = open,
        track = { touch, id ->
            board.flush()
            board.feedback.modifier()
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
        // This icon has more empty room around its ring than the others.
    ) { KeyIcon(board, R.drawable.ms_mood, board.style.label, board.metrics.iconSize * 1.09f) }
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
        // Apple leaves its space bar empty.
    ) {}
}

@Composable
private fun RowScope.ReturnKey(board: Board, enterKey: EnterKey, weight: Float) {
    val style = board.style
    KeyCell(
        board,
        enterKey.description,
        if (enterKey.action) style.action else style.function,
        // Apple's blue key turns plain under the finger.
        if (enterKey.action) style.key else style.functionPressed,
        weight = weight,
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
        if (!change.pressed) return if (cancelled || over == null) null else board.typing[over]?.let(board::text)
        if (over === board.under) continue
        board.under = over
        val text = over?.let { board.typing[it] }?.let(board::text)
        board.popup = if (text != null && board.callouts) KeyPopup(touch, over.key, text) else null
        if (text != null) board.feedback.key()
    }
}

private suspend fun AwaitPointerEventScope.trackChar(board: Board, touch: KeyTouch, id: PointerId, key: KeyText, hint: String?, pull: Pull? = null) {
    val text = board.begin(touch, key)
    if (board.callouts) board.popup = KeyPopup(touch, touch.key, text)
    board.feedback.key()
    val from = currentEvent.changes.first { it.id == id }.position
    val start = from.takeIf { pull != null }
    val early = withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitStep(touch, id, start) }
    // A null pending text means another key went down and this one already typed.
    val choices = if (early != null || touch.pending == null) null else KeyboardLayout.choices(text, hint)
    if (choices != null) choose(board, touch, id, choices)
    else when (early ?: awaitStep(touch, id, start)) {
        CharStep.Lift -> Unit
        CharStep.Pull -> if (pull != null) followPull(board, touch, id, text, pull, from.y)
        CharStep.Slide -> followSlide(board, touch, id)
    }
    board.commit(touch)
}

private enum class CharStep { Lift, Pull, Slide }

/** What a finger on a letter does next. A quick one can be somewhere else only when it lifts, so that place counts too. Only a key that can be pulled down has a place [from] where the pull starts. */
private suspend fun AwaitPointerEventScope.awaitStep(touch: KeyTouch, id: PointerId, from: Offset?): CharStep {
    val near = touch.cell.inflate(minOf(touch.cell.width, touch.cell.height) * HOLD_ON)
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return CharStep.Lift
        change.consume()
        if (from != null) {
            val way = change.position - from
            if (way.y > viewConfiguration.touchSlop / 2 && way.y > abs(way.x)) return CharStep.Pull
        }
        if (!near.contains(touch.cell.topLeft + change.position)) return CharStep.Slide
        if (!change.pressed) return CharStep.Lift
    }
}

/** A finger that landed on the wrong letter slides to the right one, as on an iPhone. Between two letters the last one stays. */
private suspend fun AwaitPointerEventScope.followSlide(board: Board, touch: KeyTouch, id: PointerId) {
    var change = currentEvent.changes.firstOrNull { it.id == id } ?: return
    while (true) {
        change.consume()
        val at = touch.cell.topLeft + change.position
        val over = board.typing.keys.firstOrNull { it.cell.contains(at) }
        // A null pending text means another key went down and this one already typed.
        if (over != null && over !== board.under && touch.pending != null) {
            val text = board.typing[over]?.let(board::text) ?: return
            board.left = touch
            board.under = over
            touch.pending = text
            if (board.callouts) board.popup = KeyPopup(touch, over.key, text)
            board.feedback.key()
        }
        if (!change.pressed) return
        change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return
    }
}

/** The sign follows the finger down. Lifting types it once it has taken the letter's place, and before that the letter. */
private suspend fun AwaitPointerEventScope.followPull(board: Board, touch: KeyTouch, id: PointerId, text: String, pull: Pull, from: Float) {
    try {
        // A quick pull can arrive as one jump, so the event that started it counts too.
        var change = currentEvent.changes.firstOrNull { it.id == id } ?: return
        while (true) {
            change.consume()
            if (touch.pending == null) {
                board.letGo(pull)
            } else {
                pull.part = ((change.position.y - from) / KeyMetrics.PullDown.toPx()).coerceIn(0f, 1f)
                touch.pending = if (pull.part == 1f) pull.sign else text
            }
            if (!change.pressed) return
            change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return
        }
    } finally {
        board.letGo(pull)
    }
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
    board.begin(touch, SpaceText)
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
                board.actions.moveCursor(steps)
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
