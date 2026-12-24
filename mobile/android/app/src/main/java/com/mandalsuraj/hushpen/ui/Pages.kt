package com.mandalsuraj.hushpen.ui

import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.R
import kotlin.math.max

/** What the app's frame leaves a page. */
@Immutable
data class PageFrame(
    /** From the edge to the groups and the title. */
    val side: Dp = 16.dp,
    /** The room a bar over all columns takes above the page's own bar. */
    val top: Dp = 0.dp,
    /** The room the floating tab bar takes at the bottom. */
    val bottom: Dp = 0.dp,
    /** The page is one half of a split view: its title stays small and in the bar. */
    val pane: Boolean = false,
    /** The page is the list half: its rows lie on the sidebar color, and the open one is on a capsule. */
    val list: Boolean = false,
    /** The width the tab capsule takes in the middle of the page's bar. */
    val capsule: Dp = 0.dp,
)

val LocalPageFrame = compositionLocalOf { PageFrame() }

/** The row of round buttons at the top of every page. */
val BarRow = 44.dp
val BarGap = 10.dp

/** The window reaches behind Android's bars. A page fades out above Android's three buttons, so Android draws no band behind them. */
fun ComponentActivity.fillScreen() {
    enableEdgeToEdge()
    window.isNavigationBarContrastEnforced = false
}

/**
 * One page: groups under a large title that moves into the bar when it scrolls away.
 * [above] is small text over the large title. With a [subtitle] the title is always small and in the bar.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ListScreen(
    title: String,
    onBack: (() -> Unit)? = null,
    above: String? = null,
    subtitle: String? = null,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    val scroll = rememberScrollState()
    val gone = with(LocalDensity.current) { TitleGone.roundToPx() }
    val usual = LocalBringIntoViewSpec.current
    Page(title, subtitle, onBack, null, actions, scroll, { subtitle != null || scroll.value > gone }) { padding ->
        Column(Modifier.fillMaxSize().imePadding().verticalScroll(scroll, flingBehavior = appleFling()).padding(padding)) {
            if (subtitle == null) PageTitle(title, above)
            // No bar lies over what scrolls inside the page, such as a long text field.
            CompositionLocalProvider(LocalBringIntoViewSpec provides usual) { content() }
        }
    }
}

/** The same page for long lists: its rows are made only when they come into view. [leading] takes the place of the back button. */
@Composable
fun LazyListScreen(
    title: String,
    onBack: (() -> Unit)? = null,
    state: LazyListState = rememberLazyListState(),
    leading: (@Composable () -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    content: LazyListScope.() -> Unit,
) {
    val gone = with(LocalDensity.current) { TitleGone.roundToPx() }
    Page(title, null, onBack, leading, actions, state, { state.firstVisibleItemIndex > 0 || state.firstVisibleItemScrollOffset > gone }) { padding ->
        LazyColumn(Modifier.fillMaxSize().imePadding(), state, padding, flingBehavior = appleFling()) {
            item(key = "title") { PageTitle(title, above = null) }
            content()
        }
    }
}

private val TitleGone = 44.dp

/** A page whose content scrolls by itself, such as a web view. Its title stays small and in the bar. */
@Composable
fun PlainScreen(title: String, onBack: (() -> Unit)?, content: @Composable BoxScope.() -> Unit) {
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + LocalPageFrame.current.top
    Box(Modifier.fillMaxSize().background(LocalIos.current.page)) {
        Box(Modifier.fillMaxSize().padding(top = top + BarRow + BarGap), content = content)
        PageBar(title, null, shown = true, Modifier.padding(top = top), onBack?.let { { BackButton(it) } }) { }
    }
}

/** A page with buttons that float over its end. The phone's tab bar gives them its place, as in Apple's apps. */
@Composable
fun WithActions(shown: Boolean, actions: @Composable RowScope.() -> Unit, page: @Composable () -> Unit) {
    val frame = LocalPageFrame.current
    val ground = LocalIos.current.page
    val cover = LocalTabCover.current
    DisposableEffect(shown) {
        if (shown) cover.pages++
        onDispose { if (shown) cover.pages-- }
    }
    Box(Modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalPageFrame provides if (shown) frame.copy(bottom = 62.dp) else frame, page)
        AnimatedVisibility(shown, Modifier.align(Alignment.BottomCenter), slideInVertically { it } + fadeIn(), slideOutVertically { it } + fadeOut()) {
            // The page fades out behind the buttons, so no text shows between them.
            Box(
                Modifier.fillMaxWidth().background(Brush.verticalGradient(0f to ground.copy(alpha = 0f), .45f to ground)).navigationBarsPadding().padding(horizontal = frame.side).padding(top = 28.dp, bottom = 12.dp),
                Alignment.Center,
            ) { Row(Modifier.widthIn(max = 420.dp).fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically, content = actions) }
        }
    }
}

@Composable
private fun BackButton(onBack: () -> Unit) = GlassButton(R.drawable.f7_chevron_left, "Back", onClick = onBack)

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Page(
    title: String,
    subtitle: String?,
    onBack: (() -> Unit)?,
    leading: (@Composable () -> Unit)?,
    actions: @Composable RowScope.() -> Unit,
    scroll: ScrollableState,
    titleGone: () -> Boolean,
    body: @Composable (PaddingValues) -> Unit,
) {
    val frame = LocalPageFrame.current
    val bar = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + frame.top
    val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    // Under a tab bar the page goes on to the edge, as Apple's does. Above Android's three buttons it ends behind the tab bar.
    val buttons = WindowInsets.tappableElement.asPaddingValues().calculateBottomPadding()
    val hidden = if (frame.bottom == 0.dp) bottom else if (buttons > 0.dp) buttons + BarGap else 0.dp
    val small by remember(frame.pane) { derivedStateOf { frame.pane || titleGone() } }
    val density = LocalDensity.current
    val keyboard = WindowInsets.ime
    val clear = remember(density, bar, bottom, frame) {
        with(density) { ClearOfBars((bar + BarRow + BarGap).toPx()) { if (keyboard.getBottom(this) > 0) 0f else (bottom + frame.bottom + BarGap).toPx() } }
    }
    Box(Modifier.fillMaxSize().background(LocalIos.current.page)) {
        Box(Modifier.fillMaxSize().edgeFade(scroll, start = bar + BarRow - 10.dp, end = hidden)) {
            CompositionLocalProvider(LocalBringIntoViewSpec provides clear) { body(PaddingValues(top = bar + BarRow + BarGap, bottom = bottom + frame.bottom + 24.dp)) }
        }
        PageBar(title, subtitle, small, Modifier.padding(top = bar), leading ?: onBack?.let { { BackButton(it) } }, actions)
    }
}

/** A row that gets the focus of a hardware keyboard scrolls clear of the bars that float over the page, not only into the page. */
private class ClearOfBars(private val top: Float, private val bottom: () -> Float) : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float) =
        super.calculateScrollDistance(offset - top, size, containerSize - top - bottom())
}

/** The back button, the small title and the page's own buttons on one center line. */
@Composable
private fun PageBar(title: String, subtitle: String?, shown: Boolean, modifier: Modifier, leading: (@Composable () -> Unit)?, actions: @Composable RowScope.() -> Unit) {
    val frame = LocalPageFrame.current
    val part by animateFloatAsState(if (shown) 1f else 0f, tween(180), label = "title")
    val visible by remember { derivedStateOf { part > 0f } }
    Layout(
        contents = listOf(
            { leading?.invoke() },
            {
                if (visible) Column(Modifier.graphicsLayer { alpha = part }.semantics(mergeDescendants = true) { heading() }, horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (subtitle != null) Text(subtitle, style = MaterialTheme.typography.labelSmall, color = LocalIos.current.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            },
            { Row(horizontalArrangement = Arrangement.spacedBy(8.dp), content = actions) },
        ),
        modifier = modifier.fillMaxWidth().padding(horizontal = frame.side).height(BarRow),
    ) { (start, middle, end), constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val left = start.firstOrNull()?.measure(loose)
        val right = end.first().measure(loose)
        val gap = 12.dp.roundToPx()
        val before = if (left == null) 0 else left.width + gap
        // The tab capsule takes the middle on a tablet, and two buttons take it in a narrow list. The title then moves beside the back button.
        val capsule = frame.capsule.roundToPx()
        val centered = constraints.maxWidth - max(left?.width ?: 0, right.width) * 2 - gap * 2
        val label = middle.firstOrNull()
        val beside = capsule > 0 || label != null && label.maxIntrinsicWidth(constraints.maxHeight) > centered
        val room = if (capsule > 0) (constraints.maxWidth - capsule) / 2 - gap - before else if (beside) constraints.maxWidth - before - right.width - gap else centered
        val text = label?.measure(loose.copy(maxWidth = room.coerceAtLeast(0)))
        layout(constraints.maxWidth, constraints.maxHeight) {
            left?.placeRelative(0, (constraints.maxHeight - left.height) / 2)
            text?.placeRelative(if (beside) before else (constraints.maxWidth - text.width) / 2, (constraints.maxHeight - text.height) / 2)
            right.placeRelative(constraints.maxWidth - right.width, (constraints.maxHeight - right.height) / 2)
        }
    }
}

@Composable
private fun PageTitle(title: String, above: String?) {
    val frame = LocalPageFrame.current
    if (frame.pane) return
    Column(Modifier.padding(horizontal = frame.side).padding(bottom = 6.dp).heightIn(min = 46.dp), verticalArrangement = Arrangement.Center) {
        if (above != null) Text(above, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = LocalIos.current.secondary)
        Text(title, style = MaterialTheme.typography.displaySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
    }
}

/** A part of a settings page. Its rows are data, so a search can show single rows and they still work there. */
class Section internal constructor(val header: String?, val footer: String?, internal val rows: List<GroupRow>) {
    /** The rows with every word of [query] in their title, words or header, or null when there is none. */
    fun matching(query: String): Section? {
        val asked = query.trim().split(' ').filter(String::isNotEmpty)
        val found = rows.filter { row -> asked.all { "${row.title} ${row.words} ${header.orEmpty()}".contains(it, ignoreCase = true) } }
        return if (found.isEmpty()) null else Section(header, footer = null, found)
    }
}

class SectionsScope internal constructor() {
    internal val sections = mutableListOf<Section>()

    fun section(header: String? = null, footer: String? = null, rows: GroupScope.() -> Unit) {
        sections += Section(header, footer, GroupScope().apply(rows).rows)
    }
}

fun sections(build: SectionsScope.() -> Unit): List<Section> = SectionsScope().apply(build).sections

/** A settings page with a search field at the top. [others] are pages below this one: only a search shows their rows. */
@Composable
fun SettingsPage(title: String, onBack: (() -> Unit)?, sections: List<Section>, others: List<Section> = emptyList(), notice: String? = null) {
    var query by rememberSaveable { mutableStateOf("") }
    ListScreen(title, onBack) {
        SearchField(query, { query = it }, "Search", Modifier.padding(horizontal = LocalPageFrame.current.side).padding(bottom = 22.dp))
        notice?.let { Notices(listOf(it)) }
        val shown = if (query.isBlank()) sections else (sections + others).mapNotNull { it.matching(query) }
        shown.forEach { ListGroup(it) }
        if (shown.isEmpty()) EmptyText("No Results", "Nothing here is called \"${query.trim()}\".")
    }
}

/** What an empty list says, in the middle of its page. */
@Composable
fun EmptyText(title: String, text: String) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 40.dp, vertical = 72.dp), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
        Text(title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
        Text(text, style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, textAlign = TextAlign.Center)
    }
}
