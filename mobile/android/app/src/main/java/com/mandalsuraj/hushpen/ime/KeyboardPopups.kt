package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.dropShadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.shadow.Shadow
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.floor
import kotlin.math.roundToInt

/** The letter over a pressed key, or its accents when [choices] is set. */
@Immutable
internal class KeyPopup(
    val owner: KeyTouch,
    val key: Rect,
    val label: String,
    val choices: Choices? = null,
    val chosen: Int = 0,
    val frame: ChoiceFrame? = null,
)

/** Where the accents of a held key go: the key's own letter right above it, and all of them inside the keyboard. */
@Immutable
internal class ChoiceFrame(private val choices: Choices, private val key: Rect, board: Rect, density: Density) {
    private val pad = with(density) { KeyMetrics.AccentPadding.toPx() }
    private val tall = with(density) { KeyMetrics.CalloutHeight.toPx() }
    private val bottom = key.top - with(density) { KeyMetrics.CalloutGap.toPx() }
    val cell = with(density) { KeyMetrics.AccentCell.toPx() }.coerceAtMost((board.width - pad * 2) / choices.columns)

    /** From one row to the next. Rows move closer when the keyboard is too low for Apple's spacing. */
    val pitch = if (choices.rows == 1) tall else ((bottom - board.top - tall) / (choices.rows - 1)).coerceIn(tall / 2, tall)
    val width = cell * choices.columns + pad * 2
    val height = tall + pitch * (choices.rows - 1)
    val left = (key.center.x - pad - cell * (choices.start % choices.columns + .5f)).coerceIn(board.left, (board.right - width).coerceAtLeast(board.left))
    val top = (bottom - height).coerceAtLeast(board.top)

    /** The choice for a finger. It reaches the upper row a little before it covers it. */
    fun at(point: Offset): Int = choices.at(floor((point.x - left - pad) / cell).toInt(), ((key.top - point.y) / (pitch * .8f)).toInt())

    /** The middle of a choice, inside the popup. */
    fun center(index: Int) = Offset(pad + cell * (index % choices.columns + .5f), height - tall / 2 - pitch * (index / choices.columns))
}

internal fun Modifier.floating(shape: Shape, style: KeyboardStyle) =
    dropShadow(shape, Shadow(radius = 14.dp, color = Color.Black, offset = DpOffset(0.dp, 4.dp), alpha = style.popupShadow)).background(style.popup, shape)

@Composable
internal fun PopupLayer(board: Board) {
    val popup = board.popup
    // Almost every key shows its letter, so that popup is made once. After that it only hides and moves.
    val letter = remember { arrayOfNulls<KeyPopup>(1) }
    if (popup != null && popup.frame == null) letter[0] = popup
    letter[0]?.let { Letter(board, it, shown = popup === it) }
    if (popup?.frame != null && popup.choices != null) Accents(board, popup.choices, popup.frame, popup.chosen)
}

@Composable
private fun Letter(board: Board, popup: KeyPopup, shown: Boolean) {
    Box(
        Modifier
            .offset {
                val wide = KeyMetrics.CalloutWidth.toPx()
                val x = (popup.key.center.x - wide / 2).coerceIn(board.frame.left, (board.frame.right - wide).coerceAtLeast(board.frame.left))
                val y = popup.key.top - KeyMetrics.CalloutGap.toPx() - KeyMetrics.CalloutHeight.toPx()
                IntOffset(x.roundToInt(), y.coerceAtLeast(board.frame.top).roundToInt())
            }
            .graphicsLayer { alpha = if (shown) 1f else 0f }
            .size(KeyMetrics.CalloutWidth, KeyMetrics.CalloutHeight)
            .floating(RoundedCornerShape(KeyMetrics.CalloutRadius), board.style)
            .clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) { KeyLabel(popup.label, board.style.label, KeyMetrics.CalloutSize, raised = true) }
}

@Composable
private fun Accents(board: Board, choices: Choices, frame: ChoiceFrame, chosen: Int) {
    val style = board.style
    val density = LocalDensity.current
    val (wide, tall, cell) = with(density) { Triple(frame.width.toDp(), frame.height.toDp(), frame.cell.toDp()) }
    val high = (KeyMetrics.CalloutHeight - KeyMetrics.AccentPadding * 2).coerceAtMost(with(density) { frame.pitch.toDp() })
    Box(
        Modifier
            .offset { IntOffset(frame.left.roundToInt(), frame.top.roundToInt()) }
            .size(wide, tall)
            .floating(RoundedCornerShape(KeyMetrics.AccentRadius), style)
            .clearAndSetSemantics {},
    ) {
        choices.items.forEachIndexed { index, item ->
            Box(
                Modifier
                    .offset {
                        val center = frame.center(index)
                        IntOffset((center.x - cell.toPx() / 2).roundToInt(), (center.y - high.toPx() / 2).roundToInt())
                    }
                    .size(cell, high)
                    .background(if (index == chosen) style.action else Color.Transparent, RoundedCornerShape(KeyMetrics.AccentPick)),
                contentAlignment = Alignment.Center,
            ) { KeyLabel(item, if (index == chosen) style.onAction else style.label, KeyMetrics.AccentSize, raised = true) }
        }
    }
}

/** What a hold on the emoji key offers: rows of text, then the three one-handed layouts side by side. */
@Stable
internal class KeyMenu(val rows: List<Pair<String, () -> Unit>>, private val hand: (OneHanded) -> Unit) {
    /** The row under the finger; the layouts count on after the rows. */
    var at by mutableIntStateOf(-1)

    /** The finger that opened the menu is still down. */
    var held by mutableStateOf(true)
    var frame = Rect.Zero

    fun find(point: Offset, density: Density): Int = with(density) {
        if (!frame.contains(point)) return -1
        val pad = KeyMetrics.MenuPadding.toPx()
        val row = floor((point.y - frame.top - pad) / ((frame.height - pad * 2) / (rows.size + 1))).toInt()
        if (row < rows.size) return row.coerceAtLeast(0)
        rows.size + ((point.x - frame.left) / (frame.width / Hands.size)).toInt().coerceIn(Hands.indices)
    }

    fun run(index: Int) {
        if (index in rows.indices) rows[index].second() else Hands.getOrNull(index - rows.size)?.let(hand)
    }

    companion object {
        val Hands = listOf(OneHanded.Left, OneHanded.Off, OneHanded.Right)
    }
}

private const val NAMED_KEYBOARDS = 2

internal fun keyMenu(board: Board, openSettings: () -> Unit, hand: (OneHanded) -> Unit): KeyMenu {
    val others = board.actions.otherKeyboards()
    val rows = buildList {
        add("Keyboard Settings" to openSettings)
        if (others.size <= NAMED_KEYBOARDS) others.forEach { add(it.name to { board.actions.switchTo(it) }) }
        else add("Switch Keyboard" to board.actions.showKeyboardPicker)
    }
    return KeyMenu(rows, hand)
}

/** A finger that opened the menu can slide to a row and lift there. Lifting anywhere else leaves the menu open. */
internal suspend fun AwaitPointerEventScope.trackMenu(board: Board, menu: KeyMenu, touch: KeyTouch, id: PointerId) {
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == id }
        change?.consume()
        val next = if (change == null) -1 else menu.find(touch.cell.topLeft + change.position, this)
        if (next != menu.at) {
            menu.at = next
            if (next >= 0) board.feedback.step()
        }
        if (change == null || !change.pressed) break
    }
    menu.held = false
    if (menu.at >= 0) {
        board.menu = null
        menu.run(menu.at)
    }
}

@Composable
internal fun BoxScope.MenuLayer(board: Board, hand: OneHanded) {
    val menu = board.menu ?: return
    val style = board.style
    val grow = remember(menu) { Animatable(0f) }
    LaunchedEffect(menu) { grow.animateTo(1f, tween(160)) }
    val taps = Modifier.pointerInput(menu) {
        awaitEachGesture {
            val down = awaitFirstDown()
            down.consume()
            menu.at = menu.find(down.position, this)
            while (true) {
                val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                change.consume()
                menu.at = menu.find(change.position, this)
                if (!change.pressed) break
            }
            board.menu = null
            if (menu.at >= 0) {
                board.feedback.key()
                menu.run(menu.at)
            }
        }
    }
    val density = LocalDensity.current
    // The menu ends right above the bottom row. On a low keyboard its rows shrink to fit over it.
    val bottom = with(density) { board.keys.bottom.toDp() } - KeyMetrics.BottomInset - board.metrics.rowHeight + board.metrics.rowGap / 2 - KeyMetrics.CalloutGap
    val row = ((bottom - KeyMetrics.MenuPadding * 2) / (menu.rows.size + 1)).coerceAtMost(KeyMetrics.MenuRow)
    Box(Modifier.matchParentSize().then(if (menu.held) Modifier else taps)) {
        Column(
            Modifier
                .offset(with(density) { board.keys.left.toDp() } + KeyMetrics.MenuInset, bottom - KeyMetrics.MenuPadding * 2 - row * (menu.rows.size + 1))
                .graphicsLayer {
                    alpha = grow.value
                    scaleX = .9f + .1f * grow.value
                    scaleY = scaleX
                    transformOrigin = TransformOrigin(.2f, 1f)
                }
                .width(KeyMetrics.MenuWidth)
                .floating(RoundedCornerShape(KeyMetrics.MenuRadius), style)
                .onGloballyPositioned { menu.frame = it.boundsInRoot() }
                .padding(vertical = KeyMetrics.MenuPadding),
        ) {
            menu.rows.forEachIndexed { index, (title, _) ->
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(row)
                        .actionSemantics(title, true) { board.menu = null; menu.run(index) }
                        .padding(horizontal = 10.dp)
                        .background(if (menu.at == index) style.picked else Color.Transparent, CircleShape)
                        .padding(horizontal = 17.dp),
                    contentAlignment = Alignment.CenterStart,
                ) { Text(title, color = style.label, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
            Row(Modifier.fillMaxWidth().height(row).padding(horizontal = 4.dp)) {
                KeyMenu.Hands.forEachIndexed { index, side ->
                    val at = menu.rows.size + index
                    val shown = if (menu.at >= menu.rows.size) menu.at == at else side == hand
                    Box(
                        Modifier.weight(1f).height(row).actionSemantics(side.spoken, true) { board.menu = null; menu.run(at) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Box(Modifier.size(64.dp, row.coerceAtMost(39.dp)).background(if (shown) style.picked else Color.Transparent, CircleShape), contentAlignment = Alignment.Center) {
                            HandIcon(side, style.label)
                        }
                    }
                }
            }
        }
    }
}

private val OneHanded.spoken: String
    get() = when (this) {
        OneHanded.Off -> "Full width keyboard"
        OneHanded.Left -> "Keyboard at the left"
        OneHanded.Right -> "Keyboard at the right"
    }

/** Apple's three small keyboards: whole, or pushed to one side with an arrow in the free space. */
@Composable
internal fun HandIcon(side: OneHanded, color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier.size(32.dp, 20.dp)) {
        val line = 1.7.dp.toPx()
        val free = if (side == OneHanded.Off) 0f else 8.dp.toPx()
        val left = 5.dp.toPx() + if (side == OneHanded.Right) free else 0f
        val right = size.width - 5.dp.toPx() - if (side == OneHanded.Left) free else 0f
        drawRoundRect(color, Offset(line / 2, line / 2), Size(size.width - line, size.height - line), CornerRadius(4.dp.toPx()), Stroke(line))
        val dot = 2.dp.toPx()
        val keys = if (side == OneHanded.Off) 6 else 4
        for (row in 0..1) for (key in 0 until keys) {
            drawRect(color, Offset(left + (right - left - dot) * key / (keys - 1), 5.dp.toPx() + row * 4.dp.toPx()), Size(dot, dot))
        }
        drawRect(color, Offset(left + dot * 1.6f, 13.dp.toPx()), Size(right - left - dot * 3.2f, dot))
        if (side == OneHanded.Off) return@Canvas
        val tip = if (side == OneHanded.Left) right + 3.dp.toPx() else left - 3.dp.toPx()
        val back = tip + 5.dp.toPx() * if (side == OneHanded.Left) 1 else -1
        drawPath(
            Path().apply {
                moveTo(tip, size.height / 2)
                lineTo(back, size.height / 2 - 4.dp.toPx())
                lineTo(back, size.height / 2 + 4.dp.toPx())
                close()
            },
            color,
        )
    }
}
