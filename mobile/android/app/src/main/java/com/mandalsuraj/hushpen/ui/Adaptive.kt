package com.mandalsuraj.hushpen.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.dropShadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusTarget
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.shadow.Shadow
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R

/** How much the window holds: a page with the tabs at the bottom, a page with the tabs at the top, or a list beside its page. */
enum class Room {
    Phone, Tablet, Split;

    companion object {
        fun of(width: Dp, height: Dp) = when {
            width < 600.dp || height < 480.dp -> Phone
            width < 700.dp -> Tablet
            else -> Split
        }
    }
}

val LocalRoom = staticCompositionLocalOf { Room.Phone }

@Immutable
class TabItem(val label: String, val icon: Int, val line: Int, val chosen: Boolean, val onClick: () -> Unit)

/** Counts what takes the tabs' place. They are away while there is one. */
class TabCover {
    /** Pages with buttons of their own at the bottom, where a phone has its tabs. */
    var pages by mutableIntStateOf(0)

    /** Searches in the bar, where a tablet has its tabs. */
    var searches by mutableIntStateOf(0)

    /** Taps on the tab that is open already. Its first page goes to its top, as on an iPhone. */
    var again by mutableIntStateOf(0)
}

val LocalTabCover = staticCompositionLocalOf { TabCover() }

/** The sidebar and the list of a split view. As wide as each other, so an upright sidebar covers the whole list. */
private val SideWidth = 320.dp
private val TabBarHeight = 62.dp

/**
 * Holds the focus while no control has it, and shows nothing. Else Android gives it to the first control once a hardware
 * keyboard was used, and a search field would open the on-screen keyboard. The first Tab goes from here to the first control.
 */
@Composable
private fun Modifier.holdsSpareFocus(): Modifier {
    val frame = remember { FocusRequester() }
    var spare by remember { mutableStateOf(true) }
    LaunchedEffect(spare) { if (spare) frame.requestFocus() }
    return focusRequester(frame).onFocusChanged { spare = !it.hasFocus }.focusTarget()
}

/** Apple's app frame. A phone has the floating tab bar. A tablet has the tabs in a capsule at the top, or in a sidebar. */
@Composable
fun AppFrame(items: List<TabItem>, tabBar: Boolean, content: @Composable () -> Unit) {
    val cover = remember { TabCover() }
    val tabs = items.map { tab -> if (tab.chosen) TabItem(tab.label, tab.icon, tab.line, true) { cover.again++; tab.onClick() } else tab }
    var sidebar by rememberSaveable { mutableStateOf(false) }
    val density = LocalDensity.current
    BoxWithConstraints(Modifier.fillMaxSize().holdsSpareFocus().background(LocalIos.current.page).windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))) {
        val width = maxWidth
        val height = maxHeight
        val phone = Room.of(width, height) == Room.Phone
        // A tablet on its side makes room for the sidebar. Upright, the sidebar lies over the page.
        val pushes = width > height
        val open = sidebar && !phone
        val part by animateFloatAsState(if (open) 1f else 0f, spring(dampingRatio = 1f, stiffness = 420f), label = "sidebar")
        var capsule by remember { mutableStateOf(400.dp) }
        // 21 above the edge as Apple has it, and clear of Android's own buttons.
        val below = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        val lift = if (below > 30.dp) 8.dp else (21.dp - below).coerceAtLeast(4.dp)
        CompositionLocalProvider(
            LocalRoom provides if (phone) Room.Phone else Room.of(if (open && pushes) width - SideWidth else width, height),
            LocalPageFrame provides if (phone) PageFrame(bottom = TabBarHeight + lift) else PageFrame(side = 20.dp, inset = 20.dp, capsule = if (open && pushes) 0.dp else capsule),
            LocalTabCover provides cover,
        ) {
            Box(Modifier.fillMaxSize().padding(start = if (pushes) SideWidth * part else 0.dp)) {
                content()
                if (phone) {
                    AnimatedVisibility(tabBar && cover.pages == 0, Modifier.align(Alignment.BottomCenter), slideInVertically(TabMove) { it } + fadeIn(), slideOutVertically(TabMove) { it } + fadeOut()) {
                        TabBar(tabs, Modifier.padding(horizontal = 21.dp).padding(bottom = below + lift).widthIn(max = 400.dp))
                    }
                } else {
                    AnimatedVisibility(!open && cover.searches == 0, Modifier.align(Alignment.TopCenter), fadeIn(), fadeOut()) {
                        TabCapsule(tabs, { sidebar = true }, Modifier.statusBarsPadding().onSizeChanged { capsule = with(density) { it.width.toDp() } })
                    }
                }
            }
        }
        if (part > 0f) Sidebar(tabs, { part }, over = !pushes) { sidebar = false }
    }
}

private val TabMove = spring(dampingRatio = 1f, stiffness = 500f, visibilityThreshold = androidx.compose.ui.unit.IntOffset(1, 1))

/** Apple's floating tab bar: 62 high, with the chosen tab on a gray capsule that is a little wider than its share. */
@Composable
private fun TabBar(tabs: List<TabItem>, modifier: Modifier) {
    val ios = LocalIos.current
    val tint = controlTint()
    val at by animateFloatAsState(tabs.indexOfFirst { it.chosen }.coerceAtLeast(0).toFloat(), spring(dampingRatio = .82f, stiffness = 420f), label = "tab")
    BoxWithConstraints(modifier.fillMaxWidth().height(TabBarHeight).glass()) {
        val wide = (maxWidth - 8.dp) / tabs.size + 10.dp
        val pitch = (maxWidth - 8.dp - wide) / (tabs.size - 1)
        Row(
            Modifier
                .fillMaxSize()
                .drawBehind {
                    val gap = 4.dp.toPx()
                    val chosen = Size(wide.toPx(), size.height - gap * 2)
                    val left = gap + pitch.toPx() * at
                    drawRoundRect(ios.glassChosen, Offset(if (layoutDirection == LayoutDirection.Rtl) size.width - left - chosen.width else left, gap), chosen, CornerRadius(chosen.height / 2))
                }
                .padding(horizontal = (maxWidth - pitch * tabs.size) / 2),
        ) {
            tabs.forEach { tab ->
                val color by animateColorAsState(if (tab.chosen) tint else ios.label, label = "tab color")
                Column(
                    Modifier.weight(1f).fillMaxHeight().clip(CircleShape).selectable(tab.chosen, interactionSource = null, indication = FocusFill, role = Role.Tab, onClick = tab.onClick).padding(top = 10.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Icon(painterResource(tab.icon), contentDescription = null, tint = color, modifier = Modifier.size(28.dp))
                    val weight = if (tab.chosen) FontWeight.SemiBold else FontWeight.Medium
                    Text(tab.label, Modifier.padding(top = 1.2.dp), color = color, fontSize = 10.sp, lineHeight = 13.sp, fontWeight = weight, letterSpacing = .3.sp, maxLines = 1)
                }
            }
        }
    }
}

/** The tabs of a tablet: words in a capsule at the top, with the button that opens the sidebar. */
@Composable
private fun TabCapsule(tabs: List<TabItem>, onSidebar: () -> Unit, modifier: Modifier) {
    val ios = LocalIos.current
    val tint = controlTint()
    val spots = remember { mutableStateMapOf<Int, Rect>() }
    val slide = remember { Animatable(Rect.Zero, Rect.VectorConverter) }
    val spot = spots[tabs.indexOfFirst { it.chosen }]
    LaunchedEffect(spot) {
        if (spot == null) return@LaunchedEffect
        if (slide.value == Rect.Zero) slide.snapTo(spot) else slide.animateTo(spot, spring(dampingRatio = .82f, stiffness = 420f))
    }
    Row(
        modifier
            .height(BarRow)
            .glass()
            .padding(4.dp)
            .drawBehind { drawRoundRect(ios.glassChosen, slide.value.topLeft, slide.value.size, CornerRadius(size.height / 2)) },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(48.dp).fillMaxHeight().clip(CircleShape).clickable(role = Role.Button, onClick = onSidebar).semantics { contentDescription = "Show Sidebar" }, contentAlignment = Alignment.Center) {
            Icon(painterResource(R.drawable.f7_sidebar_left), contentDescription = null, tint = ios.label, modifier = Modifier.size(22.dp).mirrored())
        }
        tabs.forEachIndexed { index, tab ->
            val color by animateColorAsState(if (tab.chosen) tint else ios.label, label = "tab color")
            Box(
                Modifier
                    .onPlaced { spots[index] = it.boundsInParent() }
                    .fillMaxHeight()
                    .clip(CircleShape)
                    .selectable(tab.chosen, interactionSource = null, indication = FocusFill, role = Role.Tab, onClick = tab.onClick)
                    .padding(horizontal = 16.dp),
                contentAlignment = Alignment.Center,
            ) {
                // The chosen word is bolder. Each has the room for that, so nothing moves.
                Text(tab.label, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.alpha(0f).clearAndSetSemantics { })
                Text(tab.label, color = color, fontWeight = if (tab.chosen) FontWeight.SemiBold else FontWeight.Medium, maxLines = 1)
            }
        }
    }
}

@Composable
private fun Sidebar(tabs: List<TabItem>, part: () -> Float, over: Boolean, onClose: () -> Unit) {
    val ios = LocalIos.current
    val side = if (LocalLayoutDirection.current == LayoutDirection.Rtl) -1 else 1
    // Upright, the sidebar lies over the page: a tap beside it or Android's back closes it.
    BackHandler(over, onClose)
    if (over) Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { onClose() } })
    Column(
        Modifier
            .width(SideWidth)
            .fillMaxHeight()
            .graphicsLayer { translationX = (part() - 1f) * size.width * side }
            .then(if (over) Modifier.dropShadow(RectangleShape, Shadow(40.dp, Color.Black.copy(alpha = .22f))) else Modifier)
            .background(ios.side)
            .pointerInput(Unit) { }
            .statusBarsPadding()
            .padding(horizontal = 10.dp),
        verticalArrangement = Arrangement.spacedBy(0.dp),
    ) {
        CompositionLocalProvider(LocalIos provides ios.beside()) { GlassButton(R.drawable.tabs_top, "Hide Sidebar", Modifier.align(Alignment.End), onClick = onClose) }
        Spacer(Modifier.height(19.dp))
        tabs.forEach { tab ->
            Row(
                Modifier
                    .padding(horizontal = 6.dp)
                    .fillMaxWidth()
                    .height(44.dp)
                    .clip(CircleShape)
                    .background(if (tab.chosen) ios.sideChosen else Color.Transparent)
                    .selectable(tab.chosen, role = Role.Tab, onClick = tab.onClick)
                    .padding(start = 18.dp, end = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(painterResource(tab.line), contentDescription = null, tint = ios.tint, modifier = Modifier.size(24.dp))
                Text(tab.label, maxLines = 1, modifier = Modifier.padding(start = 12.dp))
            }
        }
    }
}

/** Apple's split view: a list of 320 at the left, and the page of the chosen row beside it. Next to the sidebar the list has the page's color and a line. */
@Composable
fun SplitView(list: (@Composable () -> Unit)?, page: @Composable () -> Unit) {
    val frame = LocalPageFrame.current
    val ios = LocalIos.current
    val alone = frame.capsule > 0.dp
    val pane = frame.copy(side = 16.dp, top = if (alone) BarRow + BarGap else 0.dp, pane = true, capsule = 0.dp)
    Row(Modifier.fillMaxSize()) {
        if (list != null) {
            // The open row takes its gray from what it lies on.
            CompositionLocalProvider(LocalPageFrame provides pane.copy(inset = 16.dp, list = true), LocalIos provides if (alone) ios.beside() else ios.copy(sideChosen = ios.pressed)) {
                Box(Modifier.width(SideWidth).fillMaxHeight()) { list() }
            }
            if (!alone) Box(Modifier.width(1.dp).fillMaxHeight().background(ios.separator))
        }
        CompositionLocalProvider(LocalPageFrame provides if (list != null) pane else frame) {
            Box(Modifier.weight(1f).fillMaxHeight()) { page() }
        }
    }
}
