package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusTarget
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** How much the window holds: a phone's page, a page with wider sides, or a list beside its page. The tabs are at the bottom of each. */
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
class TabItem(val label: String, val icon: Int, val chosen: Boolean, val onClick: () -> Unit)

/** Counts what takes the tabs' place. They are away while there is one. */
class TabCover {
    /** Pages with buttons of their own at the bottom, where the tabs are. */
    var pages by mutableIntStateOf(0)

    /** Taps on the tab that is open already. Its first page goes to its top, as on an iPhone. */
    var again by mutableIntStateOf(0)
}

val LocalTabCover = staticCompositionLocalOf { TabCover() }

/** The list of a split view. */
private val SideWidth = 320.dp
private val TabBarHeight = 62.dp
/** The bar has one height, and four names share its width. Larger names would be cut off on a small phone. */
private const val LARGEST_TAB_TEXT = 1.3f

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

/**
 * Apple's app frame: the page, and the floating tab bar over its bottom. A page that takes the whole height has no [tabBar].
 * Beside a list it keeps its tabs, because the list does not leave.
 */
@Composable
fun AppFrame(items: List<TabItem>, tabBar: Boolean, content: @Composable () -> Unit) {
    val cover = remember { TabCover() }
    val tabs = items.map { tab -> if (tab.chosen) TabItem(tab.label, tab.icon, true) { cover.again++; tab.onClick() } else tab }
    BoxWithConstraints(Modifier.fillMaxSize().holdsSpareFocus().background(LocalIos.current.page).windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))) {
        val room = Room.of(maxWidth, maxHeight)
        // 21 above the edge as Apple has it, and clear of Android's own buttons.
        val below = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        val lift = if (below > 30.dp) 8.dp else (21.dp - below).coerceAtLeast(4.dp)
        val bottom = TabBarHeight + lift
        CompositionLocalProvider(
            LocalRoom provides room,
            LocalPageFrame provides if (room == Room.Phone) PageFrame(bottom = bottom) else PageFrame(side = 20.dp, inset = 20.dp, bottom = bottom),
            LocalTabCover provides cover,
        ) {
            content()
            AnimatedVisibility(
                (tabBar || room == Room.Split) && cover.pages == 0, Modifier.align(Alignment.BottomCenter),
                slideInVertically(TabMove) { it } + fadeIn(), slideOutVertically(TabMove) { it } + fadeOut(),
            ) { TabBar(tabs, Modifier.padding(horizontal = 21.dp).padding(bottom = below + lift).widthIn(max = 400.dp)) }
        }
    }
}

private val TabMove = spring(dampingRatio = 1f, stiffness = 500f, visibilityThreshold = androidx.compose.ui.unit.IntOffset(1, 1))

/** Apple's floating tab bar: 62 high, with the chosen tab on a gray capsule that is a little wider than its share. */
@Composable
private fun TabBar(tabs: List<TabItem>, modifier: Modifier) {
    val ios = LocalIos.current
    val tint = controlTint()
    val density = LocalDensity.current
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
                    CompositionLocalProvider(LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(LARGEST_TAB_TEXT))) {
                        Text(tab.label, Modifier.padding(top = 1.2.dp), color = color, fontSize = 10.sp, lineHeight = 13.sp, fontWeight = weight, letterSpacing = .3.sp, maxLines = 1)
                    }
                }
            }
        }
    }
}

/** Apple's split view: a list of 320 at the left on a ground of its own, and the page of the chosen row beside it. */
@Composable
fun SplitView(list: (@Composable () -> Unit)?, page: @Composable () -> Unit) {
    val frame = LocalPageFrame.current
    val pane = frame.copy(side = 16.dp, pane = true)
    Row(Modifier.fillMaxSize()) {
        // The open row takes its gray from what it lies on.
        if (list != null) CompositionLocalProvider(LocalPageFrame provides pane.copy(inset = 16.dp, list = true), LocalIos provides LocalIos.current.beside()) {
            Box(Modifier.width(SideWidth).fillMaxHeight()) { list() }
        }
        CompositionLocalProvider(LocalPageFrame provides if (list != null) pane else frame) {
            Box(Modifier.weight(1f).fillMaxHeight()) { page() }
        }
    }
}
