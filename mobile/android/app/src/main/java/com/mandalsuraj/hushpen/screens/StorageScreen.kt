package com.mandalsuraj.hushpen.screens

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.data.StorageUsage
import com.mandalsuraj.hushpen.ui.ActionSize
import com.mandalsuraj.hushpen.ui.Anchor
import com.mandalsuraj.hushpen.ui.BigNumber
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.Empty
import com.mandalsuraj.hushpen.ui.GlassWord
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.IosColors
import com.mandalsuraj.hushpen.ui.IosConfirm
import com.mandalsuraj.hushpen.ui.IosMenu
import com.mandalsuraj.hushpen.ui.LazyListScreen
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.MainButton
import com.mandalsuraj.hushpen.ui.MenuItem
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.PastIcon
import com.mandalsuraj.hushpen.ui.WithActions
import com.mandalsuraj.hushpen.ui.anchor
import com.mandalsuraj.hushpen.ui.groupRows

/** Laid out as Apple's storage page: a bar of what takes the room, then every item, the largest first. A tap marks an item to delete. */
@Composable
fun StorageScreen(model: StorageViewModel, onBack: (() -> Unit)?) {
    val state by model.state.collectAsStateWithLifecycle()
    val visible = state.visible
    val marked = state.selected.isNotEmpty()
    val anchor = remember { Anchor() }
    var asking by remember { mutableStateOf(false) }
    // The button keeps its words while it slides away.
    var words by remember { mutableStateOf("") }
    if (marked) words = "Delete ${state.selected.size} \u00B7 ${sizeLabel(state.selectedBytes.toULong())}"
    BackHandler(marked, model::clearSelection)

    WithActions(marked, {
        MainButton(words, Modifier.weight(1f).height(ActionSize).anchor(anchor).testTag("storage.clean"), R.drawable.f7_trash, LocalIos.current.red, enabled = !state.deleting) { asking = true }
    }) {
        LazyListScreen(
            "Storage", onBack,
            empty = if (state.usage != null && visible.isEmpty()) Empty(R.drawable.f7_tray, "Nothing to Clean Up", "Models, history and temporary files show here.") else null,
            actions = { if (visible.isNotEmpty()) GlassWord(if (state.allVisibleSelected) "Deselect All" else "Select All", onClick = model::toggleAll) },
        ) {
            state.notice?.let { item(key = "notice") { Notices(listOf(it)) } }
            state.usage?.takeIf { visible.isNotEmpty() }?.let { item(key = "usage") { UsageCard(it) } }
            if (state.presentKinds.isNotEmpty()) item(key = "order") { Order(state, model) }
            groupRows(visible, key = { it.id }, line = PastIcon) { item ->
                val chosen = item.id in state.selected
                val used = item.lastUsedMs.takeIf { it > 0 }?.let { "Used ${agoLabel(it)}" }
                ListRow(
                    item.name,
                    Modifier.toggleable(chosen, role = Role.Checkbox) { model.toggle(item.id) }.testTag("storage.${item.id}"),
                    icon = if (chosen) R.drawable.f7_checkmark_circle_fill else R.drawable.f7_circle, iconColor = if (chosen) LocalIos.current.tint else LocalIos.current.tertiary,
                    detail = listOfNotNull(kindLabel(item.kind).takeIf { it != item.name }, if (item.retired) "No longer offered" else used).joinToString(" \u00B7 "), value = sizeLabel(item.bytes.toULong()),
                )
            }
            if (visible.isNotEmpty()) item(key = "note") {
                GroupFooter((if (visible.any { it.retired }) "You can download models again, except one that is no longer offered." else "You can download models again.") + " Deleted history, audio and clipboard items cannot be restored.", Modifier.padding(horizontal = LocalPageFrame.current.side))
            }
        }
    }
    val count = state.selected.size
    IosConfirm(asking, anchor, if (count == 1) "Delete 1 item?" else "Delete $count items?", "This frees ${sizeLabel(state.selectedBytes.toULong())}. It cannot be undone.", "Delete", model::deleteSelected) { asking = false }
}

@Composable
private fun UsageCard(usage: StorageUsage) {
    val ios = LocalIos.current
    val parts = storageParts(usage, ios).filter { it.bytes > 0 }
    val (value, unit) = sizeLabel(usage.total.toULong()).split(' ')
    Card(Modifier.padding(horizontal = LocalPageFrame.current.side).padding(bottom = 18.dp)) {
        BigNumber(value, unit)
        Text("used by Hushpen", style = MaterialTheme.typography.bodyMedium, color = ios.secondary)
        Row(Modifier.padding(top = 14.dp).fillMaxWidth().height(20.dp).clip(CircleShape).background(ios.track), Arrangement.spacedBy(2.dp)) {
            // A small part still shows as a sliver.
            parts.forEach { Box(Modifier.weight((it.bytes.toFloat() / usage.total).coerceAtLeast(.012f)).fillMaxHeight().background(it.color)) }
        }
        FlowRow(Modifier.padding(top = 12.dp), Arrangement.spacedBy(16.dp), Arrangement.spacedBy(6.dp)) {
            parts.forEach {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(9.dp).background(it.color, CircleShape))
                    Text("${it.name} ${sizeLabel(it.bytes.toULong())}", style = MaterialTheme.typography.bodySmall, color = ios.secondary, maxLines = 1, modifier = Modifier.padding(start = 6.dp))
                }
            }
        }
    }
}

private class StoragePart(val name: String, val bytes: Long, val color: Color)

private fun storageParts(usage: StorageUsage, ios: IosColors) = listOf(
    StoragePart("Models", usage.models, ios.tint),
    StoragePart("History", usage.history, ios.orange),
    StoragePart("Audio", usage.audio, ios.green),
    StoragePart("Clipboard", usage.clipboard, ios.red),
    StoragePart("Cache", usage.cache, ios.secondary),
)

/** What the list shows and in which order, as two words with a menu each. */
@Composable
private fun Order(state: StorageState, model: StorageViewModel) {
    Row(Modifier.fillMaxWidth().padding(horizontal = LocalPageFrame.current.side + 4.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        val all = MenuItem("Everything", checked = state.kinds.isEmpty()) { state.kinds.forEach(model::toggleKind) }
        MenuWord(
            if (state.kinds.isEmpty()) "Everything" else state.presentKinds.filter { it in state.kinds }.joinToString { kindLabel(it) }, "Shown",
            listOf(all) + state.presentKinds.map { kind -> MenuItem(kindLabel(kind), checked = kind in state.kinds) { model.toggleKind(kind) } }, Modifier.weight(1f, fill = false),
        )
        MenuWord(state.sort.label, "Order", StorageSort.entries.map { sort -> MenuItem(sort.label, checked = sort == state.sort) { model.sort(sort) } })
    }
}

@Composable
private fun MenuWord(text: String, says: String, items: List<MenuItem>, modifier: Modifier = Modifier) {
    val ios = LocalIos.current
    val anchor = remember { Anchor() }
    var open by remember { mutableStateOf(false) }
    Row(
        modifier.anchor(anchor).clip(CircleShape).clickable(role = Role.DropdownList, onClickLabel = says) { open = true }.heightIn(min = 44.dp).padding(horizontal = 12.dp),
        Arrangement.spacedBy(5.dp), Alignment.CenterVertically,
    ) {
        Text(text, style = MaterialTheme.typography.bodyMedium, color = ios.tint, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
        Icon(painterResource(R.drawable.f7_chevron_up_chevron_down), contentDescription = null, tint = ios.tint, modifier = Modifier.size(13.dp).clearAndSetSemantics { })
    }
    IosMenu(open, anchor, items) { open = false }
}

private fun kindLabel(kind: String) = when (kind) {
    "model" -> "Models"
    "voice" -> "Voices"
    "history" -> "History"
    "audio" -> "Audio"
    "cache" -> "Cache"
    "clipboard" -> "Clipboard"
    else -> kind.replaceFirstChar { it.uppercase() }
}
