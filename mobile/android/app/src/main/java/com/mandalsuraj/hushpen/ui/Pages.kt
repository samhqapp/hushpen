package com.mandalsuraj.hushpen.ui

import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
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
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberOverscrollEffect
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.changedToDown
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import com.mandalsuraj.hushpen.R
import kotlin.math.max
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/** What the app's frame leaves a page. */
@Immutable
data class PageFrame(
    /** From the edge to the groups and the title. */
    val side: Dp = 16.dp,
    /** From a group's edge to its text. */
    val inset: Dp = 16.dp,
    /** From a group to what follows it. */
    val after: Dp = GroupGap,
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

/** From the top of a page's bar to what it shows below. */
private val BarRoom = BarRow + BarGap

/** The room of a search field under the title. */
private val SearchRoom = BarRow + 20.dp

/** From the edge to a card. On a tablet the groups of settings begin a little further in, as on an iPad. */
val CardSide = 16.dp

/** What a page says in its middle when it has nothing to show, and a button for the next step when there is one. */
class Empty(val icon: Int, val title: String, val text: String, val action: Pair<String, () -> Unit>? = null)

/**
 * One page: groups under a large title that moves into the bar when it scrolls away.
 * With a [subtitle] the title is always small and in the bar.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ListScreen(
    title: String,
    onBack: (() -> Unit)? = null,
    subtitle: String? = null,
    search: Search? = null,
    empty: Empty? = null,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    val scroll = rememberScrollState()
    val band = rememberOverscrollEffect()
    val usual = LocalBringIntoViewSpec.current
    val list = remember(scroll, band) { PageList(scroll, scroll.interactionSource, band as? BandEffect, { scroll.value }) { if (it) scroll.animateScrollTo(0) else scroll.scrollTo(0) } }
    Page(title, subtitle, onBack, null, actions, search, empty, list) { padding, head ->
        // The gap under the last group is a part of the page's end.
        val room = Modifier.padding(top = padding.calculateTopPadding(), bottom = (padding.calculateBottomPadding() - GroupGap).coerceAtLeast(0.dp))
        Column(Modifier.fillMaxSize().imePadding().verticalScroll(scroll, band, flingBehavior = appleFling()).then(room)) {
            head()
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
    search: Search? = null,
    empty: Empty? = null,
    leading: (@Composable () -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    content: LazyListScope.() -> Unit,
) {
    val band = rememberOverscrollEffect()
    val list = remember(state, band) {
        PageList(state, state.interactionSource, band as? BandEffect, { if (state.firstVisibleItemIndex > 0) Int.MAX_VALUE else state.firstVisibleItemScrollOffset }) {
            if (it) state.animateScrollToItem(0) else state.scrollToItem(0)
        }
    }
    Page(title, null, onBack, leading, actions, search, empty, list) { padding, head ->
        LazyColumn(Modifier.fillMaxSize().imePadding(), state, padding, flingBehavior = appleFling(), overscrollEffect = band) {
            item(key = "title") { head() }
            content()
        }
    }
}

/**
 * The app's first page: a list that starts at its end, as in Messages, so its [content] goes from the last row up. The large title, the
 * page's own buttons and what is on [top] stay over it. What grows there takes its room from the older rows, and the last one keeps its place.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun EndListScreen(title: String, state: LazyListState, actions: @Composable RowScope.() -> Unit, top: @Composable () -> Unit, content: LazyListScope.() -> Unit) {
    val frame = LocalPageFrame.current
    val cover = LocalTabCover.current
    val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + frame.bottom
    val scroll = rememberScrollState()
    val below = remember { mutableStateOf(0.dp) }
    val density = LocalDensity.current
    val clear = remember(density, bottom) { with(density) { ClearOfBars({ EdgeDepth.toPx() }) { (bottom + BarGap).toPx() } } }
    LaunchedEffect(cover, state) { snapshotFlow { cover.again }.drop(1).collect { launch { state.animateScrollToItem(0) } } }
    BoxWithConstraints(Modifier.fillMaxSize().background(LocalIos.current.page).statusBarsPadding().padding(top = frame.top)) {
        // A line of text as wide as a tablet is hard to read.
        val side = maxOf(CardSide, (maxWidth - EndListWidth) / 2)
        val most = maxHeight * .6f
        Column(Modifier.fillMaxSize()) {
            // A tablet has its tabs in the middle of the bar, so the title goes under it.
            val barred = frame.capsule > 0.dp
            if (barred) Row(Modifier.fillMaxWidth().padding(horizontal = frame.side).padding(bottom = BarGap).height(BarRow), Arrangement.spacedBy(8.dp, Alignment.End), content = actions)
            Row(Modifier.fillMaxWidth().padding(start = side + 4.dp, end = side, top = 4.5.dp, bottom = 12.dp).heightIn(min = 46.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Text(title, style = MaterialTheme.typography.displaySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).semantics { heading() })
                if (!barred) actions()
            }
            // On a small screen with large text it scrolls by itself, so the list always has some room.
            Box(Modifier.heightIn(max = most).edgeFade(scroll).verticalScroll(scroll, flingBehavior = appleFling()).padding(horizontal = side)) { top() }
            CompositionLocalProvider(LocalBringIntoViewSpec provides clear) {
                LazyColumn(
                    Modifier.weight(1f).fillMaxWidth().edgeFade(state, end = bottom, reversed = true).deafWhereHidden(below, bottom), state,
                    PaddingValues(start = side, end = side, top = 12.dp, bottom = bottom + 20.dp), reverseLayout = true, verticalArrangement = Arrangement.Bottom, flingBehavior = appleFling(),
                    content = content,
                )
            }
        }
    }
}

private val EndListWidth = 720.dp

/** What a page's bar needs to know of the list under it. [offset] is how far the list went from its top, in pixels. [toTop] can move there or be there at once. */
private class PageList(val scroll: ScrollableState, val drags: InteractionSource, val band: BandEffect?, val offset: () -> Int, val toTop: suspend (moves: Boolean) -> Unit)

/** A page whose content scrolls by itself, such as a web view. Its title stays small and in the bar. */
@Composable
fun PlainScreen(title: String, onBack: (() -> Unit)?, content: @Composable BoxScope.() -> Unit) {
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + LocalPageFrame.current.top
    Box(Modifier.fillMaxSize().background(LocalIos.current.page)) {
        Box(Modifier.fillMaxSize().padding(top = top + BarRoom), content = content)
        PageBar(title, null, shown = true, Modifier.padding(top = top), onBack?.let { { BackButton(it) } }) { }
    }
}

/** The height of the buttons over a page's end. */
val ActionSize = 58.dp

/** A page with buttons that float over its end. The phone's tab bar gives them its place, as in Apple's apps. */
@Composable
fun WithActions(shown: Boolean, actions: @Composable RowScope.() -> Unit, page: @Composable () -> Unit) {
    val frame = LocalPageFrame.current
    val cover = LocalTabCover.current
    DisposableEffect(shown) {
        if (shown) cover.pages++
        onDispose { if (shown) cover.pages-- }
    }
    // They end 42 above the edge as Apple's do, and clear of Android's own buttons.
    val lift = (42.dp - WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()).coerceAtLeast(8.dp)
    Box(Modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalPageFrame provides if (shown) frame.copy(bottom = ActionSize + lift) else frame, page)
        AnimatedVisibility(shown, Modifier.align(Alignment.BottomCenter), slideInVertically { it } + fadeIn(), slideOutVertically { it } + fadeOut()) {
            Row(
                Modifier.navigationBarsPadding().padding(start = CardSide, end = CardSide, bottom = lift).fillMaxWidth(),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically, content = actions,
            )
        }
    }
}

@Composable
private fun BackButton(onBack: () -> Unit) = GlassButton(R.drawable.f7_chevron_left_bold, "Back", iconSize = 25.dp, onClick = onBack)

/**
 * A bar over a list. The large title is the top of the list and goes under the bar with it, where the small one takes over.
 * A [search] in use takes the bar's place, and the list slides up under it.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Page(
    title: String,
    subtitle: String?,
    onBack: (() -> Unit)?,
    leading: (@Composable () -> Unit)?,
    actions: @Composable RowScope.() -> Unit,
    search: Search?,
    empty: Empty?,
    list: PageList,
    body: @Composable (PaddingValues, head: @Composable () -> Unit) -> Unit,
) {
    val frame = LocalPageFrame.current
    val density = LocalDensity.current
    val bar = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + frame.top
    val row = BarRoom
    // Nothing of the page shows under the tab bar or under its own buttons.
    val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + frame.bottom
    // Counted and not measured, so all that hangs on it is right in the first picture.
    val tall = if (frame.pane || subtitle != null) 0.dp else titleHeight()
    val stays = search?.stays == true

    var used by rememberSaveable { mutableStateOf(!search?.query.isNullOrEmpty()) }
    val open = used && search?.enabled == true
    val part by animateFloatAsState(if (open) 1f else 0f, spring(stiffness = 500f), label = "search")
    val barred by remember { derivedStateOf { part < 1f } }
    val under by remember(density, tall, list) { derivedStateOf { list.offset() > with(density) { (tall - 8.dp).coerceAtLeast(0.dp).toPx() } } }
    // The page shows nothing until 10 below the bar, or below a field that stays there. While the large title is up there is nothing to hide.
    val fade = remember(density, bar, row, tall, stays, list) {
        derivedStateOf {
            val sweep = if (tall == 0.dp) 1f else with(density) { ((list.offset() - (tall - EdgeDepth).toPx()) / EdgeDepth.toPx()).coerceIn(0f, 1f) }
            bar + lerp(lerp(row - EdgeDepth, if (stays) BarRoom * 2 else row, sweep), row, part)
        }
    }
    val rise = { with(density) { (BarRoom + tall).toPx() } * part }
    val keyboard = WindowInsets.ime
    val clear = remember(density, bar, row, bottom, tall, stays) {
        with(density) { ClearOfBars({ (bar + if (stays) BarRoom * (2f - part) else row).toPx() + rise() }) { if (keyboard.getBottom(this) > 0) 0f else (bottom + BarGap).toPx() } }
    }
    val fades = Modifier.graphicsLayer {
        alpha = (1f - 3f * part).coerceAtLeast(0f)
        compositingStrategy = CompositingStrategy.ModulateAlpha
    }
    val cover = LocalTabCover.current
    LaunchedEffect(cover, list, onBack == null) {
        // Each on its own: a finger that stops one move ends only that one.
        if (onBack == null) snapshotFlow { cover.again }.drop(1).collect { launch { list.toTop(true) } }
    }
    Box(Modifier.fillMaxSize().background(LocalIos.current.page)) {
        // Over the list, but before it for the Tab key.
        if (barred) PageBar(title, subtitle, frame.pane || subtitle != null || under, Modifier.zIndex(1f).padding(top = bar).then(fades), leading ?: onBack?.let { { BackButton(it) } }, actions)
        if (search != null) {
            val scope = rememberCoroutineScope()
            val hides = open && frame.capsule > 0.dp
            DisposableEffect(hides) {
                if (hides) cover.searches++
                onDispose { if (hides) cover.searches-- }
            }
            fun ask(query: String) {
                search.onQuery(query)
                scope.launch { list.toTop(false) }
            }
            Box(Modifier.zIndex(1f)) {
                SearchBar(
                    // Beside a list with a search of its own, the field says what it searches.
                    search, if (frame.pane && !frame.list) "Search $title" else "Search", open, glass = open || frame.list || stays && under, bar, { part },
                    rest = {
                        val place = with(density) { (BarRoom + tall).toPx() } - list.offset() + (list.band?.down ?: 0f)
                        if (stays) max(place, with(density) { BarRoom.toPx() }) else place
                    },
                    list.drags, onOpen = { used = true },
                    onQuery = {
                        used = true
                        ask(it)
                    },
                    onClose = {
                        used = false
                        if (search.query.isNotEmpty()) ask("")
                    },
                )
            }
        }
        Box(
            Modifier.fillMaxSize().edgeFade(list.scroll, start = { fade.value }, end = bottom).deafWhereHidden(fade, bottom).layout { page, room ->
                val up = rise().roundToInt()
                val shown = page.measure(room.copy(minHeight = room.minHeight + up, maxHeight = room.maxHeight + up))
                layout(shown.width, shown.height - up) { shown.place(0, -up) }
            },
        ) {
            CompositionLocalProvider(LocalBringIntoViewSpec provides clear) {
                body(PaddingValues(top = bar + row, bottom = bottom + 20.dp)) {
                    if (tall > 0.dp) Box(Modifier.height(tall).then(fades)) { if (barred) PageTitle(title) }
                    if (search != null) Spacer(Modifier.height(SearchRoom))
                }
            }
        }
        // In the middle of what the page has free, also over the on-screen keyboard.
        if (empty != null) Box(
            Modifier.fillMaxSize().padding(top = bar + if (open) BarRoom else row + tall + if (search == null) 0.dp else SearchRoom).windowInsetsPadding(keyboard.union(WindowInsets(bottom = bottom))),
            Alignment.Center,
        ) { EmptyText(empty) }
    }
}

/** A row that is hidden under a bar takes no tap. A finger that starts there can still scroll the page. */
private fun Modifier.deafWhereHidden(top: State<Dp>, bottom: Dp) = pointerInput(top, bottom) {
    awaitPointerEventScope {
        while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach {
            if (it.changedToDown() && (it.position.y < top.value.toPx() || it.position.y >= size.height - bottom.toPx())) it.consume()
        }
    }
}

/** A row that gets the focus of a hardware keyboard scrolls clear of the bars that float over the page, not only into the page. */
private class ClearOfBars(private val top: () -> Float, private val bottom: () -> Float) : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float) =
        super.calculateScrollDistance(offset - top(), size, containerSize - top() - bottom())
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
                    val name = MaterialTheme.typography.titleMedium
                    Text(title, style = if (subtitle == null) name else name.copy(fontSize = 15.6.sp, lineHeight = 19.sp), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (subtitle != null) Text(subtitle, color = LocalIos.current.secondary, fontSize = 12.sp, lineHeight = 15.sp, letterSpacing = .15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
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

private val UnderTitle = 6.dp

/** The room of the large title. It grows with the text size. */
@Composable
private fun titleHeight(): Dp = with(LocalDensity.current) { maxOf(46.dp, MaterialTheme.typography.displaySmall.lineHeight.toDp()) } + UnderTitle

@Composable
private fun PageTitle(title: String) {
    val side = LocalPageFrame.current.side
    Box(Modifier.fillMaxHeight().padding(start = side, end = side, bottom = UnderTitle), Alignment.CenterStart) {
        Text(title, style = MaterialTheme.typography.displaySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
    }
}

/**
 * A part of a settings page. Its rows are data, so a search can show single rows and they still work there.
 * A [collapsed] one is a single row with its header until a tap opens it in place.
 */
class Section internal constructor(val header: String?, val footer: String?, internal val rows: List<GroupRow>, internal val collapsed: Boolean = false) {
    /** The rows with every word of [query] in their title, words or header, or null when there is none. They are always open. */
    fun matching(query: String): Section? {
        val asked = query.trim().split(' ').filter(String::isNotEmpty)
        val found = rows.filter { row -> asked.all { "${row.title} ${row.words} ${header.orEmpty()}".contains(it, ignoreCase = true) } }
        return if (found.isEmpty()) null else Section(header, footer = null, found)
    }
}

const val Advanced = "Advanced"

class SectionsScope internal constructor() {
    internal val sections = mutableListOf<Section>()

    fun section(header: String? = null, footer: String? = null, collapsed: Boolean = false, rows: GroupScope.() -> Unit) {
        sections += Section(header, footer, GroupScope().apply(rows).rows, collapsed)
    }

    /** The options few people change, at the end of a page and closed. */
    fun advanced(rows: GroupScope.() -> Unit) = section(Advanced, collapsed = true, rows = rows)
}

fun sections(build: SectionsScope.() -> Unit): List<Section> = SectionsScope().apply(build).sections

/** A settings page with a search field at the top. [others] are pages below this one: only a search shows their rows. */
@Composable
fun SettingsPage(title: String, onBack: (() -> Unit)?, sections: List<Section>, others: List<Section> = emptyList(), notice: String? = null) {
    var query by rememberSaveable { mutableStateOf("") }
    val shown = if (query.isBlank()) sections else (sections + others).mapNotNull { it.matching(query) }
    ListScreen(title, onBack, search = Search(query) { query = it }, empty = if (shown.isEmpty()) noResults(query) else null) {
        notice?.let { Notices(listOf(it)) }
        shown.forEachIndexed { index, section -> ListGroup(section, lone = index > 0 && (section.header == null || section.collapsed)) }
    }
}

/** What a page says when its search finds nothing, in the words of the iPhone. */
fun noResults(query: String) = Empty(R.drawable.f7_search, "No Results for \"${query.trim()}\"", "Check the spelling or try a new search.")

@Composable
fun EmptyText(empty: Empty, modifier: Modifier = Modifier) {
    val ios = LocalIos.current
    Column(modifier.fillMaxWidth().padding(horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Icon(painterResource(empty.icon), contentDescription = null, tint = ios.secondary, modifier = Modifier.size(47.dp))
        Text(empty.title, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 18.5.dp))
        Text(empty.text, fontSize = 20.sp, lineHeight = 25.sp, color = ios.secondary, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 3.5.dp))
        empty.action?.let { (title, onClick) -> MainButton(title, Modifier.padding(top = 20.dp), onClick = onClick) }
    }
}
