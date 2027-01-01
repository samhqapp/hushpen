package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.animateIntOffsetAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.appleFling
import com.mandalsuraj.hushpen.ui.edgeFade
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

private val SlotWidth = 44.dp

/** Tools spread over the bar, but never this far apart. */
private val WidestSlot = 72.dp
private val WidestPadSlot = 180.dp

/** From either end of the tools to the middle of the gear or the voice pill beside them. */
private val EndReach = 30.dp
private val TrayRow = 56.dp
private const val TRAY_COLUMNS = 4
private const val SAVE_MS = 1_000L

/** The bar with [item] in the slot at [index], or without it when the finger is outside the bar. */
internal fun List<ToolbarItem>.placed(item: ToolbarItem, index: Int?): List<ToolbarItem> {
    val rest = this - item
    return if (index == null) rest else rest.toMutableList().apply { add(index.coerceIn(0, rest.size), item) }
}

/** Moves tools between the bar and the tray under it. Every place is in the root of the keyboard. */
@Stable
internal class ToolDrag(private val scope: CoroutineScope) {
    /** The tool under the finger, or gliding to its place after the finger lifted. */
    var item by mutableStateOf<ToolbarItem?>(null)
        private set
    var at by mutableStateOf(Offset.Zero)
        private set

    /** The bar as it will be. It stays after the drop until the saved order has caught up. */
    var order by mutableStateOf<List<ToolbarItem>?>(null)
        private set
    var pressed by mutableStateOf<ToolbarItem?>(null)

    /** The quick settings are open: every tool shows at once and a finger drags without a hold. */
    var editing by mutableStateOf(false)
    var bar = Rect.Zero
    var slot = 1f

    /** The room before the first tool. Few tools stand in the middle of the bar. */
    var lead = 0f
    private val places = mutableMapOf<ToolbarItem, LayoutCoordinates>()
    private var owner: PointerId? = null

    fun place(item: ToolbarItem, coordinates: LayoutCoordinates) {
        places[item] = coordinates
    }

    fun forget(item: ToolbarItem, coordinates: LayoutCoordinates?) {
        if (places[item] === coordinates) places.remove(item)
    }

    fun find(point: Offset): ToolbarItem? = places.entries.firstOrNull { (_, place) -> bounds(place).contains(point) }?.key

    fun begin(pointer: PointerId, item: ToolbarItem, pins: List<ToolbarItem>, at: Offset): Boolean {
        if (owner != null || this.item != null) return false
        owner = pointer
        order = pins
        this.at = at
        this.item = item
        return true
    }

    fun move(pointer: PointerId, to: Offset, reach: Float = 0f) {
        val moved = item ?: return
        if (owner != pointer) return
        at = to
        val inside = bar.inflate(reach).contains(to)
        order = order.orEmpty().placed(moved, if (inside) ((to.x - bar.left - lead) / slot).toInt() else null)
    }

    /** Ends the drag and returns the new bar. The tool glides from the finger to its place. */
    fun drop(pointer: PointerId): List<ToolbarItem>? {
        val moved = item ?: return null
        val pins = order ?: return null
        if (owner != pointer) return null
        owner = null
        val index = pins.indexOf(moved)
        val target = if (index >= 0) Offset(bar.left + lead + slot * (index + .5f), bar.center.y) else places[moved]?.let(::bounds)?.takeIf { it.width > 0 }?.center
        scope.launch {
            if (target != null) {
                animate(Offset.VectorConverter, at, target, animationSpec = tween(180)) { value, _ -> at = value }
            }
            item = null
        }
        return pins
    }

    fun cancel(pointer: PointerId) {
        if (owner != pointer) return
        owner = null
        item = null
        order = null
    }

    fun settled() {
        if (item == null) order = null
    }

    private fun bounds(place: LayoutCoordinates) = if (place.isAttached) place.boundsInRoot() else Rect.Zero
}

internal fun ToolbarItem.enabled(state: KeyboardState): Boolean = when (this) {
    ToolbarItem.Undo -> state.canUndo || state.changed
    ToolbarItem.Redo -> state.undone
    ToolbarItem.Edit -> state.hasSelection && state.canDictate
    ToolbarItem.ReadAloud -> state.canSpeak && (state.speaking || state.hasSelection && state.canDictate)
    else -> true
}

/** With text selected, the cleanup tool cleans that text. Otherwise it shows the presets, and closes them again. */
internal fun cleansSelection(state: KeyboardState, panel: Panel) = state.hasSelection && state.canDictate && panel != Panel.Presets

/** A tap on this tool would be lost while a cancelled cleanup stops, so the tool waits. */
internal fun ToolbarItem.waits(state: KeyboardState, panel: Panel): Boolean = state.cancelling && when (this) {
    ToolbarItem.Edit -> enabled(state)
    ToolbarItem.Presets -> cleansSelection(state, panel)
    else -> false
}

internal fun ToolbarItem.active(state: KeyboardState, panel: Panel): Boolean = when (this) {
    ToolbarItem.ReadAloud -> state.speaking
    ToolbarItem.Clipboard -> panel == Panel.Clipboard
    ToolbarItem.Presets -> panel == Panel.Presets
    ToolbarItem.Language -> panel == Panel.Language
    else -> false
}

/**
 * Taps, holds and drags for every tool, in the bar and in the tray. One listener around both, so a
 * drag goes on while the tools under it change places. A sideways swipe scrolls the closed bar.
 */
internal fun Modifier.toolTouch(
    board: Board,
    drag: ToolDrag,
    pins: () -> List<ToolbarItem>,
    enabled: (ToolbarItem) -> Boolean,
    edit: () -> Unit,
    run: (ToolbarItem) -> Unit,
    save: (List<ToolbarItem>) -> Unit,
): Modifier = pointerInput(board, drag) {
    awaitEachGesture {
        val down = awaitFirstDown()
        val item = drag.find(down.position) ?: return@awaitEachGesture
        drag.pressed = item
        try {
            val start = withTimeoutOrNull(board.prefs.longPressMs.toLong()) { awaitTapOrMove(down.id, down.position, drag.editing) }
            when {
                start == ToolStart.Tap -> if (enabled(item)) {
                    board.flush()
                    board.feedback.key()
                    run(item)
                }
                start == ToolStart.Lost || start == ToolStart.Move && !drag.editing -> Unit
                drag.begin(down.id, item, pins(), down.position) -> {
                    drag.pressed = null
                    board.flush()
                    board.feedback.longPress()
                    if (!drag.editing) edit()
                    val done = follow(drag, down.id)
                    if (done) drag.drop(down.id)?.let(save) else drag.cancel(down.id)
                }
            }
        } finally {
            drag.pressed = null
            drag.cancel(down.id)
        }
    }
}

private enum class ToolStart { Tap, Move, Lost }

/** With [grab] this sees the finger before the panel does, so moving a tool up to the bar does not scroll the panel. */
private suspend fun AwaitPointerEventScope.awaitTapOrMove(id: PointerId, from: Offset, grab: Boolean): ToolStart {
    while (true) {
        val change = awaitPointerEvent(if (grab) PointerEventPass.Initial else PointerEventPass.Main).changes.firstOrNull { it.id == id } ?: return ToolStart.Lost
        if (change.isConsumed) return ToolStart.Lost
        if (!change.pressed) {
            change.consume()
            return ToolStart.Tap
        }
        if ((change.position - from).getDistance() > viewConfiguration.touchSlop) {
            if (grab) change.consume()
            return ToolStart.Move
        }
    }
}

/** The first pass comes before any scroll container, so nothing else can take the finger. */
private suspend fun AwaitPointerEventScope.follow(drag: ToolDrag, id: PointerId): Boolean {
    var last = drag.pressed
    while (true) {
        val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == id } ?: return false
        val cancelled = change.isConsumed
        change.consume()
        drag.move(id, change.position, 8.dp.toPx())
        last = drag.item ?: last
        if (!change.pressed) return !cancelled && last != null
    }
}

/** The tools of the bar, spread evenly over it. When there are too many they are 44 wide and scroll; with the quick settings open they all fit. */
@Composable
internal fun ToolStrip(
    state: KeyboardState,
    model: KeyboardViewModel,
    board: Board,
    drag: ToolDrag,
    pins: List<ToolbarItem>,
    panel: Panel,
    run: (ToolbarItem) -> Unit,
    modifier: Modifier,
) {
    val shown = drag.order ?: pins
    val density = LocalDensity.current
    LaunchedEffect(pins, drag.order, drag.item) {
        if (drag.order == null || drag.item != null) return@LaunchedEffect
        // The save takes a moment. If it fails, the old order comes back.
        if (drag.order != pins) delay(SAVE_MS)
        drag.settled()
    }
    BoxWithConstraints(modifier.onGloballyPositioned { drag.bar = it.boundsInRoot() }) {
        // The gear and the voice pill count as neighbors, so the icons at both ends are as far from them as from each other.
        val share = minOf(maxWidth / shown.size.coerceAtLeast(1), (maxWidth + EndReach * 2) / (shown.size + 1)).coerceAtMost(if (board.metrics.pad == null) WidestSlot else WidestPadSlot)
        val slot = if (drag.editing) share else share.coerceAtLeast(SlotWidth)
        val lead = ((maxWidth - slot * shown.size) / 2).coerceAtLeast(0.dp)
        val tall = maxHeight
        SideEffect {
            drag.slot = with(density) { slot.toPx() }
            drag.lead = with(density) { lead.toPx() }
        }
        val scroll = rememberScrollState()
        LaunchedEffect(drag.editing) { if (drag.editing) scroll.scrollTo(0) }
        Box(Modifier.edgeFade(scroll, vertical = false).horizontalScroll(scroll, enabled = !drag.editing, flingBehavior = appleFling())) {
            Box(Modifier.padding(start = lead).size(slot * shown.size, tall)) {
                shown.forEachIndexed { index, item ->
                    key(item) { Tool(state, model, board, drag, item, true, panel, IntOffset(index, 0), slot, tall, run) }
                }
            }
        }
    }
}

/** Under the bar while the quick settings are open: the tools that are not in the bar. Drag them in or out. On a [wide] board they fit in one row. */
@Composable
internal fun ToolTray(state: KeyboardState, model: KeyboardViewModel, board: Board, drag: ToolDrag, pins: List<ToolbarItem>, wide: Boolean, run: (ToolbarItem) -> Unit) {
    val style = board.style
    val rest = ToolbarItem.entries - (drag.order ?: pins).toSet()
    // Both follow the saved bar, so nothing moves under a finger that is still dragging.
    val saved = ToolbarItem.entries.size - pins.size
    val columns = if (wide) saved.coerceAtLeast(TRAY_COLUMNS) else TRAY_COLUMNS
    val rows = ((saved + columns - 1) / columns).coerceAtLeast(1)
    val height by animateFloatAsState(TrayRow.value * rows, spring(stiffness = 500f), label = "tray")
    Column(
        Modifier.fillMaxWidth().background(style.controls.item, RoundedCornerShape(22.dp)).padding(horizontal = 6.dp, vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        BoxWithConstraints(Modifier.fillMaxWidth().height(height.dp), contentAlignment = Alignment.Center) {
            val width = maxWidth / columns
            if (rest.isEmpty()) Text("Drag a tool here to take it out of the bar", color = style.controls.secondary, fontSize = 13.sp)
            Box(Modifier.matchParentSize()) {
                rest.forEachIndexed { index, item ->
                    key(item) { Tool(state, model, board, drag, item, false, Panel.Quick, IntOffset(index % columns, index / columns), width, TrayRow, run) }
                }
            }
        }
        Text(
            "Drag tools into the bar or out of it", color = style.controls.secondary, fontSize = 11.sp, lineHeight = 14.sp,
            modifier = Modifier.padding(top = 2.dp, bottom = 2.dp).alpha(if (rest.isEmpty()) 0f else 1f),
        )
    }
}

@Composable
private fun Tool(
    state: KeyboardState,
    model: KeyboardViewModel,
    board: Board,
    drag: ToolDrag,
    item: ToolbarItem,
    inBar: Boolean,
    panel: Panel,
    cell: IntOffset,
    width: Dp,
    height: Dp,
    run: (ToolbarItem) -> Unit,
) {
    val style = board.style
    val density = LocalDensity.current
    val enabled = item.enabled(state)
    val active = inBar && item.active(state, panel)
    val target = with(density) { IntOffset((width * cell.x).roundToPx(), (height * cell.y).roundToPx()) }
    val at by animateIntOffsetAsState(target, spring(dampingRatio = .85f, stiffness = 500f), label = "tool")
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    DisposableEffect(drag, item) { onDispose { drag.forget(item, place[0]) } }
    val reads = item == ToolbarItem.ReadAloud && state.speaking
    val heard by model.voiceHeard.collectAsState()
    val held = item.waits(state, panel)
    val waits = held || reads && !heard
    val icon = if (reads) R.drawable.f7_stop_fill else item.icon
    val title = when {
        reads -> "Stop Reading"
        item == ToolbarItem.Presets && cleansSelection(state, panel) -> "Clean Up Selected Text"
        else -> item.label
    }
    Column(
        Modifier
            .offset { at }
            .size(width, height)
            .onGloballyPositioned {
                place[0] = it
                drag.place(item, it)
            }
            .clearAndSetSemantics {
                contentDescription = title
                role = Role.Button
                stateDescription = if (held) WAITS_FOR_CLEANUP else if (waits) "Loading the voice" else if (inBar) "In the bar" else "Not in the bar"
                if (enabled && !held) onClick { run(item); true } else disabled()
                customActions = barActions(model, item, inBar)
            }
            .graphicsLayer { alpha = if (drag.item == item) 0f else 1f }
            // However far apart the tools of the bar are, a pressed one is as big as the gear.
            .then(if (inBar) Modifier.wrapContentWidth().width(minOf(width, SlotWidth)) else Modifier.padding(1.dp))
            .fillMaxHeight()
            .background(if (drag.pressed == item) style.functionPressed else Color.Transparent, RoundedCornerShape(KeyMetrics.Radius)),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(
            painterResource(icon), contentDescription = null, tint = if (waits) style.waiting else if (active) style.tint else style.icon,
            modifier = Modifier.size(23.dp).alpha(if (enabled || !inBar) 1f else .3f).shimmer(waits, style.shimmer),
        )
        if (!inBar) Text(item.short, color = style.label, fontSize = 11.sp, lineHeight = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
    }
}

private fun barActions(model: KeyboardViewModel, item: ToolbarItem, inBar: Boolean): List<CustomAccessibilityAction> {
    fun action(label: String, change: (KeyboardPrefs) -> KeyboardPrefs) = CustomAccessibilityAction(label) {
        model.update(change)
        true
    }
    if (!inBar) return listOf(action("Add to the bar") { it.togglePin(item) })
    return listOf(
        action("Remove from the bar") { it.togglePin(item) },
        action("Move left") { it.movePin(item, -1) },
        action("Move right") { it.movePin(item, 1) },
    )
}

/** The tool under the finger, lifted a little so the finger does not cover it. */
@Composable
internal fun DragLayer(drag: ToolDrag, board: Board) {
    val item = drag.item ?: return
    val style = board.style
    val lift by animateFloatAsState(1f, tween(120), label = "lift")
    Box(
        Modifier
            .offset {
                val half = 24.dp.toPx()
                IntOffset((drag.at.x - half).roundToInt(), (drag.at.y - half * (1f + .5f * lift)).coerceAtLeast(0f).roundToInt())
            }
            .size(48.dp)
            .floating(RoundedCornerShape(15.dp), style)
            .clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) { Icon(painterResource(item.icon), contentDescription = null, tint = style.tint, modifier = Modifier.size(25.dp)) }
}
