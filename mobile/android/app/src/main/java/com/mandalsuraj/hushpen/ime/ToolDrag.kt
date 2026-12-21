package com.mandalsuraj.hushpen.ime

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import com.mandalsuraj.hushpen.R
import kotlin.math.roundToInt

internal data class PinSlot(val item: ToolbarItem, val left: Float, val right: Float) {
    val center: Float get() = (left + right) / 2
}

internal data class PinDrop(val inside: Boolean, val fromBar: Boolean, val slots: List<PinSlot>, val x: Float, val rtl: Boolean = false) {
    fun apply(pins: List<ToolbarItem>, item: ToolbarItem): List<ToolbarItem> {
        if (!inside) return if (fromBar) pins - item else pins
        val rest = pins - item
        val shown = shown(rest)
        val next = next(shown)
        val index = when {
            next != null -> rest.indexOf(next.item)
            shown.isNotEmpty() -> rest.indexOf(shown.last().item) + 1
            else -> rest.size
        }
        return rest.toMutableList().apply { add(index, item) }
    }

    fun marker(pins: List<ToolbarItem>, item: ToolbarItem): Float {
        val shown = shown(pins - item)
        val next = next(shown)
        return when {
            next != null -> if (rtl) next.right else next.left
            shown.isNotEmpty() -> if (rtl) shown.last().left else shown.last().right
            else -> x
        }
    }

    private fun shown(rest: List<ToolbarItem>) = rest.mapNotNull { pin -> slots.firstOrNull { it.item == pin } }

    private fun next(shown: List<PinSlot>) = shown.firstOrNull { if (rtl) it.center < x else it.center > x }
}

@Stable
internal class ToolDrag {
    var item by mutableStateOf<ToolbarItem?>(null)
        private set
    var at by mutableStateOf(Offset.Zero)
        private set
    var fromBar = false
        private set
    var rtl = false
    var root: LayoutCoordinates? = null
    var strip: LayoutCoordinates? = null
    var viewport: LayoutCoordinates? = null
    private val places = mutableMapOf<ToolbarItem, LayoutCoordinates>()
    private var owner: PointerId? = null

    val over: Boolean get() = item != null && bounds(strip).contains(at)

    fun place(item: ToolbarItem, coordinates: LayoutCoordinates) {
        places[item] = coordinates
    }

    fun forget(item: ToolbarItem) {
        places.remove(item)
    }

    fun begin(pointer: PointerId, item: ToolbarItem, fromBar: Boolean, at: Offset): Boolean {
        if (owner != null) return false
        owner = pointer
        this.fromBar = fromBar
        this.at = at
        this.item = item
        return true
    }

    fun move(pointer: PointerId, to: Offset) {
        if (owner == pointer) at = to
    }

    fun release(pointer: PointerId, to: Offset): PinDrop? {
        if (owner != pointer) return null
        at = to
        return drop()
    }

    fun end(pointer: PointerId) {
        if (owner != pointer) return
        owner = null
        item = null
    }

    fun drop(): PinDrop {
        val window = bounds(viewport)
        val slots = places.map { (item, place) -> bounds(place).let { PinSlot(item, it.left, it.right) } }
            .filter { it.right > it.left && it.center >= window.left && it.center <= window.right }
        return PinDrop(over, fromBar, slots, at.x, rtl)
    }

    fun local(origin: LayoutCoordinates?): Offset = at - bounds(origin).topLeft

    private fun bounds(coordinates: LayoutCoordinates?): Rect =
        if (coordinates == null || !coordinates.isAttached) Rect.Zero else Rect(coordinates.positionInRoot(), coordinates.size.toSize())
}

internal fun ToolbarItem.enabled(state: KeyboardState): Boolean = when (this) {
    ToolbarItem.Undo -> state.canUndo
    ToolbarItem.Edit -> state.hasSelection && state.canDictate
    ToolbarItem.ReadAloud -> state.canSpeak && (state.hasSelection || state.speaking)
    else -> true
}

internal fun ToolbarItem.active(state: KeyboardState, panel: Panel): Boolean = when (this) {
    ToolbarItem.Undo -> state.canUndo
    ToolbarItem.ReadAloud -> state.canSpeak && state.speaking
    ToolbarItem.Clipboard -> panel == Panel.Clipboard
    ToolbarItem.Presets -> panel == Panel.Presets
    ToolbarItem.Language -> panel == Panel.Language
    ToolbarItem.QuickSettings -> panel == Panel.Quick
    ToolbarItem.Emoji -> panel == Panel.Emoji
    else -> false
}

@Composable
internal fun ToolTouch(
    board: Board,
    model: KeyboardViewModel,
    drag: ToolDrag,
    item: ToolbarItem,
    label: String,
    fromBar: Boolean,
    pinned: Boolean,
    enabled: Boolean,
    modifier: Modifier,
    onClick: () -> Unit,
    content: @Composable BoxScope.(pressed: Boolean) -> Unit,
) {
    val active by rememberUpdatedState(enabled)
    val click by rememberUpdatedState(onClick)
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    var pressed by remember { mutableStateOf(false) }
    if (fromBar) DisposableEffect(drag, item) { onDispose { drag.forget(item) } }
    Box(
        modifier
            .onGloballyPositioned {
                place[0] = it
                if (fromBar) drag.place(item, it)
            }
            .clearAndSetSemantics {
                contentDescription = label
                role = Role.Button
                if (!fromBar) stateDescription = if (pinned) "Pinned" else "Not pinned"
                if (enabled) {
                    onClick {
                        click()
                        true
                    }
                } else {
                    disabled()
                }
                customActions = pinActions(model, item, pinned)
            }
            .pointerInput(board, model, drag, item, fromBar) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    pressed = true
                    try {
                        val tapped = withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitStillTap(down, viewConfiguration.touchSlop) }
                        if (tapped == true && active) {
                            board.flush()
                            board.feedback.key()
                            click()
                        } else if (tapped == null) {
                            val drop = dragTool(board, drag, item, fromBar, down) { place[0] }
                            if (drop != null) model.update { it.copy(pins = drop.apply(it.pins, item)) }
                        }
                    } finally {
                        pressed = false
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) { content(pressed) }
}

private fun pinActions(model: KeyboardViewModel, item: ToolbarItem, pinned: Boolean): List<CustomAccessibilityAction> {
    fun action(label: String, change: (KeyboardPrefs) -> KeyboardPrefs) = CustomAccessibilityAction(label) {
        model.update(change)
        true
    }
    if (!pinned) return listOf(action("Pin ${item.label}") { it.togglePin(item) })
    return listOf(
        action("Unpin ${item.label}") { it.togglePin(item) },
        action("Move ${item.label} earlier") { it.movePin(item, -1) },
        action("Move ${item.label} later") { it.movePin(item, 1) },
    )
}

private suspend fun AwaitPointerEventScope.awaitStillTap(down: PointerInputChange, slop: Float): Boolean {
    while (true) {
        val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: return false
        if (!change.pressed) {
            val real = !change.isConsumed
            change.consume()
            return real
        }
        if (change.isConsumed || (change.position - down.position).getDistance() > slop) return false
    }
}

private suspend fun AwaitPointerEventScope.dragTool(
    board: Board,
    drag: ToolDrag,
    item: ToolbarItem,
    fromBar: Boolean,
    down: PointerInputChange,
    place: () -> LayoutCoordinates?,
): PinDrop? {
    fun inRoot(position: Offset) = place()?.takeIf { it.isAttached }?.localToRoot(position)
    val start = inRoot(down.position) ?: return null
    val id: PointerId = down.id
    if (!drag.begin(id, item, fromBar, start)) return null
    try {
        board.flush()
        board.feedback.longPress()
        while (true) {
            val change = awaitPointerEvent().changes.firstOrNull { it.id == id } ?: return null
            val cancelled = change.isConsumed
            change.consume()
            val position = inRoot(change.position) ?: return null
            if (change.pressed) {
                drag.move(id, position)
            } else {
                return if (cancelled) null else drag.release(id, position)
            }
        }
    } finally {
        drag.end(id)
    }
}

internal fun Modifier.dropTarget(drag: ToolDrag, pins: List<ToolbarItem>, style: KeyboardStyle): Modifier =
    onGloballyPositioned { drag.strip = it }.drawWithContent {
        val item = drag.item
        val over = item != null && drag.over
        if (over) drawRoundRect(style.function.copy(alpha = .55f), cornerRadius = CornerRadius(size.height / 2))
        drawContent()
        if (item != null && over) {
            val drop = drag.drop()
            val width = 3.dp.toPx()
            val height = 28.dp.toPx()
            val x = (drag.local(drag.strip).x + drop.marker(pins, item) - drop.x - width / 2).coerceIn(0f, (size.width - width).coerceAtLeast(0f))
            drawRoundRect(style.action, Offset(x, (size.height - height) / 2), Size(width, height), CornerRadius(width / 2))
        }
    }

internal fun BoxScope.ghostPlace(drag: ToolDrag): Modifier = Modifier
    .align(AbsoluteAlignment.TopLeft)
    .absoluteOffset {
        val half = 24.dp.toPx()
        val local = drag.local(drag.root)
        IntOffset((local.x - half).roundToInt(), (local.y - half * 1.6f).coerceAtLeast(0f).roundToInt())
    }

@Composable
internal fun BoxScope.DragLayer(drag: ToolDrag, board: Board) {
    val item = drag.item ?: return
    val style = board.style
    val removing by remember(drag) { derivedStateOf { drag.fromBar && !drag.over } }
    Box(
        ghostPlace(drag)
            .size(48.dp)
            .shadow(8.dp, CircleShape)
            .background(if (removing) style.error else style.popup, CircleShape)
            .clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) {
        val painter = if (removing) painterResource(R.drawable.ms_close) else item.painter()
        Icon(painter, contentDescription = null, tint = if (removing) style.onAction else style.action, modifier = Modifier.size(22.dp))
    }
}
