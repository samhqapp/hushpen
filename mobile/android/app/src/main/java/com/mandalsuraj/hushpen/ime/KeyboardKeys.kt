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
import androidx.compose.foundation.layout.offset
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
import androidx.compose.ui.text.font.FontWeight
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

    /** The key under a finger that came sliding from 123 or shift. */
    var under by mutableStateOf<KeyTouch?>(null)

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
        under = null
    }

    fun pale(on: Boolean) {
        scope.launch { ghost.animateTo(if (on) 1f else 0f, tween(160)) }
    }

    fun letGo(pull: Pull) {
        if (pull.part > 0f) scope.launch { animate(pull.part, 0f, animationSpec = tween(140)) { value, _ -> pull.part = value } }
    }
}

/** An iPad key under a finger that moves down: from 0, the letter, to 1, the [sign] in its place. Read only while drawing. */
@Stable
internal class Pull(val sign: String) {
    var part by mutableFloatStateOf(0f)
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
private fun ColumnScope.LetterRows(board: Board, model: KeyboardViewModel, state: KeyboardState, prefs: KeyboardPrefs) {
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

/** The rows of an iPad, 12.5 letters wide. Function keys carry their icon in the outer lower corner. */
@Composable
private fun ColumnScope.PadRows(
    board: Board, model: KeyboardViewModel, state: KeyboardState, prefs: KeyboardPrefs, enterKey: EnterKey,
    more: Boolean, flip: () -> Unit, voice: Boolean, emoji: @Composable RowScope.(Float) -> Unit,
) {
    val left = Alignment.BottomStart
    val right = Alignment.BottomEnd
    val upper = state.shift || state.capsLock
    val rows = if (state.symbols) KeyboardLayout.padSigns(more, prefs.numberRow) else KeyboardLayout.pad(KeyboardLayout.letters(prefs.layout), !prefs.numberRow)
    val keys: @Composable RowScope.(PadRow) -> Unit = { row -> row.keys.forEachIndexed { index, key -> PadChar(board, key, upper, row.signs.getOrNull(index)) } }
    if (prefs.numberRow) KeyRow { KeyboardLayout.NumberRow.forEach { PadChar(board, it, upper, null, 1.25f) } }
    KeyRow {
        PadTap(board, "Tab", R.drawable.tab_arrow, 1.25f, left) { board.actions.pad(PadKey.Tab) }
        keys(rows[0])
        BackspaceKey(board, 1.25f, 0f, corner = right)
    }
    KeyRow {
        // A French middle row has ten letters, so the keys beside it are narrower.
        val spare = 10 - rows[1].keys.size
        val side = 1.1f + .45f * spare
        // Pale while this keyboard knows of nothing to undo or redo. The app can know of more, so the key works all the same.
        val ink = { known: Boolean -> if (known) board.style.label else board.style.label.copy(alpha = .1f) }
        when {
            !state.symbols -> TapKey(board, "Caps lock", side, model::capsLock, state = if (state.capsLock) "On" else "Off", corner = left) {
                KeyIcon(board, if (state.capsLock) R.drawable.f7_capslock_fill else R.drawable.f7_capslock, board.style.label)
            }
            more -> PadTap(board, "Redo", R.drawable.f7_arrow_uturn_right, side, left, tint = ink(state.undone)) { board.actions.pad(PadKey.Redo) }
            else -> PadTap(board, "Undo", R.drawable.f7_arrow_uturn_left, side, left, tint = ink(state.changed)) { board.actions.pad(PadKey.Undo) }
        }
        keys(rows[1])
        ReturnKey(board, enterKey, 1.4f + .55f * spare, right)
    }
    KeyRow {
        if (state.symbols) MoreKey(board, more, flip, 2f, corner = left) else ShiftKey(board, model, state, 2f, corner = left)
        keys(rows[2])
        if (state.symbols) MoreKey(board, more, flip, 1.5f, corner = right) else ShiftKey(board, model, state, 1.5f, corner = right)
    }
    KeyRow {
        emoji(1.05f)
        SymbolsKey(board, model, state, 1.05f, left)
        if (voice) VoiceKey(board, model, state, prefs.micMode, 1.05f)
        SpaceKey(board, if (voice) 6.35f else 7.4f)
        SymbolsKey(board, model, state, 1.5f, right)
        PadTap(board, "Hide keyboard", R.drawable.f7_keyboard_chevron_compact_down, 1.5f, right) { board.actions.pad(PadKey.Hide) }
    }
}

@Composable
private fun RowScope.ShiftKey(board: Board, model: KeyboardViewModel, state: KeyboardState, weight: Float, trail: Float = 0f, corner: Alignment? = null) = TapKey(
    board, "Shift", weight, model::shiftTap, trail, if (state.capsLock) "Caps lock" else if (state.shift) "On" else "Off", corner = corner,
) {
    // An iPad has its own key for caps lock, and only that one shows it.
    KeyIcon(board, if (state.capsLock && corner == null) R.drawable.f7_capslock_fill else if (state.shift) R.drawable.f7_shift_fill else R.drawable.f7_shift, board.style.label)
}

@Composable
private fun RowScope.MoreKey(board: Board, more: Boolean, flip: () -> Unit, weight: Float, trail: Float = 0f, corner: Alignment? = null) =
    TapKey(board, if (more) "Symbols" else "More symbols", weight, flip, trail, corner = corner) {
        // Both are smaller than the word in the bottom row of a phone, as Apple's are.
        if (corner == null) KeyLabel(if (more) "123" else "#+=", board.style.label, board.metrics.wordSize * if (more) .91f else .78f, raised = true)
        else CornerWord(board, if (more) "123" else "#+=", if (more) 1f else .96f)
    }

@Composable
private fun RowScope.SymbolsKey(board: Board, model: KeyboardViewModel, state: KeyboardState, weight: Float, corner: Alignment? = null) =
    TapKey(board, if (state.symbols) "Letters" else "Symbols", weight, model::symbols, onTyped = model::letters, corner = corner) {
        if (corner == null) KeyLabel(if (state.symbols) "ABC" else "123", board.style.label, board.metrics.wordSize)
        else CornerWord(board, if (state.symbols) "ABC" else ".?123")
    }

/** A word in the corner of an iPad's key, a little lower than the font would set it. */
@Composable
private fun CornerWord(board: Board, text: String, part: Float = 1f) =
    KeyLabel(text, board.style.label, board.metrics.wordSize * part, Modifier.offset(y = 1.dp), style = LocalTextStyle.current.merge(Word))

/** With its kerning the font pulls the period of ".?123" under the question mark. */
private val Word = TextStyle(fontWeight = FontWeight.Medium, letterSpacing = 0.em, fontFeatureSettings = "'kern' 0")

/** Shift and delete are a little narrower than their cell, as Apple's are. */
private const val SIDE_KEY_SPACE = .1875f

@Composable
private fun ColumnScope.KeyRow(content: @Composable RowScope.() -> Unit) {
    Row(Modifier.weight(1f).fillMaxWidth(), content = content)
}

/** The font's own forms for signs beside capitals: the middle of `+`, `(` or `-` is the middle of a capital. */
private val Raised = TextStyle(fontFeatureSettings = "case")

/** [raised] sets a sign as Apple's iPhone does, which leaves only the colon low. An iPad raises none. */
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
        style = if (raised && text != ":") style.merge(Raised) else style,
    )
}

@Composable
internal fun KeyIcon(board: Board, icon: Int, tint: Color, size: Dp = board.metrics.iconSize) {
    val shown = Thin[icon].takeIf { board.metrics.pad != null } ?: icon
    // Apple's arrow on "Next" is narrower than the one of the icon library, and its keyboard bigger and taller.
    val shape = when (icon) {
        R.drawable.f7_chevron_right, R.drawable.f7_chevron_left -> Modifier.scale(.75f, 1f)
        R.drawable.f7_keyboard_chevron_compact_down -> Modifier.scale(1.07f, 1.18f)
        else -> Modifier
    }
    Icon(painterResource(shown), contentDescription = null, tint = tint, modifier = Modifier.ink(icon).size(size).then(shape))
}

/** The lines on an iPad's keys are thinner than on a phone's. */
private val Thin = mapOf(
    R.drawable.f7_shift to R.drawable.f7_shift_light,
    R.drawable.f7_delete_left to R.drawable.f7_delete_left_light,
    R.drawable.f7_return to R.drawable.f7_return_light,
    R.drawable.f7_arrow_uturn_left to R.drawable.f7_arrow_uturn_left_light,
)

/** Takes the empty edge of an icon's box out of the layout: in the corner of an iPad key stands the ink itself. A centered icon stays where it is. */
internal fun Modifier.ink(icon: Int) = layout { measurable, constraints ->
    val box = measurable.measure(constraints)
    val edge = emptyEdge(icon)
    val side = (box.width * edge.x).roundToInt()
    val under = (box.height * edge.y).roundToInt()
    layout(box.width - side * 2, box.height - under * 2) { box.place(-side, -under) }
}

/** The empty edge inside an icon's box, beside the ink and under it, as parts of the box. Read from the paths of the icons. */
private fun emptyEdge(icon: Int) = when (icon) {
    R.drawable.tab_arrow -> Offset(.066f, .177f)
    R.drawable.f7_arrow_uturn_left, R.drawable.f7_arrow_uturn_right, R.drawable.f7_search -> Offset(.105f, .106f)
    R.drawable.f7_capslock, R.drawable.f7_capslock_fill -> Offset(.066f, .067f)
    R.drawable.ms_mood, R.drawable.ms_mood_fill -> Offset(.104f, .104f)
    R.drawable.f7_mic_fill -> Offset(.215f, .066f)
    // It is drawn bigger than its box.
    R.drawable.f7_keyboard_chevron_compact_down -> Offset(-.035f, .007f)
    R.drawable.f7_arrow_right -> Offset(.111f, .183f)
    R.drawable.f7_arrow_up -> Offset(.183f, .105f)
    R.drawable.f7_chevron_left, R.drawable.f7_chevron_right -> Offset(.346f, .136f)
    R.drawable.f7_checkmark -> Offset(.138f, .142f)
    // Shift, delete and return.
    else -> Offset(.052f, .114f)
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
    types: KeyText? = null,
    state: String? = null,
    enabled: Boolean = true,
    /** Where an iPad key has its icon or word. Everything else stands in the middle. */
    corner: Alignment? = null,
    onHold: (() -> Unit)? = null,
    onTap: () -> Unit,
    track: suspend AwaitPointerEventScope.(KeyTouch, PointerId) -> Unit,
    content: @Composable BoxScope.(pressed: () -> Boolean) -> Unit,
) {
    val style = board.style
    val places = board.metrics.pad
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
                    drawRoundRect(if (pale > 0f) lerp(shown, style.ghost, pale) else shown, cornerRadius = CornerRadius(board.metrics.radius.toPx()))
                }
                // The space bar trackpad hides every label; a layer does that without recomposing.
                .graphicsLayer { alpha = 1f - board.ghost.value }
                .then(if (corner != null && places != null) Modifier.padding(places.corner.width, places.corner.height) else Modifier),
            contentAlignment = corner ?: Alignment.Center,
        ) { content { held || board.under === touch } }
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
        // Apple sets these a little under the line of the others.
        val line = metrics.baseline - metrics.line(if (text in ".,_") 3f else if (text == "|") .8f else 0f)
        KeyLabel(text, style.label, metrics.size(text), Modifier.onLine(line, above = false), raised = true)
        if (hint != null) KeyLabel(hint, style.hint, metrics.hintSize, Modifier.align(Alignment.TopEnd).padding(top = 3.dp, end = 4.dp))
    }
}

/** A key of an iPad. With a [sign] it types that one when it is pulled down. */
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
        // Alone on its key a sign is bigger than a letter, a tall one only a little, and all stand a little under the middle.
        val part = if (text[0].isLetterOrDigit()) 1f else if (text in "[]{}") 1.05f else 1.2f
        if (pull == null) KeyLabel(text, style.label, board.metrics.size(text) * part, Modifier.padding(top = 2.dp))
        else PadLabels(board, text, key in KeyboardLayout.PadStops, pull)
    }
}

/** The letter below and its sign above. The further the key is pulled down, the more the sign takes the letter's place. */
@Composable
private fun PadLabels(board: Board, text: String, stop: Boolean, pull: Pull) {
    val style = board.style
    val metrics = board.metrics
    val places = metrics.pad ?: return
    val size = if (stop) metrics.scaled(places.stopSize) else metrics.size(text)
    val small = if (stop) size else metrics.hintSize
    val line = metrics.line(if (stop) places.stopSign else places.sign)
    KeyLabel(
        text, style.label, size,
        Modifier.graphicsLayer {
            alpha = 1f - pull.part
            translationY = pull.part * this.size.height * .3f
            compositingStrategy = CompositingStrategy.ModulateAlpha
        }.onLine(metrics.line(if (stop) places.stop else places.letter), above = false),
    )
    KeyLabel(
        pull.sign, style.label, small,
        Modifier.graphicsLayer {
            // The middle of a sign is a third of its size over the line it stands on.
            val middle = line.toPx() - small.toPx() * .36f
            val rest = if (stop) 1f else style.sign
            alpha = rest + (1f - rest) * pull.part
            scaleX = 1f + (metrics.size(pull.sign).value / small.value - 1f) * pull.part
            scaleY = scaleX
            translationY = pull.part * (this.size.height / 2 - middle)
            transformOrigin = TransformOrigin(.5f, middle / this.size.height)
            compositingStrategy = CompositingStrategy.ModulateAlpha
        }.onLine(line, above = true),
    )
}

/** Stands a label on a line that is [at] under the upper edge of its key, or that much over the lower edge. */
private fun Modifier.onLine(at: Dp, above: Boolean) = layout { measurable, constraints ->
    val label = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
    layout(constraints.maxWidth, constraints.maxHeight) {
        val line = if (above) at.roundToPx() else constraints.maxHeight - at.roundToPx()
        label.place((constraints.maxWidth - label.width) / 2, line - label[FirstBaseline])
    }
}

/** An iPad key that acts when the finger lifts on it. */
@Composable
internal fun RowScope.PadTap(
    board: Board, description: String, icon: Int, weight: Float, corner: Alignment?, fill: Color = board.style.key, tint: Color = board.style.label, onTap: () -> Unit,
) = KeyCell(
    board,
    description,
    fill,
    weight = weight,
    corner = corner,
    onTap = {
        board.feedback.key()
        onTap()
    },
    track = { touch, id ->
        board.flush()
        board.feedback.key()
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
    corner: Alignment? = null,
    content: @Composable BoxScope.(pressed: () -> Boolean) -> Unit,
) {
    KeyCell(
        board,
        description,
        weight = weight,
        trail = trail,
        state = state,
        corner = corner,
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

/** On the emoji page it is [bare]: an icon with no key around it, a little bigger and grayer. */
@Composable
internal fun RowScope.BackspaceKey(board: Board, weight: Float = 1.5f, lead: Float = SIDE_KEY_SPACE, bare: Boolean = false, corner: Alignment? = null) {
    val style = board.style
    KeyCell(
        board,
        "Backspace",
        if (bare) Color.Transparent else style.key,
        weight = weight,
        lead = lead,
        corner = corner,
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
        weight = weight,
        corner = Alignment.BottomStart.takeIf { board.metrics.pad != null },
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
        // This icon has more empty room around its ring than the others.
    ) { KeyIcon(board, if (board.style.dark) R.drawable.ms_mood_fill else R.drawable.ms_mood, board.style.label, board.metrics.iconSize * 1.09f) }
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
        // The space bar of an iPad is empty.
    ) { if (board.metrics.pad == null) KeyLabel("space", board.style.label, board.metrics.wordSize) }
}

@Composable
private fun RowScope.ReturnKey(board: Board, enterKey: EnterKey, weight: Float, corner: Alignment? = null) {
    val style = board.style
    KeyCell(
        board,
        enterKey.description,
        if (enterKey.action) style.action else style.key,
        // Apple's blue key turns plain under the finger.
        if (enterKey.action) style.key else style.functionPressed,
        weight = weight,
        corner = corner,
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
    val from = currentEvent.changes.first { it.id == id }.position.y
    when (withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitLiftOrPull(id, from.takeIf { pull != null }) }) {
        false -> Unit
        true -> if (pull != null) followPull(board, touch, id, text, pull, from)
        null -> {
            // A null pending text means another key went down and this one already typed.
            val choices = if (touch.pending == null) null else KeyboardLayout.choices(text, hint)
            if (choices != null) choose(board, touch, id, choices) else awaitRelease(id)
        }
    }
    board.commit(touch)
}

/** False when the finger lifts. On a key that can be pulled, true as soon as the finger moves down [from] where it was. */
private suspend fun AwaitPointerEventScope.awaitLiftOrPull(id: PointerId, from: Float?): Boolean {
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return false
        change.consume()
        if (!change.pressed) return false
        if (from != null && change.position.y - from > viewConfiguration.touchSlop / 2) return true
    }
}

/** The sign follows the finger down. Lifting types it once it has taken the letter's place, and before that the letter. */
private suspend fun AwaitPointerEventScope.followPull(board: Board, touch: KeyTouch, id: PointerId, text: String, pull: Pull, from: Float) {
    try {
        while (true) {
            val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return
            change.consume()
            if (!change.pressed) return
            if (touch.pending == null) {
                board.letGo(pull)
                continue
            }
            pull.part = ((change.position.y - from) / KeyMetrics.PullDown.toPx()).coerceIn(0f, 1f)
            touch.pending = if (pull.part == 1f) pull.sign else text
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
