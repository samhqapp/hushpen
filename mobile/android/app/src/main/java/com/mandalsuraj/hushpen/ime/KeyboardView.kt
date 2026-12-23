package com.mandalsuraj.hushpen.ime

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateDpAsState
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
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
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.HushpenTheme
import kotlin.math.roundToInt

internal enum class Panel { None, Quick, Clipboard, Presets, Language, Emoji }

@Composable
fun HushpenKeyboard(
    model: KeyboardViewModel,
    enterKey: EnterKey,
    actions: KeyboardActions,
    traits: EditorTraits = EditorTraits(),
    onAppearance: (dark: Boolean) -> Unit = {},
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
        ) { Keyboard(model, prefs, style, enterKey, actions, traits) }
    }
}

@Composable
private fun Keyboard(model: KeyboardViewModel, prefs: KeyboardPrefs, style: KeyboardStyle, enterKey: EnterKey, actions: KeyboardActions, traits: EditorTraits) {
    val state by model.state.collectAsState()
    val screen = LocalConfiguration.current
    val tablet = EditorTraits.tablet(screen.smallestScreenWidthDp)
    val metrics = KeyMetrics.of(prefs.heightStep, KeyScreen.of(tablet, screen.screenWidthDp, screen.screenHeightDp))
    val view = LocalView.current
    val feedback = remember(view) { KeyFeedback(view) }
    val scope = rememberCoroutineScope()
    val board = remember(style, metrics, feedback, actions, scope) { Board(style, metrics, feedback, actions, scope) }
    val drag = remember(scope) { ToolDrag(scope) }
    val emoji = remember(traits.session) { EmojiState() }
    var panel by remember(traits.session) { mutableStateOf(Panel.None) }
    var fromQuick by remember(traits.session) { mutableStateOf(false) }

    /** Shows a panel, or the keys again when it is already open. */
    fun show(next: Panel) {
        board.menu = null
        fromQuick = panel == Panel.Quick && (next == Panel.Presets || next == Panel.Language)
        panel = if (panel == next) Panel.None else next
        emoji.query = null
    }
    val run: (ToolbarItem) -> Unit = { item ->
        when (item) {
            ToolbarItem.Clipboard -> show(Panel.Clipboard)
            ToolbarItem.Presets -> show(Panel.Presets)
            ToolbarItem.Language -> show(Panel.Language)
            ToolbarItem.PasteLast -> model.pasteLast()
            ToolbarItem.Undo -> actions.undo()
            ToolbarItem.Edit -> model.editSelection()
            ToolbarItem.KeyboardPicker -> actions.showKeyboardPicker()
            ToolbarItem.ReadAloud -> model.readAloud()
        }
    }
    val searching = panel == Panel.Emoji && emoji.query != null
    val search = remember(actions, emoji) {
        actions.into({ emoji.query.orEmpty() }, { text -> emoji.query = text; model.typed() }, { emoji.query = null })
    }
    LaunchedEffect(searching) { model.searchKeys(searching) }
    LaunchedEffect(traits.session) {
        if (!model.backToStickers()) return@LaunchedEffect
        emoji.stickers = true
        panel = Panel.Emoji
    }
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
    val pins by rememberUpdatedState(prefs.pins)
    val now by rememberUpdatedState(state)
    val height = metrics.areaHeight(if (prefs.numberRow) 5 else 4)
    // Android's own row under the keys, with its hide and switch buttons, counts as a tappable element.
    val systemBars = WindowInsets.navigationBars.union(WindowInsets.tappableElement).union(WindowInsets.displayCutout).only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom)
    // On a wide screen these sit at the right, under the gear, and the keys stay in view.
    val beside = screen.screenWidthDp.dp >= KeyMetrics.SideBySide && (panel == Panel.Quick || panel == Panel.Presets || panel == Panel.Language)

    Box(
        Modifier
            .fillMaxWidth()
            .onGloballyPositioned { board.frame = it.boundsInRoot() }
            .toolTouch(board, drag, { pins }, { it.enabled(now) }, { if (panel != Panel.Quick) show(Panel.Quick) }, run) { order -> model.update { it.copy(pins = order) } },
    ) {
        Column(
            Modifier
                .padding(top = KeyMetrics.Headroom)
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
            ResizeHandle(board, model, prefs.resizeHandle)
            Row(Modifier.fillMaxWidth()) {
                if (prefs.oneHanded == OneHanded.Right) SideStrip(board, model, OneHanded.Right)
                Column(Modifier.weight(KeyMetrics.OneHandedWidth)) {
                    BoardBar(
                        state, prefs, model, board, drag, panel, run, { show(Panel.Quick) },
                        if (panel == Panel.Emoji) ({ EmojiField(board, emoji) }) else null,
                    )
                    Row(Modifier.height(if (searching) height + ResultsHeight else height)) {
                        AnimatedContent(
                            if (beside) Panel.None else panel,
                            Modifier.weight(1f),
                            transitionSpec = { fadeIn(tween(140)) togetherWith fadeOut(tween(100)) using null },
                            label = "panel",
                        ) { shown ->
                            when {
                                shown == Panel.Emoji && emoji.query == null ->
                                    EmojiPanel(board, model, emoji, traits.learns, { model.letters(); panel = Panel.None }, Modifier.height(height))
                                shown == Panel.Emoji -> Column {
                                    EmojiResults(board, model, emoji, traits.learns)
                                    KeyArea(board, model, state, prefs, SearchDone, { emoji.query = null }, { show(Panel.Quick) }, voice = false)
                                }
                                shown == Panel.None -> KeyArea(board, model, state, prefs, enterKey, { show(Panel.Emoji) }, { show(Panel.Quick) })
                                else -> PanelArea(shown, board, model, prefs, state, drag, if (fromQuick) ({ show(Panel.Quick) }) else null, ::show, run, Modifier.height(height))
                            }
                        }
                        SidePanel(beside, panel) { shown ->
                            PanelArea(shown, board, model, prefs, state, drag, if (fromQuick) ({ show(Panel.Quick) }) else null, ::show, run, Modifier)
                        }
                    }
                }
                if (prefs.oneHanded == OneHanded.Left) SideStrip(board, model, OneHanded.Left)
            }
        }
        PopupLayer(board)
        MenuLayer(board, prefs.oneHanded)
        DragLayer(drag, board)
    }
}

private val SearchDone = EnterKey("Done", R.drawable.f7_checkmark_alt, action = true)

/** Slides in from the right edge and pushes the keys together. It keeps its last page while it slides away. */
@Composable
private fun SidePanel(open: Boolean, panel: Panel, content: @Composable (Panel) -> Unit) {
    val width by animateDpAsState(if (open) KeyMetrics.SidePanel else 0.dp, tween(220), label = "side")
    var last by remember { mutableStateOf(panel) }
    if (open) last = panel
    if (width > 0.dp) {
        Box(Modifier.width(width).clipToBounds()) {
            Box(Modifier.align(Alignment.CenterStart).requiredWidth(KeyMetrics.SidePanel)) { content(last) }
        }
    }
}

/** The free side of a one-handed keyboard. Its arrow brings back the full width, as on iOS. */
@Composable
private fun RowScope.SideStrip(board: Board, model: KeyboardViewModel, hand: OneHanded) {
    Box(Modifier.weight(1f - KeyMetrics.OneHandedWidth).align(Alignment.CenterVertically), contentAlignment = Alignment.Center) {
        BarButton(board, if (hand == OneHanded.Left) R.drawable.f7_chevron_right else R.drawable.f7_chevron_left, "Full width keyboard") {
            model.update { it.copy(oneHanded = OneHanded.Off) }
        }
    }
}

/** Drag up or down to change the height. Without the handle the board keeps the same room over the bar, only less of it. */
@Composable
private fun ResizeHandle(board: Board, model: KeyboardViewModel, shown: Boolean) {
    if (!shown) return Box(Modifier.fillMaxWidth().height(KeyMetrics.HandleHeight / 2))
    val style = board.style
    var target by remember { mutableIntStateOf(-1) }
    val current by rememberUpdatedState(board.prefs.heightStep)
    Box(
        Modifier
            .fillMaxWidth()
            .height(KeyMetrics.HandleHeight)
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
                if (picked < 0) {
                    val width = 36.dp.toPx()
                    val tall = 4.dp.toPx()
                    drawRoundRect(style.hint.copy(alpha = .35f), Offset((size.width - width) / 2, (size.height - tall) / 2), Size(width, tall), CornerRadius(tall / 2))
                } else {
                    val gap = 14.dp.toPx()
                    val left = (size.width - gap * (KeyboardPrefs.HeightSteps - 1)) / 2
                    for (index in 0 until KeyboardPrefs.HeightSteps) {
                        drawCircle(if (index == picked) style.action else style.hint, (if (index == picked) 4.5f else 3f).dp.toPx(), Offset(left + gap * index, size.height / 2))
                    }
                }
            },
    )
}
