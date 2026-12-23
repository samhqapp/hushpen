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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.pointerInput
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.edgeFade
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private val TitleHeight = 21.dp
private val SectionGap = 14.dp
private val CategoryPitch = 38.dp
private val EdgePadding = 3.dp
internal val ResultsHeight = 46.dp

/** The emoji page of one text field. It keeps its place while the letters are up. */
@Stable
internal class EmojiState {
    /** Null shows the panel. Text, even empty, shows the search with the letters under it. */
    var query by mutableStateOf<String?>(null)
    var sections by mutableStateOf<List<EmojiSection>>(emptyList())
    var stickers by mutableStateOf(false)
    val scroll = LazyListState()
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
            addAll(emoji.sections)
            add(EmojiSection("Text Faces", 0, TextFaces.map { Emoji(it) }))
        }
    }
    val appear by animateFloatAsState(if (sections.isEmpty()) 0f else 1f, tween(150), label = "emoji")
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val room = maxHeight - board.metrics.rowHeight - TitleHeight
        val rows = (room / (board.metrics.rowHeight * .715f)).let { Math.round(it) }.coerceIn(2, 8)
        val cell = room / rows
        val columns = remember(sections, rows) {
            sections.flatMapIndexed { index, section ->
                val parts = section.items.chunked(rows)
                parts.mapIndexed { at, items -> EmojiColumn(index, items, at == parts.lastIndex, items.any { it.face }) }
            }
        }
        val firsts = remember(columns) { sections.indices.map { section -> columns.indexOfFirst { it.section == section } } }
        val current by remember(columns) { derivedStateOf { if (emoji.stickers) -1 else columns.getOrNull(emoji.scroll.firstVisibleItemIndex + 1)?.section ?: 0 } }
        Column(Modifier.fillMaxSize().graphicsLayer { alpha = appear }) {
            if (emoji.stickers) {
                StickerPage(board, model, Modifier.weight(1f))
            } else {
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    LazyRow(
                        Modifier.fillMaxSize().padding(top = TitleHeight).edgeFade(emoji.scroll, vertical = false),
                        state = emoji.scroll,
                        contentPadding = PaddingValues(horizontal = EdgePadding),
                    ) {
                        items(columns, contentType = { it.wide }) { column ->
                            Column(Modifier.padding(end = if (column.last) SectionGap else 0.dp).then(if (column.wide) Modifier.width(IntrinsicSize.Max) else Modifier)) {
                                column.items.forEach { item ->
                                    EmojiCell(
                                        board, item, tones[item.text] ?: item.text, cell,
                                        if (column.wide) Modifier.fillMaxWidth().height(cell).padding(horizontal = 9.dp) else Modifier.size(cell * 1.19f, cell),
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
                            section.title.uppercase(), color = style.hint, fontSize = 12.sp, lineHeight = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, softWrap = false,
                            modifier = Modifier.padding(top = 3.dp).graphicsLayer {
                                val x = titleAt(emoji.scroll.layoutInfo.visibleItemsInfo, from, to, size.width, 12.dp.toPx())
                                alpha = if (x == null) 0f else 1f
                                translationX = x ?: 0f
                            },
                        )
                    }
                }
            }
            Row(Modifier.fillMaxWidth().height(board.metrics.rowHeight).padding(horizontal = board.metrics.side)) {
                KeyCell(
                    board, "Letters", Color.Transparent, weight = 1.25f, onTap = letters,
                    track = { touch, id ->
                        board.feedback.key()
                        if (awaitLift(touch, id)) letters()
                    },
                ) { KeyLabel("ABC", style.label, board.metrics.wordSize) }
                Categories(board, sections, current, emoji, Modifier.weight(7.5f)) { index ->
                    emoji.stickers = false
                    scope.launch { emoji.scroll.scrollToItem(firsts[index]) }
                }
                BackspaceKey(board, weight = 1.25f, lead = 0f, fill = Color.Transparent)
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

@Composable
private fun Categories(board: Board, sections: List<EmojiSection>, current: Int, emoji: EmojiState, modifier: Modifier, go: (Int) -> Unit) {
    val scroll = rememberScrollState()
    BoxWithConstraints(modifier.fillMaxHeight()) {
        val pitch = (maxWidth / (sections.size + 1)).coerceAtLeast(CategoryPitch)
        val step = with(LocalDensity.current) { pitch.roundToPx() }
        LaunchedEffect(current, step) {
            // The sticker page is the last icon. The chosen icon comes into view when it is outside.
            val at = if (current < 0) sections.size else current
            val left = at * step
            if (left < scroll.value) scroll.animateScrollTo((left - step / 2).coerceAtLeast(0))
            else if (left + step > scroll.value + scroll.viewportSize) scroll.animateScrollTo(left + step * 3 / 2 - scroll.viewportSize)
        }
        Row(Modifier.fillMaxSize().edgeFade(scroll, vertical = false).horizontalScroll(scroll)) {
            sections.forEachIndexed { index, section -> CategoryIcon(board, section.title, section.icon, current == index, pitch) { go(index) } }
            if (sections.isNotEmpty()) CategoryIcon(board, "Stickers", R.drawable.f7_sticker, current < 0, pitch) { emoji.stickers = true }
        }
    }
}

@Composable
private fun CategoryIcon(board: Board, title: String, icon: Int, chosen: Boolean, width: Dp, onClick: () -> Unit) {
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
        Box(Modifier.size(30.dp).background(if (chosen) style.picked else Color.Transparent, CircleShape), contentAlignment = Alignment.Center) {
            val tint = if (chosen) style.label else style.hint
            if (icon == 0) KeyLabel(":)", tint, 16.sp) else Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(20.dp))
        }
    }
}

/** Tap types it. Hold offers its skin tones, and the finger slides to one as on the letter keys. */
@Composable
private fun EmojiCell(board: Board, emoji: Emoji, shown: String, cell: Dp, modifier: Modifier, tone: (String) -> Unit, pick: (String) -> Unit) {
    val touch = remember { KeyTouch() }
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
            .onGloballyPositioned {
                touch.cell = it.boundsInRoot()
                touch.key = touch.cell
            }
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
            shown, board.style.label, if (emoji.face) 15.sp else (cell.value * .725f).sp,
            Modifier.graphicsLayer {
                scaleX = pop.value
                scaleY = pop.value
            },
        )
    }
}

/** The search field, in the place of the tools while the emoji are open. */
@Composable
internal fun RowScope.EmojiField(board: Board, emoji: EmojiState) {
    val style = board.style
    val query = emoji.query
    val open = { if (emoji.query == null) emoji.query = "" }
    Row(
        Modifier.weight(1f).padding(start = 2.dp).height(36.dp).background(style.field, RoundedCornerShape(13.dp)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .fillMaxHeight()
                .actionSemantics(if (query.isNullOrEmpty()) "Search Emoji" else "Search Emoji, $query", true, open)
                .clip(RoundedCornerShape(13.dp))
                .clickable(remember { MutableInteractionSource() }, indication = null) {
                    if (query == null) board.feedback.key()
                    open()
                }
                .padding(start = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(R.drawable.f7_search), contentDescription = null, tint = style.hint, modifier = Modifier.size(19.dp))
            Spacer(Modifier.width(6.dp))
            if (query.isNullOrEmpty()) {
                if (query != null) Caret(style.action)
                Text("Search Emoji", color = style.hint, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            } else {
                Text(query, color = style.label, fontSize = 17.sp, maxLines = 1, softWrap = false, overflow = TextOverflow.StartEllipsis, modifier = Modifier.weight(1f, fill = false))
                Caret(style.action)
            }
        }
        if (query != null) {
            Box(
                Modifier
                    .width(40.dp)
                    .fillMaxHeight()
                    .actionSemantics("Close the search", true) { emoji.query = null }
                    .clickable(remember { MutableInteractionSource() }, indication = null) {
                        board.feedback.key()
                        emoji.query = null
                    },
                contentAlignment = Alignment.Center,
            ) { Icon(painterResource(R.drawable.f7_xmark_circle_fill), contentDescription = null, tint = style.hint, modifier = Modifier.size(19.dp)) }
        }
    }
}

@Composable
private fun Caret(color: Color) {
    var on by remember { mutableStateOf(true) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(530)
            on = !on
        }
    }
    Box(Modifier.padding(horizontal = 1.dp).size(2.dp, 20.dp).background(if (on) color else Color.Transparent))
}

/** What the search found, in one row over the letters. Before the first letter it offers the recent ones. */
@Composable
internal fun EmojiResults(board: Board, model: KeyboardViewModel, emoji: EmojiState, learns: Boolean) {
    val query = emoji.query.orEmpty()
    val tones by model.emojiTones.collectAsState()
    val found = remember(query, emoji.sections) {
        if (query.isBlank()) (if (learns) model.recentEmoji.value else emptyList()).map { Emoji(it) } else EmojiData.search(emoji.sections, query)
    }
    val scroll = remember(query) { LazyListState() }
    Box(Modifier.fillMaxWidth().height(ResultsHeight), contentAlignment = Alignment.Center) {
        if (found.isEmpty() && query.isNotBlank()) Text("No Emoji Found", color = board.style.hint, fontSize = 15.sp)
        LazyRow(Modifier.fillMaxSize().edgeFade(scroll, vertical = false), state = scroll, contentPadding = PaddingValues(horizontal = EdgePadding)) {
            items(found, key = { it.text }) { item ->
                EmojiCell(
                    board, item, tones[item.text] ?: item.text, 40.dp,
                    Modifier.height(ResultsHeight).then(if (item.face) Modifier.padding(horizontal = 9.dp) else Modifier.width(47.dp)),
                    { model.setEmojiTone(item.text, it) },
                ) { pick(board, model, it, learns) }
            }
        }
    }
}
