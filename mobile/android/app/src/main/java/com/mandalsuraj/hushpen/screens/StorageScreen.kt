package com.mandalsuraj.hushpen.screens

import android.text.format.DateUtils
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.data.StorageItem
import com.mandalsuraj.hushpen.ui.Gauge
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.Panel

@Composable
fun StorageScreen(model: StorageViewModel, onBack: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    var confirming by rememberSaveable { mutableStateOf(false) }
    var sorting by remember { mutableStateOf(false) }
    val visible = state.visible

    ListScreen(
        title = "Storage",
        onBack = onBack,
        actions = {
            Box {
                TextButton(onClick = { sorting = true }) { Text("Sort: ${state.sort.label}") }
                DropdownMenu(expanded = sorting, onDismissRequest = { sorting = false }) {
                    StorageSort.entries.forEach { sort ->
                        DropdownMenuItem(
                            text = { Text(sort.label) },
                            leadingIcon = { RadioButton(selected = sort == state.sort, onClick = null) },
                            onClick = {
                                model.sort(sort)
                                sorting = false
                            },
                        )
                    }
                }
            }
        },
        floatingActionButton = {
            if (state.selected.isNotEmpty()) {
                ExtendedFloatingActionButton(
                    onClick = { confirming = true },
                    icon = { Icon(painterResource(R.drawable.ms_delete), contentDescription = null) },
                    text = { Text("Clean ${state.selected.size} · ${sizeLabel(state.selectedBytes.toULong())}") },
                    modifier = Modifier.testTag("storage.clean"),
                )
            }
        },
    ) {
        Notices(listOfNotNull(state.notice))
        state.usage?.let { usage ->
            val total = usage.total.coerceAtLeast(1).toFloat()
            Panel {
                Text("${sizeLabel(usage.total.toULong())} in use", style = MaterialTheme.typography.titleMedium)
                Row(Modifier.fillMaxWidth().padding(top = 16.dp)) {
                    storageParts(usage).forEach { (label, bytes) ->
                        Gauge(bytes / total, label, sizeLabel(bytes.toULong()), Modifier.weight(1f), size = 48.dp)
                    }
                }
            }
        }
        if (state.loading || state.deleting) LinearProgressIndicator(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp))
        if (state.presentKinds.size > 1) {
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                state.presentKinds.forEach { kind ->
                    FilterChip(selected = kind in state.kinds, onClick = { model.toggleKind(kind) }, label = { Text(kindLabel(kind)) })
                }
            }
        }
        if (visible.isEmpty() && !state.loading) {
            GroupFooter("Nothing to clean up.")
        } else if (visible.isNotEmpty()) {
            Row(Modifier.fillMaxWidth().padding(start = 32.dp, end = 16.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                SectionText("${visible.size} items", Modifier.weight(1f))
                TextButton(onClick = model::toggleAll) { Text(if (state.allVisibleSelected) "Select none" else "Select all") }
            }
            ListGroup {
                visible.forEach { item -> row { shape -> StorageRow(shape, item, item.id in state.selected) { model.toggle(item.id) } } }
            }
            GroupFooter("Models download again when you choose them. History, audio, and clipboard items are gone for good.")
        }
    }
    if (confirming) {
        val count = state.selected.size
        AlertDialog(
            onDismissRequest = { confirming = false },
            title = { Text(if (count == 1) "Delete 1 item?" else "Delete $count items?") },
            text = { Text("This frees ${sizeLabel(state.selectedBytes.toULong())}. It cannot be undone.") },
            confirmButton = {
                TextButton(onClick = {
                    confirming = false
                    model.deleteSelected()
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirming = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun SectionText(text: String, modifier: Modifier) {
    Text(text, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = modifier)
}

@Composable
private fun StorageRow(shape: androidx.compose.ui.graphics.Shape, item: StorageItem, selected: Boolean, onToggle: () -> Unit) {
    GroupItem(
        shape = shape,
        headline = item.name,
        supporting = listOfNotNull(
            kindLabel(item.kind),
            sizeLabel(item.bytes.toULong()),
            item.lastUsedMs.takeIf { it > 0 }?.let { "Used " + DateUtils.getRelativeTimeSpanString(it, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS) },
        ).joinToString(" · "),
        modifier = Modifier.toggleable(selected, role = Role.Checkbox, onValueChange = { onToggle() }).testTag("storage.${item.id}"),
        leading = { Checkbox(checked = selected, onCheckedChange = null) },
    )
}

internal fun kindLabel(kind: String) = when (kind) {
    "model" -> "Models"
    "voice" -> "Voices"
    "history" -> "History"
    "audio" -> "Audio"
    "cache" -> "Cache"
    "clipboard" -> "Clipboard"
    else -> kind.replaceFirstChar { it.uppercase() }
}
