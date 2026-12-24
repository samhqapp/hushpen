package com.mandalsuraj.hushpen.ui

import androidx.activity.compose.LocalActivity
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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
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

/**
 * A see-through window over the whole app. Menus, popovers and alerts draw their card in it, so a card can sit anywhere
 * and its shadow is never cut. [card] gets 0 to 1 while it opens and the place of this window on the screen.
 */
@Composable
private fun Overlay(open: Boolean, dimmed: Boolean, onOutside: () -> Unit, onBack: () -> Unit, card: @Composable BoxScope.(shown: () -> Float, origin: Offset) -> Unit) {
    val state = remember { MutableTransitionState(false) }
    state.targetState = open
    if (!open && !state.currentState) return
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

/** Apple's menu: it grows out of the control that opened it and lies over it. */
@Composable
fun IosMenu(open: Boolean, anchor: Anchor, items: List<MenuItem>, onClose: () -> Unit) = Overlay(open, dimmed = false, onOutside = onClose, onBack = onClose) { shown, origin ->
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
                val body = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0, maxHeight = constraints.maxHeight - margin * 2))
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
            .width(if (small) 224.dp else 250.dp)
            .card(RoundedCornerShape(30.dp), ios.card, ios.separator)
            .edgeFade(scroll)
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
fun IosConfirm(open: Boolean, anchor: Anchor, title: String, message: String?, action: String, onConfirm: () -> Unit, onClose: () -> Unit) = Overlay(open, dimmed = false, onOutside = onClose, onBack = onClose) { shown, origin ->
    val ios = LocalIos.current
    val from = remember { anchor.bounds }
    var tip by remember { mutableStateOf(Tip(.5f, atBottom = true)) }
    Column(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .layout { measurable, constraints ->
                val margin = 8.dp.roundToPx()
                val body = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
                layout(constraints.maxWidth, constraints.maxHeight) {
                    val at = from.translate(-(coordinates?.positionOnScreen() ?: origin))
                    val above = at.top - body.height >= margin
                    val x = (at.center.x - body.width / 2f).roundToInt().coerceIn(margin, (constraints.maxWidth - body.width - margin).coerceAtLeast(margin))
                    tip = Tip(((at.center.x - x) / body.width).coerceIn(.2f, .8f), atBottom = above)
                    body.place(x, (if (above) at.top - body.height else at.bottom).roundToInt().coerceIn(0, (constraints.maxHeight - body.height).coerceAtLeast(0)))
                }
            }
            .graphicsLayer {
                val part = shown()
                transformOrigin = TransformOrigin(tip.at, if (tip.atBottom) 1f else 0f)
                scaleX = .5f + .5f * part
                scaleY = .5f + .5f * part
                alpha = (part * 1.6f).coerceIn(0f, 1f)
            }
            // As wide as its words, up to where Apple's wraps them.
            .widthIn(240.dp, 288.dp)
            .width(IntrinsicSize.Max)
            .card(tip, ios.card, ios.separator)
            .semantics { paneTitle = title }
            .padding(vertical = Tip.Height)
            .padding(16.dp),
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 14.dp, end = 14.dp, top = 5.dp))
        if (message != null) Text(message, style = MaterialTheme.typography.bodyMedium, color = ios.secondary, modifier = Modifier.padding(start = 14.dp, end = 14.dp, top = 7.5.dp))
        Spacer(Modifier.height(19.5.dp))
        Capsule(action, ios.buttonRed, Modifier.fillMaxWidth()) { onClose(); onConfirm() }
    }
}

/** A rounded card with Apple's little arrow at [at] of its width, on the side of the control. The other side keeps the same room. */
private data class Tip(val at: Float, val atBottom: Boolean) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline = with(density) {
        val tall = Height.toPx()
        val half = 13.dp.toPx()
        val x = size.width * at
        val edge = if (atBottom) size.height - tall else tall
        val point = if (atBottom) size.height else 0f
        val card = Path().apply { addRoundRect(RoundRect(0f, tall, size.width, size.height - tall, CornerRadius(34.dp.toPx()))) }
        val arrow = Path().apply {
            moveTo(x - half * 1.5f, edge)
            quadraticTo(x - half * .9f, edge, x - half * .45f, edge + (point - edge) * .6f)
            quadraticTo(x, point + (point - edge) * .12f, x + half * .45f, edge + (point - edge) * .6f)
            quadraticTo(x + half * .9f, edge, x + half * 1.5f, edge)
            close()
        }
        Outline.Generic(Path().apply { op(card, arrow, PathOperation.Union) })
    }

    companion object {
        val Height = 13.dp
    }
}

/** Apple's alert: a dimmed page and a card in the middle. Without [cancel] it only states something. */
@Composable
fun IosAlert(open: Boolean, title: String, message: String?, action: String, onConfirm: () -> Unit, onClose: () -> Unit, destructive: Boolean = false, cancel: String? = "Cancel") =
    Overlay(open, dimmed = true, onOutside = { }, onBack = onClose) { shown, _ ->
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
            Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 14.dp, end = 14.dp, top = 6.dp))
            if (message != null) Text(message, color = ios.secondary, modifier = Modifier.padding(start = 14.dp, end = 14.dp, top = 4.dp))
            Spacer(Modifier.height(18.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (cancel != null) Capsule(cancel, ios.label, Modifier.weight(1f), onClose)
                Capsule(action, if (destructive) ios.buttonRed else ios.tint, Modifier.weight(1f)) { onClose(); onConfirm() }
            }
        }
    }

@Composable
private fun Capsule(text: String, color: Color, modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier.heightIn(min = 47.dp).clip(CircleShape).background(LocalIos.current.button).clickable(role = Role.Button, onClick = onClick).padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, color = color, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis) }
}

/**
 * Apple's sheet: a card that floats 8 from the edges, with a cross at the left and, when [onDone] is there, a blue check at the right.
 * The check closes the sheet by itself, and [content] gets the same way to close it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun IosSheet(title: String, onClose: () -> Unit, onDone: (() -> Unit)? = null, canFinish: Boolean = true, content: @Composable ColumnScope.(close: () -> Unit) -> Unit) {
    val ios = LocalIos.current
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val scroll = rememberScrollState()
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
        contentWindowInsets = { WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal) },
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
                    .clip(RoundedCornerShape(38.dp))
                    .background(LocalIos.current.page)
                    .fillMaxWidth(),
            ) {
                Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
                    Box(Modifier.align(Alignment.TopCenter).offsetUp().size(57.dp, 4.5.dp).clip(CircleShape).background(ios.tertiary))
                    GlassButton(R.drawable.f7_xmark_bold, "Close", Modifier.align(Alignment.CenterStart), iconSize = SignSize) { close() }
                    Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 56.dp).semantics { heading() })
                    if (onDone != null) {
                        GlassButton(R.drawable.f7_checkmark, "Done", Modifier.align(Alignment.CenterEnd), fill = if (canFinish) ios.tint else ios.off, enabled = canFinish, iconSize = SignSize) { onDone(); close() }
                    }
                }
                Column(Modifier.weight(1f, fill = false).edgeFade(scroll).verticalScroll(scroll, flingBehavior = appleFling())) { content(::close) }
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
