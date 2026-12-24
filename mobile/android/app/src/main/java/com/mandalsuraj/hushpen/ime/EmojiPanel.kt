package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListItemInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.appleFling
import com.mandalsuraj.hushpen.ui.edgeFade
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Closer than this the icons along the bottom scroll instead. */
private val CategoryPitch = 24.dp
internal val ResultsHeight = 46.dp

/** What Apple sizes in its own way on an iPhone and on an iPad. */
@Immutable
private class EmojiSizes(
    /** The title over a section, the room for it, and how far from the side it starts. */
    val title: TextUnit, val titleHeight: Dp, val titleInset: Dp,
    /** The room beside the first column, and after the last column of a section. */
    val edge: Dp, val sectionGap: Dp,
    /** An icon along the bottom, and the circle behind the chosen one. */
    val icon: Dp, val circle: Dp,
    /** An emoji that the search found. */
    val found: DpSize,
    /** How much of the last column shows at the edge before anything is scrolled. */
    val cut: Float,
) {
    companion object {
        val Phone = EmojiSizes(12.sp, 21.dp, 12.dp, 3.dp, 14.dp, 18.5.dp, 30.dp, DpSize(47.dp, 40.dp), .67f)
        val Pad = EmojiSizes(18.sp, 28.dp, 23.dp, 12.dp, 28.dp, 27.5.dp, 44.dp, DpSize(53.dp, 46.dp), .26f)

        fun of(board: Board) = if (board.metrics.pad == null) Phone else Pad
    }
}

/** The row along the bottom of a phone is lower than a row of keys. */
private val CategoryRow = 44.dp

/** An iPad shows its emoji in one size, in as many rows as there is room for. */
private val PadEmoji = DpSize(62.dp, 60.dp)

/** A phone on its side gets fewer rows, not rows too small for a finger. */
private val SmallestEmoji = 35.dp

internal enum class EmojiPage { Emoji, Stickers, Gifs }

/** The emoji page of one text field. It keeps its place while the letters are up. */
@Stable
internal class EmojiState {
    /** Null shows the panel. Text, even empty, shows the search with the letters under it. */
    var query by mutableStateOf<String?>(null)
    var sections by mutableStateOf(EmojiData.loaded)
    var page by mutableStateOf(EmojiPage.Emoji)

    /** What the GIF page shows. Nothing means what is popular now. */
    var words by mutableStateOf("")
    val scroll = LazyListState()

    /** Puts the letters away. The GIFs that were found stay. */
    fun done() {
        if (page == EmojiPage.Gifs) query?.let { words = it.trim() }
        query = null
    }
}

private class EmojiColumn(val section: Int, val items: List<Emoji>, val last: Boolean, val wide: Boolean)

/** Types an emoji into the app, also while the letters type into the search. */
private fun pick(board: Board, model: KeyboardViewModel, text: String, learns: Boolean) {
    board.feedback.key()
    if (board.editor.type(text) && learns) model.useEmoji(text)
}

/** Apple's panel: sections side by side under their titles, and the categories along the bottom. */
@Composable
internal fun EmojiPanel(board: Board, model: KeyboardViewModel, emoji: EmojiState, learns: Boolean, letters: () -> Unit, modifier: Modifier) {
    val style = board.style
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val tones by model.emojiTones.collectAsState()
    LaunchedEffect(emoji) { if (emoji.sections.isEmpty()) emoji.sections = EmojiData.load(context) }
    // Taken once, so the emoji under the finger do not move when one is used.
    val recent = remember(emoji) { if (learns) model.recentEmoji.value else emptyList() }
    val sections = remember(emoji.sections, recent) {
        if (emoji.sections.isEmpty()) return@remember emptyList()
        buildList {
            if (recent.isNotEmpty()) add(EmojiSection("Recently Used", R.drawable.f7_clock, recent.map { Emoji(it) }))
            emoji.sections.forEach { section ->
                add(section)
                // They follow the symbols and share their icon along the bottom, so all icons fit beside each other on a phone.
                if (section.icon == R.drawable.ms_emoji_symbols) add(EmojiSection("Text Faces", section.icon, TextFaces.map { Emoji(it) }))
            }
        }
    }
    val tabs = remember(sections) { sections.distinctBy { it.icon } }
    val appear by animateFloatAsState(if (sections.isEmpty()) 0f else 1f, tween(150), label = "emoji")
    val pad = board.metrics.pad != null
    val sizes = EmojiSizes.of(board)
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val bottom = if (pad) board.metrics.rowHeight else minOf(board.metrics.rowHeight, CategoryRow)
        val room = maxHeight - bottom - sizes.titleHeight
        val rows = (room / if (pad) PadEmoji.height else maxOf(board.metrics.rowHeight * .715f, SmallestEmoji)).let { Math.round(it) }.coerceIn(2, 8)
        val cell = room / rows
        val lead = if (recent.isEmpty()) sizes.edge else sizes.edge + sizes.sectionGap
        val step = columnStep(maxWidth - lead, if (pad) PadEmoji.width else cell * 1.19f, sizes.cut)
        val columns = remember(sections, rows) {
            sections.flatMapIndexed { index, section ->
                val parts = section.items.chunked(rows)
                parts.mapIndexed { at, items -> EmojiColumn(index, items, at == parts.lastIndex, items.any { it.face }) }
            }
        }
        val firsts = remember(columns) { sections.indices.map { section -> columns.indexOfFirst { it.section == section } } }
        val pages = if (GifSource.open == null) listOf(EmojiPage.Stickers) else listOf(EmojiPage.Stickers, EmojiPage.Gifs)
        val current by remember(columns) {
            derivedStateOf {
                if (emoji.page != EmojiPage.Emoji) return@derivedStateOf pages.indexOf(emoji.page)
                val shown = columns.getOrNull(emoji.scroll.firstVisibleItemIndex + 1)?.let { sections[it.section].icon }
                pages.size + tabs.indexOfFirst { it.icon == shown }.coerceAtLeast(0)
            }
        }
        Column(Modifier.fillMaxSize().graphicsLayer { alpha = appear }) {
            if (emoji.page == EmojiPage.Stickers) {
                StickerPage(board, model, Modifier.weight(1f))
            } else if (emoji.page == EmojiPage.Gifs) {
                GifGrid(board, model, emoji.words, Modifier.weight(1f))
            } else {
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    LazyRow(
                        Modifier.fillMaxSize().padding(top = sizes.titleHeight).edgeFade(emoji.scroll, vertical = false),
                        state = emoji.scroll,
                        contentPadding = PaddingValues(horizontal = sizes.edge),
                        flingBehavior = appleFling(),
                    ) {
                        items(columns, contentType = { it.wide }) { column ->
                            Column(Modifier.padding(end = if (column.last) sizes.sectionGap else 0.dp).then(if (column.wide) Modifier.width(IntrinsicSize.Max) else Modifier)) {
                                column.items.forEach { item ->
                                    EmojiCell(
                                        board, item, tones[item.text] ?: item.text, cell,
                                        if (column.wide) Modifier.fillMaxWidth().height(cell).padding(horizontal = 9.dp) else Modifier.size(step, cell),
                                        { model.setEmojiTone(item.text, it) },
                                    ) { pick(board, model, it, learns) }
                                }
                            }
                        }
                    }
                    sections.forEachIndexed { index, section ->
                        val from = firsts[index]
                        val to = firsts.getOrNull(index + 1)?.minus(1) ?: columns.lastIndex
                        Text(
                            section.title.uppercase(), color = style.title, fontSize = sizes.title, lineHeight = sizes.title * 1.25f, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false,
                            modifier = Modifier.padding(top = 3.dp).graphicsLayer {
                                val x = titleAt(emoji.scroll.layoutInfo.visibleItemsInfo, from, to, size.width, sizes.titleInset.toPx())
                                alpha = if (x == null) 0f else 1f
                                translationX = x ?: 0f
                            },
                        )
                    }
                }
            }
            val places = board.metrics.pad
            Row(Modifier.fillMaxWidth().height(bottom).padding(places?.categories ?: PaddingValues(horizontal = board.metrics.side))) {
                KeyCell(
                    board, "Letters", Color.Transparent, weight = if (pad) 1.25f else 1.2f, corner = Alignment.CenterStart.takeIf { pad }, onTap = letters,
                    track = { touch, id ->
                        board.feedback.key()
                        if (awaitLift(touch, id)) letters()
                    },
                ) { if (pad) KeyLabel("A B C", style.label, sizes.title) else KeyLabel("ABC", style.label, board.metrics.wordSize) }
                Categories(board, pages, tabs, current, { emoji.page = it }, Modifier.weight(if (places != null) 10.15f - places.hide else 7.7f)) { tab ->
                    emoji.page = EmojiPage.Emoji
                    scope.launch { emoji.scroll.scrollToItem(firsts[sections.indexOf(tab)]) }
                }
                BackspaceKey(board, weight = 1.1f, lead = 0f, bare = true)
                if (places != null) {
                    PadTap(board, "Hide keyboard", R.drawable.f7_keyboard_chevron_compact_down, places.hide, Alignment.CenterEnd, Color.Transparent, style.icon) { board.actions.pad(PadKey.Hide) }
                }
            }
        }
    }
}

/** Where a section's title goes: over its first emoji, held at the left edge, and pushed out by the section's end. */
internal fun titleAt(shown: List<LazyListItemInfo>, from: Int, to: Int, width: Float, inset: Float): Float? {
    if (shown.isEmpty() || from > shown.last().index || to < shown.first().index) return null
    val start = shown.firstOrNull { it.index == from }?.offset ?: 0
    val end = shown.firstOrNull { it.index == to }?.let { it.offset + it.size } ?: return maxOf(start.toFloat(), 0f) + inset
    return minOf(maxOf(start.toFloat(), 0f) + inset, maxOf(end - width - inset, start.toFloat() + inset - width))
}

/** How far apart the columns stand: about [usual], but always so that [cut] of the last one fits in [width]. A whole one there would look like the end. */
internal fun columnStep(width: Dp, usual: Dp, cut: Float): Dp = width / (Math.round(width / usual - cut) + cut)

/** The [pages] with pictures come first, then the sections of the emoji that have an icon of their own. */
@Composable
private fun Categories(board: Board, pages: List<EmojiPage>, tabs: List<EmojiSection>, current: Int, open: (EmojiPage) -> Unit, modifier: Modifier, go: (EmojiSection) -> Unit) {
    val scroll = rememberScrollState()
    BoxWithConstraints(modifier.fillMaxHeight()) {
        // Whole pixels. Rounded up, the icons would not fit by a pixel, and the row would scroll and fade the last one.
        val density = LocalDensity.current
        val step = with(density) { maxOf(((maxWidth - CircleReach * 2) / (pages.size + tabs.size)).toPx().toInt(), CategoryPitch.roundToPx()) }
        val pitch = with(density) { step.toDp() }
        LaunchedEffect(current, step) {
            // The chosen icon comes into view when it is outside.
            val left = current * step
            if (left < scroll.value) scroll.animateScrollTo((left - step / 2).coerceAtLeast(0))
            else if (left + step > scroll.value + scroll.viewportSize) scroll.animateScrollTo(left + step * 3 / 2 - scroll.viewportSize)
        }
        if (tabs.isEmpty()) return@BoxWithConstraints
        Row(Modifier.fillMaxSize().edgeFade(scroll, vertical = false).horizontalScroll(scroll, flingBehavior = appleFling()).padding(horizontal = CircleReach)) {
            pages.forEachIndexed { index, page ->
                if (page == EmojiPage.Gifs) CategoryIcon(board, "GIFs", null, current == index, pitch) { open(page) }
                else CategoryIcon(board, "Stickers", R.drawable.f7_sticker, current == index, pitch) { open(page) }
            }
            tabs.forEachIndexed { index, tab -> CategoryIcon(board, tab.title, tab.icon, current == pages.size + index, pitch) { go(tab) } }
        }
    }
}

/** How far the circle behind the chosen icon may reach over the room of that icon, at each side. */
private val CircleReach = 1.5.dp

/** Only the GIFs have no [icon]. */
@Composable
private fun CategoryIcon(board: Board, title: String, icon: Int?, chosen: Boolean, width: Dp, onClick: () -> Unit) {
    val style = board.style
    Box(
        Modifier
            .width(width)
            .fillMaxHeight()
            .clearAndSetSemantics {
                contentDescription = title
                role = Role.Tab
                selected = chosen
                onClick { onClick(); true }
            }
            .clickable(remember { MutableInteractionSource() }, indication = null) {
                board.feedback.key()
                onClick()
            },
        contentAlignment = Alignment.Center,
    ) {
        val sizes = EmojiSizes.of(board)
        Box(Modifier.requiredSize(minOf(sizes.circle, width + CircleReach * 2)).background(if (chosen) style.tab else Color.Transparent, CircleShape), contentAlignment = Alignment.Center) {
            val tint = if (chosen) style.tabIcon else style.otherTab
            if (icon == null) KeyLabel("GIF", tint, (sizes.icon.value * .65f).sp)
            else Icon(painterResource(Filled[icon].takeIf { style.dark } ?: icon), contentDescription = null, tint = tint, modifier = Modifier.size(sizes.icon))
        }
    }
}

/** Apple fills these icons in Dark. The others look the same in both. */
private val Filled = mapOf(
    R.drawable.ms_mood to R.drawable.ms_mood_fill,
    R.drawable.ms_cruelty_free to R.drawable.ms_cruelty_free_fill,
    R.drawable.ms_fastfood to R.drawable.ms_fastfood_fill,
    R.drawable.ms_sports_soccer to R.drawable.ms_sports_soccer_fill,
    R.drawable.ms_emoji_transportation to R.drawable.ms_emoji_transportation_fill,
    R.drawable.ms_emoji_objects to R.drawable.ms_emoji_objects_fill,
    R.drawable.ms_flag to R.drawable.ms_flag_fill,
)

/** Tap types it. Hold offers its skin tones, and the finger slides to one as on the letter keys. */
@Composable
private fun EmojiCell(board: Board, emoji: Emoji, shown: String, cell: Dp, modifier: Modifier, tone: (String) -> Unit, pick: (String) -> Unit) {
    val touch = remember { KeyTouch() }
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    val scope = rememberCoroutineScope()
    val pop = remember { Animatable(1f) }
    val chosen by rememberUpdatedState(shown)
    fun use(text: String) {
        pick(text)
        scope.launch {
            pop.snapTo(1.3f)
            pop.animateTo(1f, spring(dampingRatio = .6f, stiffness = 500f))
        }
    }
    Box(
        modifier
            .onGloballyPositioned { place[0] = it }
            .clearAndSetSemantics {
                contentDescription = emoji.name
                role = Role.Button
                onClick { use(chosen); true }
            }
            .pointerInput(emoji, board) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    try {
                        val lifted = try {
                            withTimeout(board.prefs.longPressMs.toLong()) { waitForUpOrCancellation() }
                        } catch (_: PointerEventTimeoutCancellationException) {
                            val variants = emoji.variants
                            if (variants.isNotEmpty()) {
                                // Measured only here. In a scroll every emoji has a new place on each frame.
                                touch.cell = place[0]?.boundsInRoot() ?: return@awaitEachGesture
                                touch.key = touch.cell
                                choose(board, touch, down.id, Choices(variants, variants.indexOf(chosen).coerceAtLeast(0)))
                                touch.pending?.let {
                                    tone(it)
                                    use(it)
                                }
                                return@awaitEachGesture
                            }
                            waitForUpOrCancellation()
                        }
                        if (lifted != null) {
                            lifted.consume()
                            use(chosen)
                        }
                    } finally {
                        board.release(touch)
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        KeyLabel(
            // Never bigger than the emoji of an iPad.
            shown, board.style.label, if (emoji.face) 15.sp else minOf(cell.value * .725f, 42f).sp,
            Modifier.graphicsLayer {
                scaleX = pop.value
                scaleY = pop.value
            },
        )
    }
}

/** The search field, in the place of the tools while the emoji are open. For GIFs it works once their search is on. */
@Composable
internal fun RowScope.EmojiField(board: Board, emoji: EmojiState, gifs: Boolean) {
    val style = board.style
    // KLIPY asks for its name in this place.
    val name = if (emoji.page == EmojiPage.Gifs) "Search KLIPY" else "Search Emoji"
    val enabled = emoji.page != EmojiPage.Gifs || gifs
    val typing = emoji.query != null
    val text = emoji.query ?: if (emoji.page == EmojiPage.Gifs) emoji.words else ""
    val open = { if (emoji.query == null) emoji.query = text }
    val clear = { if (typing) emoji.query = "" else emoji.words = "" }
    Row(
        Modifier.weight(1f).height(36.dp).background(style.field, RoundedCornerShape(13.dp)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .fillMaxHeight()
                .actionSemantics(if (text.isEmpty()) name else "$name, $text", enabled, open)
                .clip(RoundedCornerShape(13.dp))
                .clickable(remember { MutableInteractionSource() }, indication = null, enabled = enabled) {
                    if (!typing) board.feedback.key()
                    open()
                }
                .padding(start = 18.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val hint = if (enabled) style.hint else style.hint.copy(alpha = style.hint.alpha / 2)
            Icon(painterResource(R.drawable.f7_search), contentDescription = null, tint = hint, modifier = Modifier.size(19.dp))
            Spacer(Modifier.width(6.dp))
            if (text.isEmpty()) {
                if (typing) Caret(style.tint)
                Text(name, color = hint, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            } else {
                Text(text, color = style.label, fontSize = 17.sp, maxLines = 1, softWrap = false, overflow = TextOverflow.StartEllipsis, modifier = Modifier.weight(1f, fill = false))
                if (typing) Caret(style.tint)
            }
        }
        if (text.isNotEmpty()) {
            Box(
                Modifier
                    .width(40.dp)
                    .fillMaxHeight()
                    .actionSemantics("Clear the search", true, clear)
                    .clickable(remember { MutableInteractionSource() }, indication = null) {
                        board.feedback.key()
                        clear()
                    },
                contentAlignment = Alignment.Center,
            ) { Icon(painterResource(R.drawable.f7_xmark_circle_fill), contentDescription = null, tint = style.hint, modifier = Modifier.size(19.dp)) }
        }
    }
}

/** It takes no room, so the words beside it do not move when it comes. */
@Composable
private fun Caret(color: Color) {
    var on by remember { mutableStateOf(true) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(530)
            on = !on
        }
    }
    Spacer(Modifier.size(0.dp, 20.dp).drawBehind { if (on) drawRect(color, Offset(-1.dp.toPx(), 0f), Size(2.dp.toPx(), size.height)) })
}

/** What the search found, in one row: over the letters, on an iPad beside the field. Before the first letter it offers the recent ones, or the first smileys. */
@Composable
internal fun EmojiResults(board: Board, model: KeyboardViewModel, emoji: EmojiState, learns: Boolean, modifier: Modifier) {
    val sizes = EmojiSizes.of(board)
    val query = emoji.query.orEmpty()
    val tones by model.emojiTones.collectAsState()
    val found = remember(query, emoji.sections) {
        if (query.isNotBlank()) return@remember EmojiData.search(emoji.sections, query)
        (if (learns) model.recentEmoji.value else emptyList()).map { Emoji(it) }.ifEmpty { emoji.sections.firstOrNull()?.items.orEmpty().take(24) }
    }
    val scroll = remember(query) { LazyListState() }
    Box(modifier.height(ResultsHeight), contentAlignment = Alignment.Center) {
        if (found.isEmpty() && query.isNotBlank()) Text("No Emoji Found", color = board.style.hint, fontSize = 15.sp)
        LazyRow(Modifier.fillMaxSize().edgeFade(scroll, vertical = false), state = scroll, contentPadding = PaddingValues(horizontal = sizes.edge), flingBehavior = appleFling()) {
            items(found, key = { it.text }) { item ->
                EmojiCell(
                    board, item, tones[item.text] ?: item.text, sizes.found.height,
                    Modifier.height(ResultsHeight).then(if (item.face) Modifier.padding(horizontal = 9.dp) else Modifier.width(sizes.found.width)),
                    { model.setEmojiTone(item.text, it) },
                ) { pick(board, model, it, learns) }
            }
        }
    }
}
