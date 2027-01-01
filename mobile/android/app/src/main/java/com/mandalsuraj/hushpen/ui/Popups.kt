package com.mandalsuraj.hushpen.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.dropShadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.shadow.Shadow
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionOnScreen
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.graphics.drawable.toDrawable
import androidx.core.view.WindowCompat
import com.mandalsuraj.hushpen.R
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** The control a menu or popover opens from. It is asked for its place only when something opens. */
class Anchor {
    internal var place: LayoutCoordinates? = null
    internal val bounds get() = place?.takeIf { it.isAttached }?.let { Rect(it.positionOnScreen(), it.size.toSize()) } ?: Rect.Zero
}

fun Modifier.anchor(anchor: Anchor) = onPlaced { anchor.place = it }

/** The questions that are open now. */
private var questions by mutableIntStateOf(0)

/** The blue of a page's controls. As Apple's, it turns gray while a question is open. */
@Composable
fun controlTint(): Color = animateColorAsState(with(LocalIos.current) { if (questions > 0) asleep else tint }, label = "tint").value

/**
 * A see-through window over the whole app. Menus, popovers and alerts draw their card in it, so a card can sit anywhere
 * and its shadow is never cut. [card] gets 0 to 1 while it opens and the place of this window on the screen.
 */
@Composable
private fun Overlay(open: Boolean, asks: Boolean, dimmed: Boolean, onOutside: () -> Unit, onBack: () -> Unit, card: @Composable BoxScope.(shown: () -> Float, origin: Offset) -> Unit) {
    val state = remember { MutableTransitionState(false) }
    state.targetState = open
    if (!open && !state.currentState) return
    if (asks) DisposableEffect(open) {
        if (open) questions++
        onDispose { if (open) questions-- }
    }
    // A turn of the screen moves the control that a card points at. It counts as a tap outside.
    val window = LocalWindowInfo.current.containerSize
    val first = remember { window }
    LaunchedEffect(window) { if (window != first) onOutside() }
    val ios = LocalIos.current
    Dialog(onBack, DialogProperties(dismissOnClickOutside = false, usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val view = LocalView.current
        SideEffect {
            val window = (view.parent as? DialogWindowProvider)?.window ?: return@SideEffect
            window.setDimAmount(0f)
            window.setWindowAnimations(0)
            window.isNavigationBarContrastEnforced = false
            WindowCompat.getInsetsController(window, view).run {
                isAppearanceLightStatusBars = !ios.dark
                isAppearanceLightNavigationBars = !ios.dark
            }
        }
        val shown = rememberTransition(state, label = "overlay").animateFloat({ if (targetState) spring(dampingRatio = .82f, stiffness = 520f) else tween(170) }, label = "shown") { if (it) 1f else 0f }
        var origin by remember { mutableStateOf(Offset.Zero) }
        Box(
            Modifier
                .fillMaxSize()
                .onPlaced { origin = it.positionOnScreen() }
                .drawBehind { if (dimmed) drawRect(ios.dim, alpha = shown.value.coerceIn(0f, 1f)) }
                .pointerInput(onOutside) { detectTapGestures { onOutside() } },
        ) { card({ shown.value }, origin) }
    }
}

private fun Modifier.card(shape: Shape, fill: Color, edge: Color) = this
    .dropShadow(shape, Shadow(radius = 40.dp, color = Color.Black.copy(alpha = .18f), offset = DpOffset(0.dp, 10.dp)))
    .clip(shape)
    .background(fill)
    .border(.5.dp, edge, shape)
    // A tap on the card itself must not count as a tap outside.
    .pointerInput(Unit) { detectTapGestures { } }

class MenuItem(val label: String, val icon: Int? = null, val checked: Boolean = false, val destructive: Boolean = false, val onPick: () -> Unit)

internal fun menuConstraints(bounds: Constraints, margin: Int) = Constraints(
    maxWidth = if (bounds.hasBoundedWidth) (bounds.maxWidth - margin * 2).coerceAtLeast(0) else Constraints.Infinity,
    maxHeight = if (bounds.hasBoundedHeight) (bounds.maxHeight - margin * 2).coerceAtLeast(0) else Constraints.Infinity,
)

/** Apple's menu: it grows out of the control that opened it and lies over it. */
@Composable
fun IosMenu(open: Boolean, anchor: Anchor, items: List<MenuItem>, onClose: () -> Unit) = Overlay(open, asks = false, dimmed = false, onOutside = onClose, onBack = onClose) { shown, origin ->
    val ios = LocalIos.current
    val from = remember { anchor.bounds }
    val checks = items.any { it.checked }
    val icons = items.any { it.icon != null }
    // An iPad's menu is a size smaller than an iPhone's.
    val small = LocalRoom.current != Room.Phone
    var pivot by remember { mutableStateOf(TransformOrigin(1f, 0f)) }
    val scroll = rememberScrollState()
    Column(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .layout { measurable, constraints ->
                val margin = 8.dp.roundToPx()
                val body = measurable.measure(menuConstraints(constraints, margin))
                layout(constraints.maxWidth, constraints.maxHeight) {
                    val inset = coordinates?.positionOnScreen() ?: origin
                    val at = from.translate(-inset)
                    val right = at.center.x > constraints.maxWidth / 2f
                    val up = at.center.y > constraints.maxHeight / 2f
                    val x = if (right) at.right - body.width else at.left
                    val y = if (up) at.bottom - body.height else at.top
                    pivot = TransformOrigin(if (right) 1f else 0f, if (up) 1f else 0f)
                    body.place(
                        x.roundToInt().coerceIn(margin, (constraints.maxWidth - body.width - margin).coerceAtLeast(margin)),
                        y.roundToInt().coerceIn(margin, (constraints.maxHeight - body.height - margin).coerceAtLeast(margin)),
                    )
                }
            }
            .graphicsLayer {
                val part = shown()
                transformOrigin = pivot
                scaleX = .35f + .65f * part
                scaleY = .35f + .65f * part
                alpha = (part * 1.6f).coerceIn(0f, 1f)
            }
            // Wider only for a longer line, such as a voice with its accent, so that each choice stays on one.
            .widthIn(min = if (small) 224.dp else 250.dp)
            .width(IntrinsicSize.Max)
            .card(RoundedCornerShape(30.dp), ios.card, ios.separator)
            .edgeFade(scroll, ground = ios.card)
            .verticalScroll(scroll, flingBehavior = appleFling())
            .padding(vertical = if (small) 7.5.dp else 10.dp),
    ) {
        items.forEach { item ->
            val color = if (item.destructive) ios.red else ios.label
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = if (small) 38.dp else 42.dp)
                    .clickable(role = Role.Button) { onClose(); item.onPick() }
                    .semantics { if (checks) selected = item.checked }
                    .padding(start = 18.dp, end = 16.dp, top = 6.dp, bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (checks) Box(Modifier.width(if (small) 15.dp else 25.5.dp)) {
                    if (item.checked) Icon(
                        painterResource(R.drawable.f7_checkmark_bold), contentDescription = null, tint = color,
                        modifier = Modifier.offset(x = if (small) (-1.5).dp else 3.5.dp).size(if (small) 11.7.dp else 13.5.dp),
                    )
                }
                if (icons) Box(Modifier.width(36.dp)) { item.icon?.let { Icon(painterResource(it), contentDescription = null, tint = color, modifier = Modifier.size(22.dp)) } }
                Text(item.label, color = color, style = with(MaterialTheme.typography) { if (small) bodyMedium else bodyLarge })
            }
        }
    }
}

/** The question before something is gone for good, in a small popover that points at the control. */
@Composable
fun IosConfirm(open: Boolean, anchor: Anchor, title: String, message: String?, action: String, onConfirm: () -> Unit, onClose: () -> Unit) = Overlay(open, asks = true, dimmed = false, onOutside = onClose, onBack = onClose) { shown, origin ->
    val ios = LocalIos.current
    val from = remember { anchor.bounds }
    var tip by remember { mutableStateOf(TransformOrigin(.5f, 1f)) }
    Column(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .layout { measurable, constraints ->
                val body = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
                layout(constraints.maxWidth, constraints.maxHeight) {
                    val at = from.translate(-(coordinates?.positionOnScreen() ?: origin))
                    // The card itself keeps 8 from the screen's sides. Around it is the room of the arrow.
                    val first = 8.dp.toPx() - Bubble.Arrow.toPx()
                    val last = constraints.maxWidth - body.width - first
                    val middle = at.center.x - body.width / 2f
                    // Over the control, or under it. At a side of the screen the card stands beside it when it has room there, as Apple's does.
                    val leans = middle !in first..last
                    val left = leans && at.left - body.width >= first
                    val right = !left && leans && at.right <= last
                    val above = at.top - body.height >= first
                    val x = if (left) at.left - body.width else if (right) at.right else middle.coerceAtMost(last).coerceAtLeast(first)
                    val y = if (left || right) at.center.y - body.height / 2f else if (above) at.top - body.height else at.bottom
                    val arrow = Bubble.Arrow.toPx()
                    val top = y.coerceAtMost(constraints.maxHeight - body.height + arrow).coerceAtLeast(-arrow)
                    fun spot(center: Float, start: Float, length: Int) = (center - start).coerceAtMost(length - Bubble.Least.toPx()).coerceAtLeast(Bubble.Least.toPx()) / length
                    tip = if (left || right) TransformOrigin(if (left) 1f else 0f, spot(at.center.y, top, body.height)) else TransformOrigin(spot(at.center.x, x, body.width), if (above) 1f else 0f)
                    body.place(x.roundToInt(), top.roundToInt())
                }
            }
            .graphicsLayer {
                val part = shown()
                transformOrigin = tip
                scaleX = .5f + .5f * part
                scaleY = .5f + .5f * part
                alpha = (part * 1.6f).coerceIn(0f, 1f)
            }
            // Apple's is 240 wide on an iPhone and 288 on an iPad, whatever it says.
            .width((if (LocalRoom.current == Room.Phone) 240.dp else 288.dp) + Bubble.Arrow * 2)
            .card(Bubble(tip), ios.card, ios.separator)
            .semantics { paneTitle = title }
            .padding(Bubble.Arrow + 16.dp),
    ) {
        Question(title, message)
        Capsule(action, ios.buttonRed, Modifier.fillMaxWidth()) { onClose(); onConfirm() }
    }
}

/** The words over the buttons of a question. */
@Composable
private fun Question(title: String, message: String?) {
    Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 14.dp, end = 14.dp, top = 5.5.dp))
    if (message != null) Text(message, style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(start = 14.dp, end = 14.dp, top = 7.5.dp))
    Spacer(Modifier.height(19.5.dp))
}

/** A rounded card with Apple's little arrow. Its [tip] lies on one of the four sides, and all sides keep the same room for it. */
private data class Bubble(val tip: TransformOrigin) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline = with(density) {
        val card = Rect(Offset.Zero, size).deflate(Arrow.toPx())
        val round = 34.dp.toPx()
        val left = tip.pivotFractionX == 0f
        val right = tip.pivotFractionX == 1f
        val top = !left && !right && tip.pivotFractionY == 0f
        val beside = left || right
        val at = if (beside) size.height * tip.pivotFractionY else size.width * tip.pivotFractionX
        /** A point of the arrow: [along] from its middle and [out] of the card. */
        fun point(along: Float, out: Float): Offset {
            val step = at + Foot.toPx() * along
            val far = Arrow.toPx() * out
            return if (left) Offset(card.left - far, step) else if (right) Offset(card.right + far, step) else Offset(step, if (top) card.top - far else card.bottom + far)
        }
        // The corner next to the arrow gets smaller when the arrow comes close to it.
        val before = CornerRadius(minOf(round, at - Foot.toPx() - if (beside) card.top else card.left))
        val after = CornerRadius(minOf(round, (if (beside) card.bottom else card.right) - at - Foot.toPx()))
        val usual = CornerRadius(round)
        val body = Path().apply {
            addRoundRect(
                RoundRect(
                    card,
                    topLeft = if (left || top) before else usual,
                    topRight = if (right) before else if (top) after else usual,
                    bottomRight = if (left || top) usual else after,
                    bottomLeft = if (left) after else if (right || top) usual else before,
                ),
            )
        }
        val arrow = Path().apply {
            fun curve(by: Offset, to: Offset) = quadraticTo(by.x, by.y, to.x, to.y)
            point(-1f, 0f).let { moveTo(it.x, it.y) }
            curve(point(-.6f, 0f), point(-.3f, .6f))
            curve(point(0f, 1.12f), point(.3f, .6f))
            curve(point(.6f, 0f), point(1f, 0f))
            close()
        }
        Outline.Generic(Path().apply { op(body, arrow, PathOperation.Union) })
    }

    companion object {
        /** How far the arrow sticks out of the card. */
        val Arrow = 13.dp

        /** Half of its foot. */
        private val Foot = 19.5.dp

        /** From the end of a side, with the arrow's room, to the nearest place of the tip. */
        val Least = Arrow + Foot + 8.dp
    }
}

/** Apple's alert before something is gone for good: a dimmed page and a card in the middle. */
@Composable
fun IosAlert(open: Boolean, title: String, message: String, action: String, onConfirm: () -> Unit, onClose: () -> Unit) =
    Overlay(open, asks = true, dimmed = true, onOutside = { }, onBack = onClose) { shown, _ ->
        val ios = LocalIos.current
        Column(
            Modifier
                .align(Alignment.Center)
                .graphicsLayer {
                    val part = shown()
                    scaleX = 1.15f - .15f * part
                    scaleY = 1.15f - .15f * part
                    alpha = part.coerceIn(0f, 1f)
                }
                .padding(24.dp)
                .widthIn(max = 320.dp)
                .card(RoundedCornerShape(34.dp), ios.alert, ios.separator)
                .semantics { paneTitle = title }
                .padding(16.dp),
        ) {
            Question(title, message)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Capsule("Cancel", ios.label, Modifier.weight(1f), onClose)
                Capsule(action, ios.buttonRed, Modifier.weight(1f)) { onClose(); onConfirm() }
            }
        }
    }

@Composable
private fun Capsule(text: String, color: Color, modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier.heightIn(min = 47.dp).clip(CircleShape).background(LocalIos.current.button).clickable(role = Role.Button, onClick = onClick).padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, color = color, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis) }
}

/**
 * Apple's sheet: a card that floats 8 from the edges, with a cross at the left and, when [onDone] is there, a blue check at the right.
 * The check closes the sheet by itself, and [content] gets the same way to close it.
 */
@Composable
fun IosSheet(title: String, onClose: () -> Unit, onDone: (() -> Unit)? = null, canFinish: Boolean = true, content: @Composable ColumnScope.(close: () -> Unit) -> Unit) = Sheet(title, onClose, onDone, canFinish) { close ->
    val scroll = rememberScrollState()
    Column(
        Modifier
            .weight(1f, fill = false)
            .edgeFade(scroll, ground = LocalIos.current.page)
            .verticalScroll(scroll, flingBehavior = appleFling())
            .windowInsetsPadding(WindowInsets.navigationBars.only(WindowInsetsSides.Bottom)),
    ) { content(close) }
}

/** The same sheet for a long list: its rows are made only when they come into view, and the page stays in sight above it. */
@Composable
fun IosListSheet(title: String, onClose: () -> Unit, content: LazyListScope.() -> Unit) = Sheet(title, onClose) {
    val list = rememberLazyListState()
    val most = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() } * .85f
    LazyColumn(
        Modifier.weight(1f, fill = false).heightIn(max = most).edgeFade(list, ground = LocalIos.current.page), list,
        WindowInsets.navigationBars.only(WindowInsetsSides.Bottom).asPaddingValues(), flingBehavior = appleFling(), content = content,
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Sheet(title: String, onClose: () -> Unit, onDone: (() -> Unit)? = null, canFinish: Boolean = true, body: @Composable ColumnScope.(close: () -> Unit) -> Unit) {
    val ios = LocalIos.current
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    // Over another app's page, as when a file is shared, only Android's own band makes sure that its three buttons can be seen.
    val band = LocalActivity.current?.window?.isNavigationBarContrastEnforced == true
    // Material's own dimming ends at the keyboard, and beside its round corners the page would stay bright. The window's ground goes on behind it.
    val ground = remember(ios) { ios.dim.toArgb().toDrawable().apply { alpha = 0 } }
    val shown = state.targetValue != SheetValue.Hidden
    // It comes as slowly as Apple's. Material's sheet leaves faster than that, so the dimming leaves with it.
    val dim = animateFloatAsState(if (shown) 1f else 0f, spring(stiffness = if (shown) 400f else 1600f), label = "dim")
    fun close() {
        scope.launch { state.hide() }.invokeOnCompletion { onClose() }
    }
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = state,
        sheetMaxWidth = 594.dp,
        shape = RectangleShape,
        containerColor = Color.Transparent,
        contentColor = ios.label,
        scrimColor = Color.Transparent,
        dragHandle = null,
        // The gesture line lies on the sheet, as Apple's does. Three buttons and the keyboard stay free. An iPad's sheet floats 21 over the edge.
        contentWindowInsets = {
            val least = WindowInsets(bottom = if (LocalRoom.current == Room.Phone) 0.dp else 13.dp)
            WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal).union(WindowInsets.ime.union(WindowInsets.tappableElement).union(least).only(WindowInsetsSides.Bottom))
        },
    ) {
        val window = (LocalView.current.parent as? DialogWindowProvider)?.window
        SideEffect { window?.isNavigationBarContrastEnforced = band }
        LaunchedEffect(window, ground) {
            window?.setBackgroundDrawable(ground)
            snapshotFlow { dim.value }.collect { ground.alpha = (it.coerceIn(0f, 1f) * 255).roundToInt() }
        }
        CompositionLocalProvider(LocalIos provides ios.raised(), LocalPageFrame provides PageFrame()) {
            Column(
                Modifier
                    .padding(start = 8.dp, end = 8.dp, bottom = 8.dp)
                    .consumeWindowInsets(PaddingValues(bottom = 8.dp))
                    .clip(RoundedCornerShape(38.dp))
                    .background(LocalIos.current.page)
                    .fillMaxWidth(),
            ) {
                Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
                    Box(Modifier.align(Alignment.TopCenter).offsetUp().size(57.dp, 4.5.dp).clip(CircleShape).background(ios.tertiary))
                    GlassButton(R.drawable.f7_xmark_bold, "Close", Modifier.align(Alignment.CenterStart), iconSize = SignSize) { close() }
                    Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 56.dp).semantics { heading() })
                    if (onDone != null) {
                        val tint = controlTint()
                        GlassButton(R.drawable.f7_checkmark, "Done", Modifier.align(Alignment.CenterEnd), fill = if (canFinish) tint else ios.off, enabled = canFinish, iconSize = SignSize) { onDone(); close() }
                    }
                }
                body(::close)
            }
        }
    }
}

/** Puts the cursor in a sheet's first field, as Apple does, once the sheet's window has the screen. */
@Composable
fun Modifier.firstFocus(): Modifier {
    val focus = remember { FocusRequester() }
    val window = LocalWindowInfo.current
    LaunchedEffect(Unit) {
        snapshotFlow { window.isWindowFocused }.first { it }
        focus.requestFocus()
    }
    return focusRequester(focus)
}

/** The sheet's grabber sits above the title row's own padding. */
private fun Modifier.offsetUp() = layout { measurable, constraints ->
    val body = measurable.measure(constraints)
    layout(body.width, 0) { body.place(0, -11.dp.roundToPx()) }
}
