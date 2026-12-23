package com.mandalsuraj.hushpen.ime

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.ime.clipboard.Clip
import com.mandalsuraj.hushpen.ime.clipboard.ClipPolicy
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter

private val TileShape = RoundedCornerShape(10.dp)

@Composable
internal fun PanelArea(
    panel: Panel,
    board: Board,
    model: KeyboardViewModel,
    prefs: KeyboardPrefs,
    state: KeyboardState,
    traits: EditorTraits,
    drag: ToolDrag,
    modifier: Modifier,
    show: (Panel) -> Unit,
    run: (ToolbarItem) -> Unit,
) {
    Column(modifier.fillMaxWidth().padding(horizontal = 8.dp)) {
        when (panel) {
            Panel.Quick -> QuickPanel(board, model, prefs, show)
            Panel.Clipboard -> ClipboardPanel(board, model, prefs, show)
            Panel.Presets -> PresetPanel(board, model, show)
            Panel.Language -> LanguagePanel(board, model, show)
            Panel.Emoji -> EmojiPanel(board, model, traits.learns) {
                model.letters()
                show(Panel.Emoji)
            }
            Panel.Tools -> ToolsPanel(board, model, prefs, state, drag, show, run)
            Panel.None -> Unit
        }
    }
}

@Composable
private fun ToolsPanel(
    board: Board,
    model: KeyboardViewModel,
    prefs: KeyboardPrefs,
    state: KeyboardState,
    drag: ToolDrag,
    show: (Panel) -> Unit,
    run: (ToolbarItem) -> Unit,
) {
    val style = board.style
    PanelHeader(board, "Tools", Panel.Tools, show)
    LazyVerticalGrid(
        GridCells.Adaptive(96.dp),
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(bottom = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        items(ToolbarItem.entries, key = { it.name }) { item ->
            val pinned = item in prefs.pins
            val enabled = item.enabled(state)
            val active = item.active(state, Panel.Tools)
            ToolTouch(
                board, model, drag, item, item.title(state), fromBar = false, pinned = pinned, enabled = enabled,
                modifier = Modifier.fillMaxWidth().height(64.dp).clip(TileShape), onClick = { run(item) },
            ) { pressed ->
                Column(
                    Modifier
                        .fillMaxSize()
                        .background(if (pressed) style.keyPressed else if (active) style.function else style.key)
                        .padding(horizontal = 6.dp)
                        .alpha(if (drag.item == item) .25f else if (enabled) 1f else .36f),
                    verticalArrangement = Arrangement.Center,
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Icon(item.painter(state), contentDescription = null, tint = style.icon, modifier = Modifier.size(22.dp))
                    Text(item.title(state), color = style.label, fontSize = 11.sp, lineHeight = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
                }
                if (pinned) {
                    Icon(painterResource(R.drawable.ms_keep), contentDescription = null, tint = style.action, modifier = Modifier.align(Alignment.TopEnd).padding(5.dp).size(13.dp))
                }
            }
        }
        item(span = { GridItemSpan(maxLineSpan) }) {
            Text("Hold a tool and drag it to the bar to pin it. Drag it off the bar to unpin it.", color = style.hint, fontSize = 12.sp, lineHeight = 16.sp, modifier = Modifier.padding(6.dp))
        }
    }
}

private const val RECENT = -1

@Composable
private fun ColumnScope.EmojiPanel(board: Board, model: KeyboardViewModel, learns: Boolean, letters: () -> Unit) {
    val style = board.style
    val recent = if (learns) model.recentEmoji.collectAsState().value else emptyList()
    var tab by remember(learns) { mutableStateOf(if (recent.isEmpty()) 0 else RECENT) }
    val category = EmojiCategories.getOrNull(tab)
    val shown = category?.items ?: recent
    val wide = category?.wide == true
    if (shown.isEmpty()) {
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            Text("Emoji you use show up here.", color = style.hint, fontSize = 13.sp)
        }
    } else {
        LazyVerticalGrid(
            GridCells.Adaptive(if (wide) 96.dp else 44.dp),
            Modifier.weight(1f).fillMaxWidth(),
            state = key(tab) { rememberLazyGridState() },
            contentPadding = PaddingValues(vertical = 4.dp),
        ) {
            items(
                shown,
                span = { text ->
                    val cells = if (wide) (text.length + 11) / 12 else if (text in TextFaces) (text.length + 14) / 5 else 1
                    GridItemSpan(cells.coerceIn(1, maxLineSpan))
                },
            ) { text ->
                val face = text in TextFaces
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(44.dp)
                        .actionSemantics(text, true) { insert(board, model, text, learns) }
                        .clip(TileShape)
                        .clickable(role = Role.Button) {
                            board.feedback.key()
                            insert(board, model, text, learns)
                        },
                    contentAlignment = Alignment.Center,
                ) { KeyLabel(text, style.label, if (face) 14.sp else 26.sp) }
            }
        }
    }
    Row(Modifier.fillMaxWidth().height(48.dp), verticalAlignment = Alignment.CenterVertically) {
        TapKey(board, "Letters", 1.5f, onTap = letters) { KeyLabel("ABC", style.label, board.metrics.wordSize) }
        Row(Modifier.weight(6f).horizontalScroll(rememberScrollState())) {
            if (learns) {
                EmojiTab(board, "Recent", tab == RECENT, { tab = RECENT }) {
                    Icon(painterResource(R.drawable.ms_replay), contentDescription = null, tint = style.icon, modifier = Modifier.size(20.dp))
                }
            }
            EmojiCategories.forEachIndexed { index, choice ->
                EmojiTab(board, choice.title, tab == index, { tab = index }) { KeyLabel(choice.icon, style.label, 18.sp) }
            }
        }
        BackspaceKey(board)
    }
}

private fun insert(board: Board, model: KeyboardViewModel, text: String, learns: Boolean) {
    if (board.actions.type(text) && learns) model.useEmoji(text)
}

@Composable
private fun EmojiTab(board: Board, title: String, chosen: Boolean, choose: () -> Unit, content: @Composable () -> Unit) {
    Box(
        Modifier
            .size(44.dp)
            .clearAndSetSemantics {
                contentDescription = title
                role = Role.Tab
                selected = chosen
                onClick {
                    choose()
                    true
                }
            }
            .clip(TileShape)
            .background(if (chosen) board.style.function else Color.Transparent)
            .clickable(role = Role.Tab) {
                board.feedback.key()
                choose()
            },
        contentAlignment = Alignment.Center,
    ) { content() }
}

@Composable
private fun PanelHeader(board: Board, title: String, back: Panel, show: (Panel) -> Unit, actions: @Composable RowScope.() -> Unit = {}) {
    Row(Modifier.fillMaxWidth().height(40.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, color = board.style.label, fontSize = 15.sp, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f).padding(start = 6.dp))
        actions()
        ToolbarButton(board, painterResource(R.drawable.ms_keyboard), "Back to keys", onClick = { show(back) })
    }
}

@Composable
private fun RowScope.Tile(board: Board, title: String, value: String, active: Boolean = false, weight: Float = 1f, onClick: () -> Unit) {
    val style = board.style
    Column(
        Modifier
            .weight(weight)
            .height(46.dp)
            .actionSemantics("$title, $value", true, onClick)
            .clip(TileShape)
            .background(if (active) style.action else style.key)
            .clickable(role = Role.Button) {
                board.feedback.key()
                onClick()
            }
            .padding(horizontal = 12.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(title, color = if (active) style.onAction else style.label, fontSize = 13.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(value, color = if (active) style.onAction.copy(alpha = .8f) else style.hint, fontSize = 11.sp, lineHeight = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun TileRow(content: @Composable RowScope.() -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp), content = content)
}

private fun onOff(on: Boolean) = if (on) "On" else "Off"

internal fun micModeLabel(mode: MicMode) = when (mode) {
    MicMode.TapAndHold -> "Tap or hold"
    MicMode.TapOnly -> "Tap"
    MicMode.HoldOnly -> "Hold"
}

internal inline fun <reified T : Enum<T>> T.next(): T = enumValues<T>().let { it[(ordinal + 1) % it.size] }

internal fun languageName(code: String, languages: List<SpeechLanguage>) =
    if (code == DictationPrefs.AUTO) "Auto" else languages.firstOrNull { it.code == code }?.name ?: "Auto"

internal fun languageList(languages: List<SpeechLanguage>, recent: List<String>): List<SpeechLanguage> {
    val recents = recent.mapNotNull { code -> languages.firstOrNull { it.code == code } }
    return listOf(SpeechLanguage(DictationPrefs.AUTO, "Auto")) + recents + (languages - recents.toSet())
}

@Composable
private fun QuickPanel(board: Board, model: KeyboardViewModel, prefs: KeyboardPrefs, show: (Panel) -> Unit) {
    val cleanup by model.cleanup.collectAsState()
    val presets by model.presets.collectAsState()
    val dictation by model.dictation.collectAsState()
    val languages by model.languages.collectAsState()
    PanelHeader(board, "Quick settings", Panel.Quick, show) {
        ToolbarButton(board, painterResource(R.drawable.ms_settings), "Keyboard settings", onClick = board.actions.openSettings)
    }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        TileRow {
            Tile(board, "Sound", onOff(prefs.sound), prefs.sound) { model.update { it.copy(sound = !it.sound) } }
            Tile(board, "Vibration", onOff(prefs.haptics), prefs.haptics) { model.update { it.copy(haptics = !it.haptics) } }
            Tile(board, "Number row", onOff(prefs.numberRow), prefs.numberRow) { model.update { it.copy(numberRow = !it.numberRow) } }
        }
        TileRow {
            Tile(board, "Smaller", "Height", weight = .8f) { model.update { it.resized(-1) } }
            Tile(board, "Height", "${prefs.heightStep + 1} of ${KeyboardPrefs.HeightSteps}", weight = 1f) { model.update { it.copy(heightStep = (it.heightStep + 1) % KeyboardPrefs.HeightSteps) } }
            Tile(board, "Bigger", "Height", weight = .8f) { model.update { it.resized(1) } }
        }
        TileRow {
            Tile(board, "One handed", prefs.oneHanded.name, prefs.oneHanded != OneHanded.Off) { model.update { it.copy(oneHanded = it.oneHanded.next()) } }
            Tile(board, "Mic button", micModeLabel(prefs.micMode)) { model.update { it.copy(micMode = it.micMode.next()) } }
            Tile(board, "AI cleanup", onOff(cleanup), cleanup) { model.setCleanup(!cleanup) }
        }
        TileRow {
            Tile(board, "Preset", presets.firstOrNull { it.id == dictation.profile }?.name ?: "General") { show(Panel.Presets) }
            Tile(board, "Language", languageName(dictation.language, languages)) { show(Panel.Language) }
        }
        Text("Toolbar", color = board.style.hint, fontSize = 12.sp, modifier = Modifier.padding(start = 6.dp, top = 2.dp))
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
            ToolbarItem.entries.forEach { item ->
                val pinned = item in prefs.pins
                ToolbarButton(board, item.painter(), if (pinned) "Unpin ${item.label}" else "Pin ${item.label}", tonal = pinned, onClick = { model.update { it.togglePin(item) } })
            }
        }
        Spacer(Modifier.height(4.dp))
    }
}

@Composable
private fun PickRow(board: Board, title: String, chosen: Boolean, onClick: () -> Unit) {
    val style = board.style
    Row(
        Modifier
            .fillMaxWidth()
            .height(42.dp)
            .clearAndSetSemantics {
                contentDescription = title
                role = Role.RadioButton
                stateDescription = if (chosen) "Selected" else "Not selected"
                onClick {
                    onClick()
                    true
                }
            }
            .clip(TileShape)
            .background(if (chosen) style.key else Color.Transparent)
            .clickable {
                board.feedback.key()
                onClick()
            }
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, color = style.label, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (chosen) Icon(painterResource(R.drawable.ms_check), contentDescription = null, tint = style.action, modifier = Modifier.size(20.dp))
    }
}

@Composable
private fun PresetPanel(board: Board, model: KeyboardViewModel, show: (Panel) -> Unit) {
    val presets by model.presets.collectAsState()
    val dictation by model.dictation.collectAsState()
    val cleanup by model.cleanup.collectAsState()
    PanelHeader(board, "Cleanup preset", Panel.Presets, show)
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 6.dp)) {
        if (!cleanup) {
            item(key = "cleanup") {
                TileRow { Tile(board, "AI cleanup is off", "Tap to turn it on") { model.setCleanup(true) } }
            }
        }
        items(presets, key = { it.id }) { preset ->
            PickRow(board, preset.name, preset.id == dictation.profile) { model.selectPreset(preset.id) }
        }
    }
}

@Composable
private fun LanguagePanel(board: Board, model: KeyboardViewModel, show: (Panel) -> Unit) {
    val languages by model.languages.collectAsState()
    val dictation by model.dictation.collectAsState()
    val choices = remember(languages, dictation.recentLanguages) { languageList(languages, dictation.recentLanguages) }
    PanelHeader(board, "Dictation language", Panel.Language, show)
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 6.dp)) {
        items(choices, key = { it.code }) { language ->
            PickRow(board, language.name, language.code == dictation.language) { model.setLanguage(language.code) }
        }
    }
}

@Composable
private fun ClipboardPanel(board: Board, model: KeyboardViewModel, prefs: KeyboardPrefs, show: (Panel) -> Unit) {
    val hub = model.clipboard
    val clips by hub.items.collectAsState()
    var chosen by remember { mutableStateOf(-1L) }
    val grid = rememberLazyGridState()
    LaunchedEffect(hub) { hub.open() }
    LaunchedEffect(grid, hub) {
        snapshotFlow {
            val last = grid.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
            grid.layoutInfo.totalItemsCount >= ClipPolicy.HOT && last >= grid.layoutInfo.totalItemsCount - 6
        }.distinctUntilChanged().filter { it }.collect { hub.more() }
    }
    PanelHeader(board, "Clipboard", Panel.Clipboard, show) {
        if (clips.any { !it.pinned }) ToolbarButton(board, painterResource(R.drawable.ms_delete), "Clear unpinned clips", onClick = hub::clear)
    }
    when {
        !prefs.clipboard -> TileRow {
            Tile(board, "Clipboard history is off", "Tap to turn it on") {
                model.update { it.copy(clipboard = true) }
                hub.start()
            }
        }
        clips.isEmpty() -> Text("Text and images you copy while this keyboard is open show up here. Hold a clip to pin it, and it stays until you unpin it.", color = board.style.hint, fontSize = 13.sp, modifier = Modifier.padding(6.dp))
        else -> LazyVerticalGrid(
            GridCells.Adaptive(150.dp),
            Modifier.fillMaxSize(),
            state = grid,
            contentPadding = PaddingValues(bottom = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            items(clips, key = { it.id }, contentType = { it.image }) { clip ->
                ClipCard(board, model, clip, chosen == clip.id) { chosen = if (it) clip.id else -1L }
            }
        }
    }
}

@Composable
private fun ClipCard(board: Board, model: KeyboardViewModel, clip: Clip, chosen: Boolean, choose: (Boolean) -> Unit) {
    val style = board.style
    val hub = model.clipboard
    var pressed by remember { mutableStateOf(false) }
    val paste = {
        board.feedback.key()
        model.paste(clip)
    }
    Box(
        Modifier
            .fillMaxWidth()
            .height(72.dp)
            .clip(TileShape)
            .background(if (pressed) style.keyPressed else style.key)
            .alpha(if (pressed) .7f else 1f)
            .then(if (chosen) Modifier else Modifier.clearAndSetSemantics {
                contentDescription = if (clip.image) "Copied image" else clip.preview
                role = Role.Button
                onClick(label = "Paste") {
                    paste()
                    true
                }
                onLongClick(label = "Pin or delete") {
                    choose(true)
                    true
                }
            })
            .pointerInput(clip.id, chosen) {
                detectTapGestures(
                    onPress = {
                        pressed = true
                        try {
                            tryAwaitRelease()
                        } finally {
                            pressed = false
                        }
                    },
                    onTap = { if (chosen) choose(false) else paste() },
                    onLongPress = {
                        board.feedback.longPress()
                        choose(!chosen)
                    },
                )
            },
    ) {
        if (chosen) {
            Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
                ClipAction(board, painterResource(R.drawable.ms_keep),if (clip.pinned) "Unpin" else "Pin") {
                    hub.pin(clip)
                    choose(false)
                }
                ClipAction(board, painterResource(R.drawable.ms_delete), "Delete") {
                    hub.delete(clip)
                    choose(false)
                }
            }
        } else {
            if (clip.image) {
                val image by produceState<ImageBitmap?>(null, clip.id) { value = hub.thumbnail(clip) }
                image?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
            } else {
                Text(clip.preview, color = style.label, fontSize = 13.sp, lineHeight = 17.sp, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp))
            }
            if (clip.pinned) {
                Icon(painterResource(R.drawable.ms_keep),contentDescription = null, tint = style.action, modifier = Modifier.align(Alignment.TopEnd).padding(5.dp).size(13.dp))
            }
        }
    }
}

@Composable
private fun ClipAction(board: Board, painter: Painter, label: String, onClick: () -> Unit) {
    Row(
        Modifier
            .actionSemantics(label, true, onClick)
            .clip(TileShape)
            .clickable {
                board.feedback.key()
                onClick()
            }
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painter, contentDescription = null, tint = board.style.icon, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(5.dp))
        Text(label, color = board.style.label, fontSize = 13.sp)
    }
}
