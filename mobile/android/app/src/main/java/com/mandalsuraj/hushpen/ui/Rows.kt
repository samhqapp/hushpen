package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentDataType
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDataType
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Apple's rounding of a group and of a card. */
private val GroupRadius = 26.dp
val CardShape = RoundedCornerShape(24.dp)

/** From a group to the next heading. A note under the group stands closer to it, and a group without a heading a little further from what is above it. */
val GroupGap = 27.dp
private val NoteGap = 16.5.dp
private val LoneGap = 8.5.dp

/** From a row's symbol to its text, and to the hairline under it. */
val PastIcon = 40.dp

internal class GroupRow(val title: String, val words: String, val line: Dp, val content: @Composable () -> Unit)

class GroupScope internal constructor() {
    internal val rows = mutableListOf<GroupRow>()

    /** A row of any content. A search finds it by [title] and [words]. [line] is how much further in the hairline under it starts. */
    fun row(title: String, words: String = "", line: Dp = 0.dp, content: @Composable () -> Unit) {
        rows += GroupRow(title, words, line, content)
    }

    fun toggle(title: String, on: Boolean, detail: String? = null, words: String = "", icon: Int? = null, enabled: Boolean = true, onChange: (Boolean) -> Unit) = row(title, "$words ${detail.orEmpty()}", lineAt(icon)) {
        val haptics = LocalHapticFeedback.current
        ListRow(
            title, icon = icon, detail = detail, enabled = enabled,
            modifier = Modifier.toggleable(on, interactionSource = null, indication = FocusFill, enabled = enabled, role = Role.Switch) {
                haptics.performHapticFeedback(if (it) HapticFeedbackType.ToggleOn else HapticFeedbackType.ToggleOff)
                onChange(it)
            },
            // Apple's switch ends a little past the line under the row.
        ) { IosSwitch(on, Modifier.offset(x = 2.dp)) }
    }

    /** Apple's picker: the choice at the right, and all choices in a menu. */
    fun <T> menu(title: String, options: List<T>, chosen: T, label: (T) -> String, detail: String? = null, words: String = "", icon: Int? = null, enabled: Boolean = true, singleLineValue: Boolean = false, onPick: (T) -> Unit) =
        row(title, "$words ${detail.orEmpty()} ${options.joinToString(" ", transform = label)}", lineAt(icon)) {
            var open by remember { mutableStateOf(false) }
            val anchor = remember { Anchor() }
            // The menu grows out of the value and its arrows, so they are away while it is there.
            val left by animateFloatAsState(if (open) 0f else 1f, label = "value")
            ListRow(
                title, Modifier.clickable(enabled = enabled, role = Role.DropdownList) { open = true }, icon = icon, detail = detail, enabled = enabled,
                value = label(chosen), valueGap = .5.dp, atEnd = Modifier.graphicsLayer { alpha = left },
                singleLineValue = singleLineValue,
            ) {
                // The menu opens over the value's line, so the anchor is as high as that line.
                Icon(painterResource(R.drawable.f7_chevron_up_chevron_down), contentDescription = null, tint = LocalIos.current.secondary, modifier = Modifier.anchor(anchor).padding(vertical = 4.5.dp).offset(x = 1.2.dp).size(15.dp))
            }
            IosMenu(open, anchor, options.map { MenuItem(label(it), checked = it == chosen) { onPick(it) } }) { open = false }
        }

    /** Minus and plus over a short row of choices. */
    fun <T> stepper(title: String, options: List<T>, chosen: T, label: (T) -> String, words: String = "", icon: Int? = null, enabled: Boolean = true, onPick: (T) -> Unit) = row(title, words, lineAt(icon)) {
        val at = options.indexOf(chosen).coerceAtLeast(0)
        ListRow(title, icon = icon, enabled = enabled, value = label(chosen), valueGap = 12.dp) {
            IosStepper(title, label(chosen), enabled && at > 0, enabled && at < options.lastIndex, { onPick(options[(at + it).coerceIn(options.indices)]) })
        }
    }

    /** Two or three short choices side by side. */
    fun <T> segments(title: String, options: List<Pair<T, String>>, chosen: T, words: String = "", enabled: Boolean = true, onPick: (T) -> Unit) = row(title, "$words ${options.joinToString(" ") { it.second }}") {
        ListRow(title, enabled = enabled) { IosSegments(options, chosen, onPick, Modifier.widthIn(max = (options.size * 68 * LocalDensity.current.fontScale).dp), enabled) }
    }

    fun slider(title: String, steps: List<Int>, value: Int, label: (Int) -> String, words: String = "", enabled: Boolean = true, onValue: (Int) -> Unit) = row(title, words) {
        ListRow(title, enabled = enabled, below = { IosSlider(title, steps, value, onValue, Modifier.padding(top = 4.dp), enabled, label) }, value = label(value))
    }

    /** Opens another page. In a split view [open] says that this page is the one beside the list. */
    fun link(title: String, value: String? = null, detail: String? = null, words: String = "", icon: Int? = null, open: Boolean = false, onClick: () -> Unit) = row(title, "$words ${value.orEmpty()} ${detail.orEmpty()}", lineAt(icon)) {
        val list = LocalPageFrame.current.list
        val lies = if (list) Modifier.clip(CircleShape).background(if (open) LocalIos.current.sideChosen else Color.Transparent).semantics { selected = open } else Modifier
        ListRow(
            title, lies.clickable(role = Role.Button, onClick = onClick), icon = icon, titleWeight = if (list && open) FontWeight.Medium else null, detail = detail, value = value,
            trailing = if (list) null else ({ Chevron() }),
        )
    }

    /** A [busy] button takes no tap. With a [spinner] alone it still does, as one that stops the work must. */
    fun button(title: String, words: String = "", enabled: Boolean = true, busy: Boolean = false, spinner: Boolean = busy, detail: String? = null, onClick: () -> Unit) = row(title, words) {
        val ios = LocalIos.current
        ListRow(title, Modifier.clickable(enabled = enabled && !busy, role = Role.Button, onClick = onClick), titleColor = ios.tint, detail = detail, enabled = enabled) { if (spinner) IosSpinner(ios.secondary) }
    }

    /** Asks in a popover before something is gone for good. A check at the right says that it worked. */
    fun danger(title: String, question: String, message: String?, action: String, words: String = "", enabled: Boolean = true, onConfirm: () -> Deferred<Boolean>) = row(title, words) {
        val ios = LocalIos.current
        val scope = rememberCoroutineScope()
        val anchor = remember { Anchor() }
        val done = rememberFlash()
        var asking by remember { mutableStateOf(false) }
        ListRow(title, Modifier.clickable(enabled = enabled, role = Role.Button) { asking = true }, titleColor = ios.red, atTitle = Modifier.anchor(anchor), enabled = enabled || done.on) {
            if (done.on) ReadyMark("Done")
        }
        IosConfirm(asking, anchor, question, message, action, { scope.launch { if (onConfirm().await()) done.show() } }) { asking = false }
    }

    /** States a fact; nothing happens on a tap. */
    fun reading(title: String, value: String, words: String = "", icon: Int? = null) = row(title, "$words $value", lineAt(icon)) {
        ListRow(title, Modifier.semantics(mergeDescendants = true) { }, icon = icon, value = value)
    }

    /** One of several, with a blue check on the chosen one. */
    fun choice(title: String, chosen: Boolean, detail: String? = null, onClick: () -> Unit) = row(title, detail.orEmpty()) { ChoiceRow(title, chosen, detail, onClick) }

    fun field(
        label: String, value: String, onValue: (String) -> Unit, hint: String = "", secret: Boolean = false, lines: Int = 1,
        keyboard: KeyboardOptions = Sentences, showLabel: Boolean = true, grows: Boolean = lines > 1, modifier: Modifier = Modifier,
    ) = row(label) { FieldRow(label, value, onValue, hint, secret, lines, keyboard, showLabel, grows, modifier) }
}

/** As on an iPhone, a text field begins with a capital letter unless it asks for something else. */
private val Sentences = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences)

private fun lineAt(icon: Int?) = if (icon == null) 0.dp else PastIcon

/**
 * One group of rows, with an optional gray title above and a note below. A group is [lone] when it has no title and is not the first on its page.
 * A [collapsed] one shows only its title until a tap opens it.
 */
@Composable
fun ListGroup(header: String? = null, footer: String? = null, lone: Boolean = false, collapsed: Boolean = false, build: GroupScope.() -> Unit) =
    ListGroup(Section(header, footer, GroupScope().apply(build).rows, collapsed), lone || collapsed)

@Composable
fun ListGroup(section: Section, lone: Boolean = false) {
    val frame = LocalPageFrame.current
    Column(Modifier.padding(frame.side, if (lone) LoneGap else 0.dp, frame.side, if (section.footer == null) frame.after else NoteGap)) {
        if (!section.collapsed) section.header?.let { GroupHeader(it) }
        Column(Modifier.fillMaxWidth().then(if (frame.list) Modifier else Modifier.clip(RoundedCornerShape(GroupRadius)).background(LocalIos.current.item))) {
            if (section.collapsed) Disclosure(section.header ?: Advanced) { GroupRows(section) } else GroupRows(section)
        }
        section.footer?.let { GroupFooter(it) }
    }
}

@Composable
private fun GroupRows(section: Section) {
    val frame = LocalPageFrame.current
    section.rows.forEachIndexed { index, row ->
        key(row.title) {
            row.content()
            if (index < section.rows.lastIndex && !frame.list) RowLine(frame.inset + row.line)
        }
    }
}

/** A row that opens the [rows] below it in place, and closes them again. */
@Composable
private fun Disclosure(title: String, rows: @Composable () -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    val turn by animateFloatAsState(if (open) 90f else 0f, tween(180), label = "disclosure")
    ListRow(title, Modifier.clickable(role = Role.Button) { open = !open }.semantics { stateDescription = if (open) "Expanded" else "Collapsed" }) { Chevron(turn) }
    // Outside the part that grows, which would cut it off: the line lies on the edge of the row above.
    if (open && !LocalPageFrame.current.list) RowLine()
    AnimatedVisibility(open, enter = expandVertically(tween(180), Alignment.Top) + fadeIn(tween(180)), exit = shrinkVertically(tween(180), Alignment.Top) + fadeOut(tween(180))) {
        Column { rows() }
    }
}

@Composable
fun GroupHeader(text: String, modifier: Modifier = Modifier) {
    val inset = LocalPageFrame.current.inset
    Text(text, style = MaterialTheme.typography.titleSmall, color = LocalIos.current.secondary, modifier = modifier.padding(start = inset, end = inset, bottom = 10.dp).semantics { heading() })
}

/** Apple sets these lines closer than other text of this size. */
@Composable
fun GroupFooter(text: String, modifier: Modifier = Modifier) {
    val inset = LocalPageFrame.current.inset
    Text(text, style = MaterialTheme.typography.bodySmall, lineHeight = 16.sp, color = LocalIos.current.secondary, modifier = modifier.padding(start = inset, end = inset, top = 8.dp))
}

/** The rows of a long group, made only when they come into view. */
fun <T> LazyListScope.groupRows(items: List<T>, key: (T) -> Any, line: Dp = 0.dp, row: @Composable LazyItemScope.(T) -> Unit) = itemsIndexed(items, key = { _, item -> key(item) }) { index, item ->
    val frame = LocalPageFrame.current
    Column(Modifier.animateItem().padding(horizontal = frame.side).clip(groupShape(index, items.size)).background(LocalIos.current.item)) {
        row(item)
        if (index < items.lastIndex) RowLine(frame.inset + line)
    }
}

private fun groupShape(index: Int, count: Int): Shape {
    val top = if (index == 0) GroupRadius else 0.dp
    val bottom = if (index == count - 1) GroupRadius else 0.dp
    return RoundedCornerShape(top, top, bottom, bottom)
}

/**
 * Apple's row: 52 high, 17 point text, and small gray text under it when a fact needs it. The narrow list half of a split view leaves that text
 * out, as Apple's does. [atTitle] is for the title's own words, [atEnd] for the value and the control.
 */
@Composable
fun ListRow(
    title: String,
    modifier: Modifier = Modifier,
    icon: Int? = null,
    showIcon: Boolean = true,
    iconSize: Dp = 26.dp,
    iconColor: Color = LocalIos.current.tint,
    detail: String? = null,
    detailColor: Color = LocalIos.current.secondary,
    titleColor: Color = LocalIos.current.label,
    titleWeight: FontWeight? = null,
    titleLines: Int = 3,
    detailLines: Int = Int.MAX_VALUE,
    enabled: Boolean = true,
    value: String? = null,
    valueGap: Dp = 7.dp,
    singleLineValue: Boolean = false,
    atTitle: Modifier = Modifier,
    atEnd: Modifier = Modifier,
    below: (@Composable ColumnScope.() -> Unit)? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
) {
    val frame = LocalPageFrame.current
    Column(modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = frame.inset, vertical = 10.dp), Arrangement.Center) {
        Row(Modifier.fillMaxWidth().alpha(if (enabled) 1f else .4f), verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) {
                Icon(painterResource(icon), contentDescription = null, tint = iconColor, modifier = Modifier.size(26.dp, iconSize).alpha(if (showIcon) 1f else 0f))
                Spacer(Modifier.width(PastIcon - 26.dp))
            }
            Layout({
                // Android never ends a line behind a hyphen by itself: without the invisible space "One-Handed" would break inside "Handed".
                Text(title.replace("-", "-\u200B"), color = titleColor, fontWeight = titleWeight, maxLines = titleLines, overflow = TextOverflow.Ellipsis, modifier = atTitle.semantics { text = AnnotatedString(title) })
                if (!detail.isNullOrEmpty() && !frame.list) Text(detail, style = MaterialTheme.typography.bodyMedium, color = detailColor, maxLines = detailLines, overflow = TextOverflow.Ellipsis)
                if (value != null) Text(
                    value, color = LocalIos.current.secondary, maxLines = if (singleLineValue) 1 else 3,
                    overflow = TextOverflow.Ellipsis,
                    modifier = atEnd.layoutId(if (singleLineValue) InlineValueId else ValueId).padding(end = if (trailing == null) 0.dp else valueGap),
                )
                Row(atEnd, verticalAlignment = Alignment.CenterVertically) { trailing?.invoke(this) }
            }, Modifier.weight(1f), AppleRow)
        }
        below?.invoke(this)
    }
}

private const val ValueId = "value"
private const val InlineValueId = "inlineValue"

/**
 * Apple's lists: the texts at the left, the value and the control at the right. A value that has no room beside the title goes under it in full.
 * A control stays at the right and the title wraps. Only when the title's longest word has no room there does the control go under the texts.
 */
private val AppleRow = MeasurePolicy { parts, limits ->
    val room = limits.maxWidth
    val gap = 12.dp.roundToPx()
    val title = parts.first()
    val control = parts.last()
    val value = parts.firstOrNull { it.layoutId == ValueId || it.layoutId == InlineValueId }

    val least = control.minIntrinsicWidth(Constraints.Infinity)
    val line = title.maxIntrinsicWidth(Constraints.Infinity)
    val atRight = least == 0 || title.minIntrinsicWidth(Constraints.Infinity) + gap + least <= room
    val end = control.measure(Constraints(maxWidth = if (atRight) (room - gap - line).coerceAtLeast(least) else room))
    val free = if (atRight) room - end.width else room

    val beside = free - line - gap
    val reading = value?.takeIf { beside > 0 && (it.layoutId == InlineValueId || it.maxIntrinsicWidth(Constraints.Infinity) <= beside) }
        ?.measure(Constraints(maxWidth = beside))
    val left = free - if (reading != null) reading.width + gap else if (free < room) gap else 0
    val texts = parts.filter { it !== control && (it !== value || reading == null) }.map { it.measure(Constraints(maxWidth = left)) }
    // Two texts stand a little apart and have more air above and below than one.
    val apart = 3.dp.roundToPx()
    val air = if (texts.size > 1) 4.dp.roundToPx() else 0
    val tall = texts.sumOf { it.height + apart } - apart
    val lines = maxOf(tall + air * 2, reading?.height ?: 0)
    val under = lines + 4.dp.roundToPx()
    val height = if (atRight) maxOf(lines, end.height) else under + end.height
    val middle = if (atRight) height / 2 else lines / 2
    layout(room, height) {
        var y = middle - tall / 2
        texts.forEach { text ->
            text.placeRelative(0, y)
            y += text.height + apart
        }
        reading?.placeRelative(free - reading.width, middle - reading.height / 2)
        if (atRight) end.placeRelative(room - end.width, middle - end.height / 2) else end.placeRelative(0, under)
    }
}

@Composable
fun ChoiceRow(title: String, chosen: Boolean, detail: String? = null, onClick: () -> Unit) {
    ListRow(title, Modifier.clickable(role = Role.RadioButton, onClick = onClick).semantics { selected = chosen }, detail = detail) {
        // The check keeps its place, so nothing moves when the choice changes.
        Icon(painterResource(R.drawable.f7_checkmark_bold), contentDescription = null, tint = LocalIos.current.tint, modifier = Modifier.size(19.dp).alpha(if (chosen) 1f else 0f))
    }
}

/** A text field that is a row: its name at the left and the text after it, or only the text. One that [grows] gets higher with a longer text. */
@Composable
private fun FieldRow(label: String, value: String, onValue: (String) -> Unit, hint: String, secret: Boolean, lines: Int, keyboard: KeyboardOptions, showLabel: Boolean, grows: Boolean, modifier: Modifier) {
    val focus = remember { FocusRequester() }
    Row(
        Modifier
            .fillMaxWidth()
            .pointerInput(Unit) { detectTapGestures { focus.requestFocus() } }
            .heightIn(min = 52.dp)
            .padding(horizontal = LocalPageFrame.current.inset, vertical = 14.dp),
        verticalAlignment = if (grows) Alignment.Top else Alignment.CenterVertically,
    ) {
        if (showLabel) Text(label, modifier = Modifier.widthIn(min = 108.dp).padding(end = 12.dp))
        PlainField(value, onValue, hint, label, modifier.weight(1f).focusRequester(focus), secret, lines, keyboard, grows = grows)
    }
}

@Composable
internal fun PlainField(
    value: String, onValue: (String) -> Unit, hint: String, label: String, modifier: Modifier, secret: Boolean, lines: Int, keyboard: KeyboardOptions,
    actions: KeyboardActions = KeyboardActions.Default, hintColor: Color = LocalIos.current.tertiary, enabled: Boolean = true, grows: Boolean = lines > 1,
) {
    val ios = LocalIos.current
    // The cursor of a field that opens by itself stands behind the words, as on an iPhone. Given only the text, Compose puts it before them.
    var held by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    val shown = held.copy(text = value)
    SideEffect { held = shown }
    BasicTextField(
        shown, { next ->
            val typed = next.text != held.text
            held = next
            if (typed) onValue(next.text)
        },
        modifier.semantics {
            contentDescription = label
            // Else Android's autofill opens a popup over the page, even at a search. Only a key may come from a password app.
            if (!secret) contentDataType = ContentDataType.None
        },
        enabled,
        textStyle = LocalTextStyle.current.copy(color = ios.label),
        cursorBrush = SolidColor(ios.tint),
        singleLine = !grows, minLines = lines, maxLines = if (grows) 12 else 1,
        keyboardOptions = keyboard, keyboardActions = actions,
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
    ) { text ->
        Box {
            if (value.isEmpty()) Text(hint, color = hintColor, maxLines = lines, overflow = TextOverflow.Ellipsis)
            text()
        }
    }
}

/** A white card for content that is not a list of rows. */
@Composable
fun Card(modifier: Modifier = Modifier, onClick: (() -> Unit)? = null, inset: Dp = 16.dp, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier
            .fillMaxWidth()
            .clip(CardShape)
            .background(LocalIos.current.item)
            .then(if (onClick == null) Modifier else Modifier.clickable(role = Role.Button, onClick = onClick))
            .padding(horizontal = inset, vertical = 16.dp),
        content = content,
    )
}

/** A plain button for the end of a row or a card line. It takes the room of its [size], and a finger can hit 44 around it. */
@Composable
fun TouchBox(label: String, size: Int, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit, content: @Composable () -> Unit) {
    Box(
        modifier
            .layout { measurable, _ ->
                val body = measurable.measure(Constraints.fixed(44.dp.roundToPx(), 44.dp.roundToPx()))
                val room = size.dp.roundToPx()
                layout(room, room) { body.place((room - body.width) / 2, (room - body.height) / 2) }
            }
            .tap(CircleShape, enabled, onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { content() }
}

/** Makes plain content a button that dims under the finger, as Apple's buttons without a shape do. [shape] is for the gray of a hardware keyboard's focus. */
@Composable
fun Modifier.tap(shape: Shape = RoundedCornerShape(10.dp), enabled: Boolean = true, onClick: () -> Unit): Modifier {
    val touch = remember { MutableInteractionSource() }
    val down by touch.collectIsPressedAsState()
    return clip(shape).clickable(touch, FocusFill, enabled = enabled, role = Role.Button, onClick = onClick).alpha(if (!enabled) .3f else if (down) .5f else 1f)
}

@Composable
fun GlyphButton(icon: Int, label: String, modifier: Modifier = Modifier, size: Int = 32, color: Color = LocalIos.current.tint, enabled: Boolean = true, onClick: () -> Unit) =
    TouchBox(label, size, modifier, enabled, onClick) { Icon(painterResource(icon), contentDescription = null, tint = color, modifier = Modifier.size(size.dp)) }

/** Copies, and says so in place with a check. */
@Composable
fun CopyButton(modifier: Modifier = Modifier, size: Int = 20, color: Color = LocalIos.current.tint, onCopy: () -> Unit) {
    val copied = rememberFlash()
    GlyphButton(if (copied.on) R.drawable.f7_checkmark else R.drawable.f7_doc_on_doc, if (copied.on) "Copied" else "Copy", modifier, size, color) {
        onCopy()
        copied.show()
    }
}

/** Says "done" where the finger was: [on] for a second and a half after [show]. */
@Stable
class Flash internal constructor(private val scope: CoroutineScope) {
    var on by mutableStateOf(false)
        private set
    private var job: Job? = null

    fun show() {
        job?.cancel()
        on = true
        job = scope.launch {
            delay(1500)
            on = false
        }
    }
}

@Composable
fun rememberFlash(): Flash {
    val scope = rememberCoroutineScope()
    return remember { Flash(scope) }
}

@Composable
fun ReadyMark(description: String = "Ready") {
    Icon(painterResource(R.drawable.f7_checkmark_circle_fill), contentDescription = description, tint = LocalIos.current.green, modifier = Modifier.size(20.dp))
}

/** Help or trouble at the top of a page: an orange mark, or a green one for good news. */
@Composable
fun Notices(messages: List<String>) {
    val texts = messages.map(::readable).distinct()
    if (texts.isNotEmpty()) ListGroup { texts.forEach { text -> row(text, line = PastIcon) { NoticeRow(text) } } }
}

@Composable
fun NoticeRow(text: String) {
    val good = text.endsWith(" paired.")
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = LocalPageFrame.current.inset, vertical = 12.dp).semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            painterResource(if (good) R.drawable.f7_checkmark_circle_fill else R.drawable.f7_exclamationmark_circle_fill), contentDescription = null,
            tint = if (good) LocalIos.current.green else LocalIos.current.orange, modifier = Modifier.size(24.dp),
        )
        Text(text, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(start = 16.dp))
    }
}

/** Rust errors arrive as `detail=<text>`, some with a code before the words; show them as a plain sentence. */
fun readable(message: String): String {
    val text = message.removePrefix("detail=").replaceFirst(Regex("^[A-Z_]+: "), "").trim().replaceFirstChar { it.uppercase() }
    return if (text.endsWith('.') || text.endsWith('!') || text.endsWith('?')) text else "$text."
}
