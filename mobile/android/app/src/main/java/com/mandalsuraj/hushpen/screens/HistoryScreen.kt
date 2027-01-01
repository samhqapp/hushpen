package com.mandalsuraj.hushpen.screens

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.data.spokenLabel
import com.mandalsuraj.hushpen.data.tookLabel
import com.mandalsuraj.hushpen.data.wordCount
import com.mandalsuraj.hushpen.ui.ActionSize
import com.mandalsuraj.hushpen.ui.Anchor
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CardSide
import com.mandalsuraj.hushpen.ui.CopyButton
import com.mandalsuraj.hushpen.ui.Empty
import com.mandalsuraj.hushpen.ui.FirstThatFits
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.GlassWord
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.IosConfirm
import com.mandalsuraj.hushpen.ui.IosMenu
import com.mandalsuraj.hushpen.ui.IosSegments
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.LazyListScreen
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.MainButton
import com.mandalsuraj.hushpen.ui.MenuItem
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.Search
import com.mandalsuraj.hushpen.ui.SignSize
import com.mandalsuraj.hushpen.ui.WithActions
import com.mandalsuraj.hushpen.ui.anchor
import com.mandalsuraj.hushpen.ui.controlTint
import com.mandalsuraj.hushpen.ui.noResults
import com.mandalsuraj.hushpen.ui.rememberFlash
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.util.Locale

/** The rounding of the card of a dictation, and of a row 4 inside a card of 24. */
internal val EntryShape = RoundedCornerShape(20.dp)

/**
 * Every dictation this phone kept: one card each, grouped by day, with a search. [open] is the dictation beside the list on a tablet.
 * [step] is what an empty page offers while the keyboard is not ready.
 */
@Composable
fun HistoryScreen(model: HistoryViewModel, open: String?, step: Pair<String, () -> Unit>?, onOpen: (HistoryItem) -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val list = rememberLazyListState()
    val today = LocalDate.now()
    val days = remember(state.items, today) { state.items.groupBy { Instant.ofEpochMilli(it.createdMs).atZone(ZoneId.systemDefault()).toLocalDate() }.toList() }
    val nearEnd by remember { derivedStateOf { list.layoutInfo.visibleItemsInfo.lastOrNull()?.let { it.index >= list.layoutInfo.totalItemsCount - 8 } ?: false } }
    val chosen = { state.selectedItems().joinToString("\n\n") { it.text } }

    BackHandler(state.selecting, model::clearSelection)
    LaunchedEffect(nearEnd, state.items.size, state.end) { if (nearEnd && state.loaded && !state.end) model.loadMore() }
    LaunchedEffect(state.exported) {
        state.exported?.let {
            shareFile(context, it)
            model.exportHandled()
        }
    }

    WithActions(state.selecting, {
        val count = state.selected.size
        TextActions(count > 0, chosen, if (count == 1) "Delete 1 dictation?" else "Delete $count dictations?", "This cannot be undone.", onDelete = model::deleteSelected)
    }) {
        LazyListScreen(
            when {
                !state.selecting -> "History"
                state.selected.isEmpty() -> "Select"
                else -> "${state.selected.size} Selected"
            },
            state = list,
            search = Search(state.query, stays = false, enabled = !state.selecting, onQuery = model::search),
            empty = when {
                !state.loaded || state.items.isNotEmpty() -> null
                state.query.isBlank() -> Empty(R.drawable.f7_clock, "No Dictations Yet", "Dictations you make with the Hushpen keyboard appear here. They stay on this ${deviceKind()}.", step)
                else -> noResults(state.query)
            },
            leading = if (!state.selecting) null else ({ GlassWord(if (state.selected.size == state.items.size) "None" else "All", onClick = model::selectAll) }),
            actions = {
                if (state.selecting) {
                    GlassButton(R.drawable.f7_checkmark, "Done", fill = controlTint(), iconSize = SignSize, onClick = model::clearSelection)
                } else if (state.items.isNotEmpty()) {
                    ExportButton(model)
                    GlassWord("Select", onClick = model::select)
                }
            },
        ) {
            state.notice?.let { item(key = "notice") { Notices(listOf(it)) } }
            days.forEachIndexed { index, (day, entries) ->
                item(key = "day:$day") {
                    Text(
                        remember(day, today) { dayLabel(context, entries.first().createdMs) }, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = LocalIos.current.secondary,
                        // Beside a page the cards have no color of their own, so the days stand in line with the texts.
                        modifier = Modifier.animateItem().padding(horizontal = CardSide + if (LocalPageFrame.current.list) 16.dp else 4.dp)
                            .padding(top = if (index == 0) 0.dp else 18.dp).semantics { heading() },
                    )
                }
                items(entries, key = { it.id }) { entry ->
                    HistoryCard(
                        entry, Modifier.animateItem().padding(start = CardSide, end = CardSide, top = 8.dp),
                        state.selecting, entry.id in state.selected, entry.id == open, { model.toggle(entry.id) },
                    ) { if (state.selecting) model.toggle(entry.id) else onOpen(entry) }
                }
            }
            if (state.loaded && !state.end) item(key = "more") {
                Box(Modifier.fillMaxWidth().padding(12.dp), Alignment.Center) { IosSpinner(LocalIos.current.secondary) }
            }
        }
    }
}

@Composable
private fun ExportButton(model: HistoryViewModel) {
    val anchor = remember { Anchor() }
    var open by remember { mutableStateOf(false) }
    // The menu grows out of the button, so the button is away while it is there.
    val left by animateFloatAsState(if (open) 0f else 1f, label = "button")
    GlassButton(R.drawable.f7_square_arrow_up, "Export", Modifier.anchor(anchor).graphicsLayer { alpha = left; compositingStrategy = CompositingStrategy.ModulateAlpha }) { open = true }
    IosMenu(open, anchor, HistoryViewModel.Formats.map { (format, label) -> MenuItem("Export as $label") { model.export(format) } }) { open = false }
}

/**
 * One dictation: its text, then the time, the numbers and a copy icon on one line. While selecting, a circle takes the icon's place.
 * Beside a page on a tablet the cards lie on the color of that half, and the open one is marked.
 */
@Composable
internal fun HistoryCard(
    entry: HistoryItem, modifier: Modifier = Modifier, selecting: Boolean = false, chosen: Boolean = false, open: Boolean = false, onHold: (() -> Unit)? = null, onClick: () -> Unit,
) {
    val ios = LocalIos.current
    val context = LocalContext.current
    val frame = LocalPageFrame.current
    Column(
        modifier
            .clip(EntryShape)
            .background(if (!frame.list) ios.item else if (open && !selecting) ios.sideChosen else Color.Transparent)
            .combinedClickable(role = Role.Button, onLongClick = onHold, onLongClickLabel = "Select", onClick = onClick)
            .semantics { if (selecting) selected = chosen }
            .testTag("history.${entry.id}")
            .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 13.dp),
    ) {
        Text(entry.text, maxLines = 3, overflow = TextOverflow.Ellipsis)
        Row(Modifier.fillMaxWidth().padding(top = 19.dp), verticalAlignment = Alignment.CenterVertically) {
            EntryFacts(entry, Modifier.weight(1f))
            Spacer(Modifier.width(12.dp))
            if (selecting) {
                Icon(painterResource(if (chosen) R.drawable.f7_checkmark_circle_fill else R.drawable.f7_circle), contentDescription = null, tint = if (chosen) ios.tint else ios.tertiary, modifier = Modifier.size(20.dp))
            } else {
                CopyButton { copy(context, entry.text) }
            }
        }
    }
}

/** When it was, and as many of its numbers as have room beside that. Home leaves out how long the model [took]. */
@Composable
internal fun EntryFacts(entry: HistoryItem, modifier: Modifier = Modifier, took: Boolean = true) = Row(modifier, verticalAlignment = Alignment.CenterVertically) {
    val small = MaterialTheme.typography.bodySmall
    val context = LocalContext.current
    Text(remember(context, entry.createdMs) { timeLabel(context, entry.createdMs) }, style = small, fontWeight = FontWeight.SemiBold, maxLines = 1)
    Spacer(Modifier.width(if (took) 8.dp else 6.dp))
    val facts = remember(entry, took) { listOfNotNull(if (took) entry.facts(took = true) else null, entry.facts(took = false), wordCount(entry.words)).distinct() }
    FirstThatFits(facts, small, LocalIos.current.secondary, Modifier.weight(1f))
}

private fun HistoryItem.facts(took: Boolean) = listOfNotNull("Spoke ${spokenLabel(spokenMs)}", "Transcribed in ${tookLabel(tookMs)}".takeIf { took && tookMs > 0 }, wordCount(words)).joinToString(" \u00B7 ")

/** Share, Copy and Delete within reach of the thumb, for one dictation or for all the chosen ones. */
@Composable
private fun RowScope.TextActions(enabled: Boolean, text: () -> String, question: String, message: String, onDelete: () -> Unit) {
    val context = LocalContext.current
    val copied = rememberFlash()
    val anchor = remember { Anchor() }
    var asking by remember { mutableStateOf(false) }
    GlassButton(R.drawable.f7_square_arrow_up, "Share", enabled = enabled, size = ActionSize, iconSize = 24.dp) { shareText(context, text()) }
    // Over its neighbors, so the shadow of the next one does not fall on the blue.
    MainButton(if (copied.on) "Copied" else "Copy", Modifier.zIndex(1f).weight(1f).height(ActionSize).testTag("history.copy"), if (copied.on) R.drawable.f7_checkmark_bold else R.drawable.f7_doc_on_doc_bold, enabled = enabled) {
        copy(context, text())
        copied.show()
    }
    GlassButton(R.drawable.f7_trash, "Delete", Modifier.anchor(anchor), tint = LocalIos.current.red, enabled = enabled, size = ActionSize, iconSize = 24.dp) { asking = true }
    IosConfirm(asking, anchor, question, message, "Delete", onDelete) { asking = false }
}

/** One dictation: the text in a card, then the facts about it. */
@Composable
fun EntryScreen(model: HistoryViewModel, id: String, models: List<Model>, onBack: (() -> Unit)?, onDeleted: () -> Unit) {
    val context = LocalContext.current
    val device = deviceKind()
    // The list may hold it already, so the page opens with its text. Null until it is read, and then empty when the dictation is gone.
    val listed = remember(id) { model.state.value.items.firstOrNull { it.id == id }?.let(::listOf) }
    val found by produceState(listed, id) { value = listOfNotNull(model.item(id)) }
    val entry = found?.firstOrNull()
    var original by rememberSaveable(id) { mutableStateOf(false) }
    if (entry == null) {
        ListScreen("Dictation", onBack, empty = if (found != null) Empty(R.drawable.f7_clock, "No Dictation", "It is no longer on this $device.") else null) { }
        return
    }
    val changed = entry.raw.isNotBlank() && entry.raw != entry.text
    val shown = if (original && changed) entry.raw else entry.text
    val list by model.state.collectAsStateWithLifecycle()

    // Beside a list with chosen rows, only the buttons for those rows show.
    WithActions(!(LocalPageFrame.current.pane && list.selecting), {
        TextActions(true, { shown }, "Delete this dictation?", "It is removed from this $device.") {
            model.delete(listOf(id))
            onDeleted()
        }
    }) {
        ListScreen(timeLabel(context, entry.createdMs), onBack, subtitle = dateLabel(context, entry.createdMs)) {
            val side = Modifier.padding(horizontal = LocalPageFrame.current.side)
            if (changed) IosSegments(listOf(false to "Cleaned Up", true to "Original"), original, { original = it }, side.padding(top = 22.5.dp, bottom = 29.5.dp).fillMaxWidth())
            else Spacer(Modifier.height(12.dp))
            Card(side, inset = LocalPageFrame.current.inset) {
                SelectionContainer(Modifier.padding(top = 7.dp, bottom = 16.dp)) { Text(shown, fontSize = 20.sp, lineHeight = 25.sp, modifier = Modifier.testTag("history.text")) }
                // A line between two texts is finer and darker than one between two rows.
                Box(Modifier.fillMaxWidth().height(with(LocalDensity.current) { 1.toDp() }).background(if (LocalIos.current.dark) Color(0x99545458) else Color(0x4A3C3C43)))
                Text(entry.facts(took = true), style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 15.dp, bottom = 7.dp))
            }
            GroupFooter(
                if (original && changed) "Exactly what the speech model heard." else if (entry.cleanup == "used") "Cleaned up with a model." else "Cleaned up with rules.",
                side.padding(bottom = 36.dp),
            )
            ListGroup("Details") {
                reading("Speech Model", models.firstOrNull { it.id == entry.model }?.name ?: entry.model?.takeIf(String::isNotEmpty) ?: "Unknown")
                reading("Cleanup", if (entry.cleanup == "used") "Model" else "Rules")
                reading("Language", if (entry.language.isEmpty()) "Unknown" else Locale.forLanguageTag(entry.language).displayLanguage.replaceFirstChar { it.uppercase() })
            }
        }
    }
}

internal fun copy(context: Context, text: String) {
    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Hushpen", text))
}

internal fun shareText(context: Context, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    context.startActivity(Intent.createChooser(send, null))
}

private fun shareFile(context: Context, exported: Exported) {
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", exported.file)
    val type = when (exported.format) {
        "csv" -> "text/csv"
        "json" -> "application/json"
        else -> "text/plain"
    }
    val send = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(send, "Export history"))
}
