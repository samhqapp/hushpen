package com.mandalsuraj.hushpen.ime

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.core.SpeechLanguage
import com.mandalsuraj.hushpen.ime.clipboard.Clip
import com.mandalsuraj.hushpen.ime.clipboard.ClipPolicy
import com.mandalsuraj.hushpen.ui.Chevron
import com.mandalsuraj.hushpen.ui.IosSegments
import com.mandalsuraj.hushpen.ui.IosStepper
import com.mandalsuraj.hushpen.ui.IosSwitch
import com.mandalsuraj.hushpen.ui.RowLine
import com.mandalsuraj.hushpen.ui.appleFling
import com.mandalsuraj.hushpen.ui.edgeFade
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter

private val GroupRadius = 22.dp

/** A list of names gets no wider than this on a tablet. */
private val ListWidth = 560.dp
private val ClipShape = RoundedCornerShape(14.dp)

@Composable
internal fun PanelArea(
    panel: Panel,
    board: Board,
    model: KeyboardViewModel,
    prefs: KeyboardPrefs,
    state: KeyboardState,
    drag: ToolDrag,
    wide: Boolean,
    /** Set when the panel was opened from the quick settings. */
    back: (() -> Unit)?,
    show: (Panel) -> Unit,
    run: (ToolbarItem) -> Unit,
    modifier: Modifier,
) {
    val list = panel == Panel.Presets || panel == Panel.Language
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = if (list) ListWidth else Dp.Unspecified).fillMaxSize().padding(horizontal = board.metrics.edge)) {
            when (panel) {
                Panel.Quick -> QuickPanel(board, model, prefs, state, drag, wide, show, run)
                Panel.Clipboard -> ClipboardPanel(board, model, prefs, back) { show(Panel.None) }
                Panel.Presets -> PresetPanel(board, model, back) { show(Panel.None) }
                Panel.Language -> LanguagePanel(board, model, back) { show(Panel.None) }
                Panel.Emoji, Panel.None -> Unit
            }
        }
    }
}

@Composable
private fun PanelHeader(board: Board, title: String, back: (() -> Unit)?, close: () -> Unit, action: (@Composable RowScope.() -> Unit)? = null) {
    Box(Modifier.fillMaxWidth().height(40.dp)) {
        Text(
            title, color = board.style.label, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center, maxLines = 1,
            overflow = TextOverflow.Ellipsis, modifier = Modifier.align(Alignment.Center).padding(horizontal = if (action == null) 48.dp else 92.dp),
        )
        Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
            if (back != null) BarButton(board, R.drawable.f7_chevron_left, "Back", Modifier.offset(x = -Outward), onClick = back)
            Spacer(Modifier.weight(1f))
            action?.invoke(this)
            BarButton(board, R.drawable.f7_keyboard, "Show the Keyboard", Modifier.offset(x = Outward), onClick = close)
        }
    }
}

/** The room for a finger beside an icon. Out by this much the icon itself ends on the panel's edge. */
private val Outward = 10.dp

/** From this width every title of the settings fits beside its switch in three columns. A tablet held upright has two. */
private val ThreeColumns = 920.dp

@Composable
internal fun Group(board: Board, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(GroupRadius)).background(board.style.controls.item), content = content)
}

/** A row of a group. The keyboard's window needs its semantics spelled out, or a screen reader cannot press it. */
@Composable
private fun PressRow(board: Board, title: String, state: String?, kind: Role, note: String? = null, enabled: Boolean = true, onClick: () -> Unit, short: Boolean = false, end: @Composable RowScope.() -> Unit) {
    val colors = board.style.controls
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 46.dp)
            .clearAndSetSemantics {
                contentDescription = if (note == null) title else "$title. $note"
                role = kind
                if (state != null) stateDescription = state
                if (enabled) onClick { onClick(); true } else disabled()
            }
            .clickable(enabled = enabled) {
                board.feedback.key()
                onClick()
            }
            .padding(horizontal = 16.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column((if (short) Modifier else Modifier.weight(1f)).padding(end = 12.dp)) {
            Text(title, color = colors.label, fontSize = 16.sp, lineHeight = 20.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (note != null) Text(note, color = colors.secondary, fontSize = 12.sp, lineHeight = 15.sp)
        }
        end()
    }
}

@Composable
internal fun SwitchRow(board: Board, title: String, on: Boolean, note: String? = null, enabled: Boolean = true, change: (Boolean) -> Unit) =
    PressRow(board, title, if (on) "On" else "Off", Role.Switch, note, enabled, { change(!on) }) { IosSwitch(on, enabled = enabled) }

/** The value has all the room beside the title and stays on one line. */
@Composable
private fun ValueRow(board: Board, title: String, value: String, onClick: () -> Unit) = PressRow(board, title, value, Role.Button, onClick = onClick, short = true) {
    Text(value, Modifier.weight(1f), color = board.style.controls.secondary, fontSize = 16.sp, textAlign = TextAlign.End, maxLines = 1, overflow = TextOverflow.Ellipsis)
    Spacer(Modifier.width(8.dp))
    Chevron()
}

/** Leaves the keyboard for a page of the app. */
@Composable
private fun AppRow(board: Board, title: String, note: String? = null, open: () -> Unit) = PressRow(board, title, null, Role.Button, note, onClick = open) {
    Icon(painterResource(R.drawable.f7_arrow_up_right_bold), contentDescription = null, tint = board.style.controls.tertiary, modifier = Modifier.size(15.dp))
}

/**
 * Live settings in the place of the keys: each change is saved and shows on the keyboard at once. What changes from one
 * dictation to the next is at the top, then the tray with the tools that are not in the bar, then the look of the keys.
 * On a tablet the groups stand side by side under the tray.
 */
@Composable
private fun QuickPanel(
    board: Board, model: KeyboardViewModel, prefs: KeyboardPrefs, state: KeyboardState, drag: ToolDrag, wide: Boolean, show: (Panel) -> Unit, run: (ToolbarItem) -> Unit,
) {
    val cleanup by model.cleanup.collectAsState()
    val presets by model.presets.collectAsState()
    val dictation by model.dictation.collectAsState()
    val languages by model.languages.collectAsState()
    val context = LocalContext.current
    val motor = remember(context) { KeyFeedback.motor(context) != null }
    val models by model.models.collectAsState()
    val chosen by model.selectedModel.collectAsState()
    val missing by model.needsCleanupModel.collectAsState()
    val offered = models.any { it.kind == ModelKind.CLEANUP }
    val scroll = rememberScrollState()
    val step = { by: Int ->
        board.feedback.key()
        model.update { it.resized(by) }
    }
    val keys = @Composable {
        Group(board) {
            SwitchRow(board, "Number Row", prefs.numberRow) { on -> model.update { it.copy(numberRow = on) } }
            RowLine()
            SwitchRow(board, "Suggestions", prefs.suggestions) { on -> model.update { it.copy(suggestions = on) } }
            RowLine()
            SwitchRow(board, "Auto-Correction", prefs.autoCorrect && prefs.suggestions, enabled = prefs.suggestions) { on ->
                model.update { it.copy(autoCorrect = on) }
            }
            RowLine()
            SwitchRow(board, "Sound", prefs.sound) { on -> model.update { it.copy(sound = on) } }
            RowLine()
            SwitchRow(board, "Vibration", prefs.haptics && motor, if (motor) null else "No vibration motor", motor) { on -> model.update { it.copy(haptics = on) } }
        }
    }
    val look = @Composable {
        Group(board) {
            ControlRow(board, "One-Handed") {
                IosSegments(listOf(OneHanded.Left to "Left", OneHanded.Off to "Off", OneHanded.Right to "Right"), prefs.oneHanded, { side -> board.feedback.key(); model.update { it.copy(oneHanded = side) } }, Modifier.width(188.dp))
            }
            RowLine()
            ControlRow(board, "Height") {
                Text("${prefs.heightStep + 1} of ${KeyboardPrefs.HeightSteps}", color = board.style.controls.secondary, fontSize = 16.sp)
                Spacer(Modifier.width(10.dp))
                IosStepper("Height", "${prefs.heightStep + 1} of ${KeyboardPrefs.HeightSteps}", prefs.heightStep > 0, prefs.heightStep < KeyboardPrefs.HeightSteps - 1, step)
            }
            RowLine()
            ControlRow(board, "Theme") {
                IosSegments(KeyboardTheme.entries.map { it to if (it == KeyboardTheme.System) "Auto" else it.name }, prefs.theme, { theme -> board.feedback.key(); model.update { it.copy(theme = theme) } }, Modifier.width(188.dp))
            }
        }
    }
    val speech = @Composable {
        Group(board) {
            SwitchRow(board, "AI Cleanup", cleanup, if (missing) (if (offered) "Needs a cleanup model" else "Too little memory for a cleanup model") else null) { model.setCleanup(it) }
            RowLine()
            if (missing && offered) {
                AppRow(board, "Download a Cleanup Model", open = board.actions.openModels)
                RowLine()
            }
            ValueRow(board, "Language", languageName(dictation.language, languages)) { show(Panel.Language) }
            RowLine()
            ValueRow(board, "Cleanup Preset", presets.firstOrNull { it.id == dictation.profile }?.name ?: "General") { show(Panel.Presets) }
            RowLine()
            AppRow(board, "Speech Model", models.firstOrNull { it.id == chosen && it.status == ModelStatus.READY }?.name ?: "None", board.actions.openModels)
        }
    }
    Column(Modifier.fillMaxSize().padding(bottom = 8.dp)) {
        Column(
            Modifier.fillMaxWidth().weight(1f).edgeFade(scroll).verticalScroll(scroll, enabled = drag.item == null, flingBehavior = appleFling()).padding(top = 2.dp, bottom = 8.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (!wide) speech()
            ToolTray(state, model, board, drag, prefs.pins, wide, run)
            if (wide) BoxWithConstraints {
                val three = maxWidth >= ThreeColumns
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                    if (three) {
                        Box(Modifier.weight(1.2f)) { speech() }
                        Box(Modifier.weight(1f)) { keys() }
                        Box(Modifier.weight(1.6f)) { look() }
                    } else {
                        Column(Modifier.weight(1f), Arrangement.spacedBy(10.dp)) {
                            speech()
                            look()
                        }
                        Box(Modifier.weight(1f)) { keys() }
                    }
                }
            } else {
                keys()
                look()
            }
            Group(board) { SwitchRow(board, "Key Preview", prefs.popups) { on -> model.update { it.copy(popups = on) } } }
        }
        // Under the list and not in it, so it is always in sight.
        Group(board) { AppRow(board, "Open all settings", open = board.actions.openAllSettings) }
    }
}

@Composable
private fun ControlRow(board: Board, title: String, end: @Composable RowScope.() -> Unit) {
    Row(Modifier.fillMaxWidth().height(46.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, color = board.style.controls.label, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(end = 8.dp))
        end()
    }
}

internal inline fun <reified T : Enum<T>> T.next(): T = enumValues<T>().let { it[(ordinal + 1) % it.size] }

internal fun languageName(code: String, languages: List<SpeechLanguage>) =
    if (code == DictationPrefs.AUTO) "Auto" else languages.firstOrNull { it.code == code }?.name ?: "Auto"

internal fun languageList(languages: List<SpeechLanguage>, recent: List<String>): List<SpeechLanguage> {
    val recents = recent.mapNotNull { code -> languages.firstOrNull { it.code == code } }
    return listOf(SpeechLanguage(DictationPrefs.AUTO, "Auto")) + recents + (languages - recents.toSet())
}

/** One group of choices with a blue check on the chosen one. */
@Composable
private fun <T> PickList(board: Board, items: List<T>, id: (T) -> String, name: (T) -> String, chosen: String, pick: (T) -> Unit) {
    val colors = board.style.controls
    val scroll = rememberLazyListState()
    LazyColumn(Modifier.fillMaxSize().edgeFade(scroll), scroll, contentPadding = PaddingValues(bottom = 8.dp), flingBehavior = appleFling()) {
        itemsIndexed(items, key = { _, item -> id(item) }) { index, item ->
            val top = if (index == 0) GroupRadius else 0.dp
            val bottom = if (index == items.lastIndex) GroupRadius else 0.dp
            Column(Modifier.clip(RoundedCornerShape(top, top, bottom, bottom)).background(colors.item)) {
                PressRow(board, name(item), if (id(item) == chosen) "Selected" else "Not selected", Role.RadioButton, onClick = { pick(item) }) {
                    Icon(
                        painterResource(R.drawable.f7_checkmark_bold), contentDescription = null, tint = colors.tint,
                        modifier = Modifier.size(19.dp).alpha(if (id(item) == chosen) 1f else 0f),
                    )
                }
                if (index < items.lastIndex) RowLine()
            }
        }
    }
}

@Composable
private fun PresetPanel(board: Board, model: KeyboardViewModel, back: (() -> Unit)?, close: () -> Unit) {
    val presets by model.presets.collectAsState()
    val dictation by model.dictation.collectAsState()
    val cleanup by model.cleanup.collectAsState()
    PanelHeader(board, "Cleanup Preset", back, close)
    if (!cleanup) {
        Group(board) { SwitchRow(board, "AI Cleanup", false, "Presets work when this is on.") { model.setCleanup(it) } }
        Spacer(Modifier.height(10.dp))
    }
    PickList(board, presets, { it.id }, { it.name }, dictation.profile) { model.selectPreset(it.id) }
}

@Composable
private fun LanguagePanel(board: Board, model: KeyboardViewModel, back: (() -> Unit)?, close: () -> Unit) {
    val languages by model.languages.collectAsState()
    val dictation by model.dictation.collectAsState()
    // Taken once, so the list does not jump when a language moves to the recent ones.
    val recent = remember { dictation.recentLanguages }
    val choices = remember(languages, recent) { languageList(languages, recent) }
    PanelHeader(board, "Dictation Language", back, close)
    PickList(board, choices, { it.code }, { it.name }, dictation.language) { model.setLanguage(it.code) }
}

/** The answer to "does it clear by itself", shown under the clips. */
internal fun clipRule(days: Int, items: Int): String {
    val age = if (days == 0) "" else if (days == 1) "after 1 day or " else "after $days days or "
    return "Clips are deleted ${age}when there are more than $items. Pinned ones stay. Copied passwords are never kept."
}

@Composable
private fun ClipboardPanel(board: Board, model: KeyboardViewModel, prefs: KeyboardPrefs, back: (() -> Unit)?, close: () -> Unit) {
    val hub = model.clipboard
    val clips by hub.items.collectAsState()
    val broken by hub.broken.collectAsState()
    var chosen by remember { mutableStateOf(-1L) }
    val grid = rememberLazyGridState()
    LaunchedEffect(hub, prefs.clipboard) {
        hub.start()
        hub.open()
    }
    LaunchedEffect(grid, hub) {
        snapshotFlow {
            val last = grid.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
            grid.layoutInfo.totalItemsCount >= ClipPolicy.HOT && last >= grid.layoutInfo.totalItemsCount - 6
        }.distinctUntilChanged().filter { it }.collect { hub.more() }
    }
    PanelHeader(board, "Clipboard", back, close) {
        if (clips.any { !it.pinned }) BarButton(board, R.drawable.f7_trash, "Delete every clip that is not pinned", Modifier.offset(x = Outward), onClick = hub::clear)
    }
    if (!prefs.clipboard) {
        Group(board) {
            SwitchRow(board, "Clipboard History", false, "Keeps what you copy on this device.") { model.update { it.copy(clipboard = true) } }
        }
        return
    }
    LazyVerticalGrid(
        GridCells.Adaptive(150.dp),
        Modifier.fillMaxSize().edgeFade(grid),
        state = grid,
        contentPadding = PaddingValues(bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
        flingBehavior = appleFling(),
    ) {
        items(clips, key = { it.id }, contentType = { it.image }) { clip ->
            ClipCard(board, model, clip, chosen == clip.id) { chosen = if (it) clip.id else -1L }
        }
        item(span = { GridItemSpan(maxLineSpan) }) {
            val first = when {
                broken -> "The last copy could not be read or saved. "
                clips.isEmpty() -> "Text and pictures you copy show up here. "
                else -> "Hold a clip to pin or delete it. "
            }
            Text(
                first + clipRule(prefs.clipMaxAgeDays, prefs.clipMaxItems),
                color = board.style.hint, fontSize = 12.sp, lineHeight = 16.sp, modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp),
            )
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
            .clip(ClipShape)
            .background(if (pressed) style.functionPressed else style.key)
            .then(if (chosen) Modifier else Modifier.clearAndSetSemantics {
                contentDescription = if (clip.image) "Copied picture" else clip.preview
                role = Role.Button
                if (clip.pinned) stateDescription = "Pinned"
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
            Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
                ClipAction(board, if (clip.pinned) R.drawable.f7_pin_slash_fill else R.drawable.f7_pin_fill, if (clip.pinned) "Unpin" else "Pin") {
                    hub.pin(clip)
                    choose(false)
                }
                ClipAction(board, R.drawable.f7_trash, "Delete") {
                    hub.delete(clip)
                    choose(false)
                }
            }
        } else {
            if (clip.image) {
                val image by produceState<ImageBitmap?>(null, clip.id) { value = hub.thumbnail(clip) }
                image?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
            } else {
                Text(
                    clip.preview, color = style.label, fontSize = 13.sp, lineHeight = 17.sp, maxLines = 3, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(start = 12.dp, end = if (clip.pinned) 24.dp else 12.dp, top = 9.dp),
                )
            }
            if (clip.pinned) {
                Icon(painterResource(R.drawable.f7_pin_fill), contentDescription = null, tint = style.tint, modifier = Modifier.align(Alignment.TopEnd).padding(7.dp).size(14.dp))
            }
        }
    }
}

@Composable
private fun RowScope.ClipAction(board: Board, icon: Int, label: String, onClick: () -> Unit) {
    val color = if (label == "Delete") board.style.error else board.style.tint
    Column(
        Modifier
            .weight(1f)
            .fillMaxHeight()
            .actionSemantics(label, true, onClick)
            .clickable {
                board.feedback.key()
                onClick()
            },
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(painterResource(icon), contentDescription = null, tint = color, modifier = Modifier.size(22.dp))
        Text(label, color = color, fontSize = 13.sp, modifier = Modifier.padding(top = 3.dp))
    }
}
