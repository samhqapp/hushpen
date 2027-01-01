package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.HushpenTheme
import kotlinx.coroutines.flow.first
import kotlin.math.roundToInt

internal enum class Panel { None, Quick, Clipboard, Presets, Language, Emoji }

/** What one opening of the keyboard shows. The service holds it, because Android builds the view again when the screen turns. */
internal class Opening(stickers: Boolean = false) {
    val panel = mutableStateOf(if (stickers) Panel.Emoji else Panel.None)
    val fromQuick = mutableStateOf(false)
    val emoji = EmojiState().apply { if (stickers) page = EmojiPage.Stickers }
}

@Composable
internal fun HushpenKeyboard(
    model: KeyboardViewModel,
    enterKey: EnterKey,
    actions: KeyboardActions,
    traits: EditorTraits = EditorTraits(),
    onAppearance: (dark: Boolean) -> Unit = {},
    /** How many pixels of the app the open quick settings cover on top of the keyboard's usual height. */
    onCover: (Int) -> Unit = {},
) {
    val prefs by model.prefs.collectAsState()
    val systemDark = isSystemInDarkTheme()
    val dark = when (prefs.theme) {
        KeyboardTheme.System -> systemDark
        KeyboardTheme.Light -> false
        KeyboardTheme.Dark -> true
    }
    val style = if (dark) KeyboardStyle.Dark else KeyboardStyle.Light
    LaunchedEffect(dark) { onAppearance(dark) }
    HushpenTheme(dark, style.controls) {
        CompositionLocalProvider(
            // As on iOS: keys keep their places in every language, and the height setting makes labels bigger, not the text size.
            LocalLayoutDirection provides LayoutDirection.Ltr,
            LocalDensity provides Density(LocalDensity.current.density, fontScale = 1f),
        ) { Keyboard(model, prefs, style, enterKey, actions, traits, onCover) }
    }
}

@Composable
private fun Keyboard(
    model: KeyboardViewModel, prefs: KeyboardPrefs, style: KeyboardStyle, enterKey: EnterKey, actions: KeyboardActions, traits: EditorTraits, onCover: (Int) -> Unit,
) {
    val state by model.state.collectAsState()
    val screen = LocalConfiguration.current
    val tablet = EditorTraits.tablet(screen.smallestScreenWidthDp)
    val metrics = KeyMetrics.of(prefs.heightStep, KeyScreen.of(tablet, screen.screenWidthDp, screen.screenHeightDp), screen.screenWidthDp)
    val view = LocalView.current
    val feedback = remember(view) { KeyFeedback(view) }
    val scope = rememberCoroutineScope()
    val board = remember(style, metrics, feedback, actions, scope, model) {
        Board(style, metrics, feedback, actions, scope) { model.state.value.run { shift || capsLock } }
    }
    val drag = remember(scope) { ToolDrag(scope) }
    val opening = traits.opening
    val emoji = opening.emoji
    var panel by opening.panel
    var fromQuick by opening.fromQuick

    /** Shows a panel, or the keys again when it is already open. */
    fun show(next: Panel) {
        board.menu = null
        fromQuick = panel == Panel.Quick && (next == Panel.Presets || next == Panel.Language)
        panel = if (panel == next) Panel.None else next
        emoji.done()
    }
    val run: (ToolbarItem) -> Unit = { item ->
        when (item) {
            ToolbarItem.Clipboard -> show(Panel.Clipboard)
            ToolbarItem.Presets -> if (cleansSelection(state, panel)) {
                if (panel == Panel.Quick) panel = Panel.None
                model.cleanSelection()
            } else show(Panel.Presets)
            ToolbarItem.Language -> show(Panel.Language)
            ToolbarItem.PasteLast -> model.pasteLast()
            ToolbarItem.Undo -> actions.undo()
            ToolbarItem.Redo -> actions.redo()
            ToolbarItem.Edit -> model.editSelection()
            ToolbarItem.KeyboardPicker -> actions.showKeyboardPicker()
            ToolbarItem.ReadAloud -> model.readAloud()
        }
    }
    val searching = panel == Panel.Emoji && emoji.query != null
    val search = remember(actions, emoji) {
        actions.into({ emoji.query.orEmpty() }, { text -> emoji.query = text; model.typed() }, emoji::done)
    }
    // As on an iPad: the found emoji stand beside the search field, and the keyboard keeps its height.
    val beside = metrics.pad != null
    val found = when {
        // On a phone held sideways the app keeps some room over the GIFs.
        emoji.page == EmojiPage.Gifs -> minOf(GifHeight, screen.screenHeightDp.dp * .16f)
        beside -> 0.dp
        else -> ResultsHeight
    }
    LaunchedEffect(searching) { model.searchKeys(searching) }
    SideEffect {
        feedback.prefs = prefs
        board.prefs = prefs
        board.borders = prefs.keyBorders
        board.search = if (searching) search else null
        drag.editing = panel == Panel.Quick
    }
    LaunchedEffect(state.phase) {
        when (state.phase) {
            "done" -> feedback.confirm()
            "failed" -> feedback.reject()
        }
    }
    // The listener for the tools stays through every opening, and each opening has its own pages.
    val pins by rememberUpdatedState(prefs.pins)
    val now by rememberUpdatedState(state)
    val use by rememberUpdatedState(run)
    val edit by rememberUpdatedState({ if (panel != Panel.Quick) show(Panel.Quick) })
    val height = metrics.areaHeight(if (prefs.numberRow) 5 else 4)
    // Android's own row under the keys, with its hide and switch buttons, counts as a tappable element.
    val systemBars = WindowInsets.navigationBars.union(WindowInsets.tappableElement).union(WindowInsets.displayCutout).only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom)
    // Android can tell about that row only while it already lays the window out. The window then misses that the board has grown,
    // stays too low for it, and the row covers the keys. So it is asked to measure again after that.
    val under = systemBars.getBottom(LocalDensity.current)
    LaunchedEffect(view, under) { view.requestLayout() }
    val wide = screen.screenWidthDp.dp * (if (prefs.oneHanded == OneHanded.Off) 1f else KeyMetrics.OneHandedWidth) >= KeyMetrics.Columns
    val most = screen.screenHeightDp.dp * KeyMetrics.TallestBoard - metrics.barRoom
    val tall = maxOf(height, minOf(if (wide) KeyMetrics.ColumnsHeight else height + KeyMetrics.PanelRoom, most))
    val raised = panel == Panel.Quick || fromQuick
    val target = if (raised) with(LocalDensity.current) { (tall - height).toPx() } else 0f
    // The window gets its new height once, and the board rises or sinks inside it.
    var room by remember(opening) { mutableFloatStateOf(0f) }
    val lift = remember(opening) { Animatable(0f) }
    LaunchedEffect(lift, target) {
        // Holding a tool opens the settings too. The bar stays under that finger until it lifts.
        if (target > lift.value) snapshotFlow { drag.item }.first { it == null }
        room = maxOf(room, target)
        lift.animateTo(target, tween(260))
        room = target
    }

    Box(
        Modifier
            .fillMaxWidth()
            .onGloballyPositioned { board.frame = it.boundsInRoot() }
            .toolTouch(board, drag, { pins }, { it.enabled(now) && !it.waits(now, panel) }, { edit() }, { use(it) }) { order -> model.update { it.copy(pins = order) } },
    ) {
        Column(
            Modifier
                .layout { measurable, constraints ->
                    val content = measurable.measure(constraints)
                    val cover = room.roundToInt()
                    // Told here because Android asks for it right after this layout, so the app behind never sees only one of the two.
                    onCover(cover)
                    val top = KeyMetrics.Headroom.roundToPx() + cover - lift.value.roundToInt()
                    layout(content.width, content.height + top) { content.place(0, top) }
                }
                .fillMaxWidth()
                .background(style.board, KeyMetrics.Board)
                .drawBehind {
                    val line = 1.dp.toPx()
                    val radius = KeyMetrics.BoardRadius.toPx()
                    drawRoundRect(style.edge, Offset(-line, line / 2), Size(size.width + line * 2, size.height + radius * 2), CornerRadius(radius), Stroke(line))
                }
                .clip(KeyMetrics.Board)
                .windowInsetsPadding(systemBars),
        ) {
            Box {
                Row(Modifier.fillMaxWidth()) {
                    if (prefs.oneHanded == OneHanded.Right) SideStrip(board, model, OneHanded.Right)
                    Column(Modifier.weight(KeyMetrics.OneHandedWidth)) {
                        BoardBar(
                            opening, state, prefs, model, board, drag, panel, run, { show(Panel.Quick) },
                            if (panel == Panel.Emoji) ({
                                EmojiField(board, emoji, prefs.gifs)
                                if (beside) Box(Modifier.weight(1.6f)) {
                                    if (searching && emoji.page != EmojiPage.Gifs) EmojiResults(board, model, emoji, traits.learns, Modifier.fillMaxWidth())
                                }
                            }) else null,
                        )
                        Pages(
                            opening,
                            panel,
                            fadeIn(tween(140)),
                            fadeOut(tween(100)),
                            // Each page keeps its own height while the board moves, so no key is laid out again.
                            Modifier.clipToBounds().layout { measurable, constraints ->
                                val content = measurable.measure(constraints.copy(minHeight = 0, maxHeight = Constraints.Infinity))
                                val shown = (if (searching) height + found else height).roundToPx() + lift.value.roundToInt()
                                layout(content.width, shown) { content.place(0, 0) }
                            },
                        ) { shown ->
                            when {
                                shown == Panel.Emoji && emoji.query == null ->
                                    EmojiPanel(board, model, emoji, traits.learns, { model.letters(); panel = Panel.None }, Modifier.height(height))
                                shown == Panel.Emoji -> Column {
                                    val gifs = emoji.page == EmojiPage.Gifs
                                    if (gifs) GifStrip(board, model.gifs, model.sending, model::sendGif, emoji.query.orEmpty(), found)
                                    else if (!beside) EmojiResults(board, model, emoji, traits.learns, Modifier.fillMaxWidth())
                                    KeyArea(board, model, state, prefs, if (gifs) SearchGifs else SearchDone, emoji::done, { show(Panel.Quick) }, voice = false)
                                }
                                shown == Panel.None -> KeyArea(board, model, state, prefs, enterKey, { show(Panel.Emoji) }, { show(Panel.Quick) }, field = traits.field)
                                else -> {
                                    val high = remember { raised }
                                    PanelArea(shown, board, model, prefs, state, drag, wide, if (fromQuick) ({ show(Panel.Quick) }) else null, ::show, run, Modifier.height(if (high) tall else height))
                                }
                            }
                        }
                    }
                    if (prefs.oneHanded == OneHanded.Left) SideStrip(board, model, OneHanded.Left)
                }
                if (prefs.resizeHandle) ResizeEdge(board, model)
            }
        }
        PopupLayer(board)
        MenuLayer(board, prefs.oneHanded)
        DragLayer(drag, board)
    }
}

/**
 * Fades from one page to the next. A keyboard that opens again shows its page at once instead: the one it was closed on
 * would still be there for a moment.
 */
@Composable
internal fun <T> Pages(opening: Opening, page: T, enter: EnterTransition, exit: ExitTransition, modifier: Modifier, content: @Composable (T) -> Unit) =
    AnimatedContent(
        opening to page,
        modifier,
        transitionSpec = {
            (if (initialState.first == targetState.first) enter togetherWith exit else EnterTransition.None togetherWith ExitTransition.None) using null
        },
        label = "page",
        contentKey = { it.second },
    ) { (from, shown) -> if (from == opening) content(shown) }

private val SearchDone = EnterKey("Done", R.drawable.f7_checkmark, action = true)
private val SearchGifs = EnterKey("Search", R.drawable.f7_search, action = true)
private val GifHeight = 92.dp

/** The free side of a one-handed keyboard. Its arrow brings back the full width, as on iOS. */
@Composable
private fun RowScope.SideStrip(board: Board, model: KeyboardViewModel, hand: OneHanded) {
    Box(Modifier.weight(1f - KeyMetrics.OneHandedWidth).align(Alignment.CenterVertically), contentAlignment = Alignment.Center) {
        BarButton(board, if (hand == OneHanded.Left) R.drawable.f7_chevron_right else R.drawable.f7_chevron_left, "Full width keyboard") {
            model.update { it.copy(oneHanded = OneHanded.Off) }
        }
    }
}

/** Drag the top edge of the board up or down to change its height. It shows nothing until a finger moves on it. */
@Composable
private fun ResizeEdge(board: Board, model: KeyboardViewModel) {
    val style = board.style
    var target by remember { mutableIntStateOf(-1) }
    val current by rememberUpdatedState(board.prefs.heightStep)
    Box(
        Modifier
            .fillMaxWidth()
            .height(board.metrics.barTop + KeyMetrics.EdgeReach)
            .clearAndSetSemantics {
                contentDescription = "Keyboard height"
                stateDescription = "${current + 1} of ${KeyboardPrefs.HeightSteps}"
                onClick(label = "Make taller") {
                    model.update { it.copy(heightStep = (it.heightStep + 1) % KeyboardPrefs.HeightSteps) }
                    true
                }
            }
            .pointerInput(board, model) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    val start = current
                    val step = KeyMetrics.ResizeStep.toPx()
                    try {
                        while (true) {
                            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                            change.consume()
                            if (!change.pressed) break
                            val next = (start + ((down.position.y - change.position.y) / step).roundToInt()).coerceIn(0, KeyboardPrefs.HeightSteps - 1)
                            if (next != target && (target >= 0 || next != start)) {
                                target = next
                                board.feedback.step()
                            }
                        }
                        val chosen = target
                        if (chosen >= 0 && chosen != start) model.update { it.copy(heightStep = chosen) }
                    } finally {
                        target = -1
                    }
                }
            }
            .drawBehind {
                val picked = target
                if (picked < 0) return@drawBehind
                val gap = 14.dp.toPx()
                val left = (size.width - gap * (KeyboardPrefs.HeightSteps - 1)) / 2
                for (index in 0 until KeyboardPrefs.HeightSteps) {
                    drawCircle(if (index == picked) style.tint else style.hint, (if (index == picked) 4.5f else 3f).dp.toPx(), Offset(left + gap * index, size.height / 2))
                }
            },
    )
}
