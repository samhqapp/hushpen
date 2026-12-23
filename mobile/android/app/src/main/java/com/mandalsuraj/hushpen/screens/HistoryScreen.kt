package com.mandalsuraj.hushpen.screens

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.LazyListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.SectionHeader
import com.mandalsuraj.hushpen.ui.groupShape
import java.text.DateFormat
import java.util.Date

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun HistoryScreen(model: HistoryViewModel, onBack: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val list = rememberLazyListState()
    var exporting by remember { mutableStateOf(false) }
    var clearing by rememberSaveable { mutableStateOf(false) }
    var deleting by rememberSaveable { mutableStateOf(false) }
    var open by remember { mutableStateOf<HistoryItem?>(null) }
    val days = remember(state.items) { state.items.groupBy { dayLabel(it.createdMs) }.toList() }
    val nearEnd by remember { derivedStateOf { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index?.let { it >= list.layoutInfo.totalItemsCount - 8 } ?: false } }

    BackHandler(enabled = state.selecting, onBack = model::clearSelection)
    LaunchedEffect(nearEnd, state.items.size, state.end) { if (nearEnd && !state.end) model.loadMore() }
    LaunchedEffect(state.exported) {
        state.exported?.let { exported ->
            shareFile(context, exported)
            model.exportHandled()
        }
    }

    LazyListScreen(
        title = if (state.selecting) "${state.selected.size} selected" else "History",
        onBack = if (state.selecting) model::clearSelection else onBack,
        navigationIcon = if (state.selecting) R.drawable.ms_close else R.drawable.ms_arrow_back,
        navigationLabel = if (state.selecting) "Clear selection" else "Back",
        state = list,
        actions = {
            if (state.selecting) {
                TextButton(onClick = model::selectAll) { Text(if (state.selected.size == state.items.size) "None" else "All") }
                IconButton(onClick = { copy(context, state.selectedItems().joinToString("\n\n") { it.text }) }) {
                    Icon(painterResource(R.drawable.ms_content_paste), contentDescription = "Copy")
                }
                IconButton(onClick = { shareText(context, state.selectedItems().joinToString("\n\n") { it.text }) }) {
                    Icon(painterResource(R.drawable.ms_send), contentDescription = "Share")
                }
                IconButton(onClick = { deleting = true }) {
                    Icon(painterResource(R.drawable.ms_delete), contentDescription = "Delete")
                }
            } else {
                Box {
                    TextButton(onClick = { exporting = true }, enabled = state.items.isNotEmpty()) { Text("Export") }
                    DropdownMenu(expanded = exporting, onDismissRequest = { exporting = false }) {
                        listOf("txt" to "Text", "csv" to "CSV", "json" to "JSON").forEach { (format, label) ->
                            DropdownMenuItem(text = { Text(label) }, onClick = {
                                exporting = false
                                model.export(format)
                            })
                        }
                    }
                }
                IconButton(onClick = { clearing = true }, enabled = state.items.isNotEmpty()) {
                    Icon(painterResource(R.drawable.ms_delete), contentDescription = "Clear all")
                }
            }
        },
        header = {
            OutlinedTextField(
                value = state.query,
                onValueChange = model::search,
                placeholder = { Text("Search history") },
                leadingIcon = { Icon(painterResource(R.drawable.ms_search), contentDescription = null) },
                trailingIcon = if (state.query.isEmpty()) null else {
                    { IconButton(onClick = { model.search("") }) { Icon(painterResource(R.drawable.ms_close), contentDescription = "Clear search") } }
                },
                singleLine = true,
                shape = MaterialTheme.shapes.extraLarge,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).testTag("history.search"),
            )
            Notices(listOfNotNull(state.notice))
            if (state.loading && state.items.isEmpty()) LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 16.dp))
        },
    ) {
        if (state.items.isEmpty() && !state.loading) {
            item { GroupFooter(if (state.query.isBlank()) "Your dictations show up here." else "Nothing matches “${state.query}”.") }
        }
        days.forEach { (day, entries) ->
            item(key = "day:$day") { SectionHeader(day) }
            itemsIndexed(entries, key = { _, entry -> entry.id }) { index, entry ->
                val selected = entry.id in state.selected
                Box(Modifier.padding(horizontal = 16.dp, vertical = 1.dp)) {
                    GroupItem(
                        shape = groupShape(index, entries.size),
                        headline = entry.text,
                        supporting = listOfNotNull(
                            DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(entry.createdMs)),
                            entry.spokenMs.takeIf { it > 0 }?.let { "${(it + 999) / 1000}s spoken" },
                            entry.model,
                        ).joinToString(" · "),
                        leading = if (state.selecting) {
                            { Checkbox(checked = selected, onCheckedChange = null) }
                        } else null,
                        headlineLines = 3,
                        modifier = Modifier
                            .combinedClickable(
                                onClick = { if (state.selecting) model.toggle(entry.id) else open = entry },
                                onLongClick = { model.toggle(entry.id) },
                            )
                            .testTag("history.${entry.id}"),
                    )
                }
            }
        }
        if (state.loading && state.items.isNotEmpty()) {
            item { LinearProgressIndicator(Modifier.fillMaxWidth().padding(16.dp)) }
        }
    }

    open?.let { entry ->
        AlertDialog(
            onDismissRequest = { open = null },
            title = { Text(dayLabel(entry.createdMs)) },
            text = { Text(entry.text, modifier = Modifier.heightIn(max = 360.dp).verticalScroll(rememberScrollState())) },
            confirmButton = {
                TextButton(onClick = {
                    copy(context, entry.text)
                    open = null
                }) { Text("Copy") }
            },
            dismissButton = {
                TextButton(onClick = {
                    shareText(context, entry.text)
                    open = null
                }) { Text("Share") }
                TextButton(onClick = {
                    model.delete(listOf(entry.id))
                    open = null
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            },
        )
    }
    if (deleting) {
        val count = state.selected.size
        ConfirmDialog(if (count == 1) "Delete 1 dictation?" else "Delete $count dictations?", "This cannot be undone.", "Delete", onDismiss = { deleting = false }) {
            model.deleteSelected()
        }
    }
    if (clearing) {
        ConfirmDialog("Clear all history?", "Every saved dictation is deleted. This cannot be undone.", "Clear all", onDismiss = { clearing = false }) {
            model.clearAll()
        }
    }
}

@Composable
internal fun ConfirmDialog(title: String, text: String, action: String, onDismiss: () -> Unit, onConfirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(text) },
        confirmButton = {
            TextButton(onClick = {
                onDismiss()
                onConfirm()
            }) { Text(action, color = MaterialTheme.colorScheme.error) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

private fun dayLabel(ms: Long): String = when {
    DateUtils.isToday(ms) -> "Today"
    DateUtils.isToday(ms + DateUtils.DAY_IN_MILLIS) -> "Yesterday"
    else -> DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(ms))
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
