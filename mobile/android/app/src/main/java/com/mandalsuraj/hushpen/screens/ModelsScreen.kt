package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.TINY_ASR
import com.mandalsuraj.hushpen.core.LargeModel
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.download.Attempt
import com.mandalsuraj.hushpen.ui.Advanced
import com.mandalsuraj.hushpen.ui.Anchor
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CardShape
import com.mandalsuraj.hushpen.ui.Chevron
import com.mandalsuraj.hushpen.ui.FadedLine
import com.mandalsuraj.hushpen.ui.FocusFill
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupGap
import com.mandalsuraj.hushpen.ui.IosConfirm
import com.mandalsuraj.hushpen.ui.IosListSheet
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.IosSwitch
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.Meter
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.ProgressRing
import com.mandalsuraj.hushpen.ui.TouchBox
import com.mandalsuraj.hushpen.ui.anchor
import com.mandalsuraj.hushpen.ui.groupRows
import com.mandalsuraj.hushpen.ui.readable

/** The iPhone app's Models page: one card for each model, and one for all TinyASR packs. */
@Composable
fun ModelsScreen(model: ModelsViewModel, settings: SettingsViewModel, beforeDownload: () -> Unit, onBack: (() -> Unit)?) {
    val catalog by model.models.collectAsStateWithLifecycle()
    val tooLarge by model.tooLarge.collectAsStateWithLifecycle()
    val selected by model.selectedModel.collectAsStateWithLifecycle()
    val selectedCleanup by model.selectedCleanupModel.collectAsStateWithLifecycle()
    val download = model.download.collectAsStateWithLifecycle()
    val status by model.status.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    val moved by model.moved.collectAsStateWithLifecycle()
    // It stays for this visit. Without a model it stays until one is there.
    DisposableEffect(Unit) { onDispose { if (model.models.value.any { it.id == model.selectedModel.value && it.status == ModelStatus.READY }) model.seenMoved() } }
    val cleanup by settings.cleanupEnabled.collectAsStateWithLifecycle()
    val available by settings.systemAvailable.collectAsStateWithLifecycle()
    val failed by settings.notice.collectAsStateWithLifecycle()
    val (speech, others) = remember(catalog) { catalog.partition { it.kind == ModelKind.SPEECH } }
    val (packs, single) = remember(speech) { speech.partition { it.id.startsWith(TINY_ASR) } }
    val front = frontPack(packs, selected)
    val listed = single + listOfNotNull(front)
    val device = deviceKind()
    // The model in use, then the other downloaded ones, then the recommended one. Taken once, so no card moves when a tap or a download changes that.
    val order = remember(speech.map { it.id }) {
        listed.sortedWith(compareByDescending<Model> { it.status == ModelStatus.READY && it.id == selected }.thenByDescending { it.status == ModelStatus.READY }.thenByDescending { it.recommended }).map(::place)
    }
    val loading by remember { derivedStateOf { download.value.keys } }
    val stored = catalog.filter { it.kind != ModelKind.SYSTEM_CLEANUP && it.status != ModelStatus.MISSING && it.id !in loading }
    val work = ModelWork(model, download, status, beforeDownload)
    var choosing by rememberSaveable { mutableStateOf(false) }

    ListScreen("Models", onBack, actions = { GlassButton(R.drawable.f7_arrow_clockwise, "Refresh") { model.refresh() } }) {
        Notices(listOfNotNull(moved, notice, failed))
        val side = LocalPageFrame.current.side
        Column(Modifier.padding(start = side, end = side, bottom = GroupGap), Arrangement.spacedBy(8.dp)) {
            Header("Speech to text")
            if (speech.isEmpty()) IosSpinner(LocalIos.current.secondary, Modifier.padding(24.dp).size(20.dp).align(Alignment.CenterHorizontally))
            listed.sortedBy { order.indexOf(place(it)) }.forEach { if (it == front && packs.size > 1) PacksCard(it, packs, selected, work) { choosing = true } else ModelCard(it, selected, work) }
            TooLarge(tooLarge, ModelKind.SPEECH)
            Note(if (status.busy) DOWNLOAD_NOTE else "Tap a downloaded model to use it for the keyboard.")
            if (others.isNotEmpty() || tooLarge.any { it.kind == ModelKind.CLEANUP }) {
                Header("Text cleanup", Modifier.padding(top = 14.dp))
                CleanupSwitch(cleanup) { settings.setCleanup(it) }
                others.forEach { if (it.kind == ModelKind.SYSTEM_CLEANUP) SystemCard(it, cleanup, available) else ModelCard(it, selectedCleanup, work) }
                TooLarge(tooLarge, ModelKind.CLEANUP)
                Note("While Hushpen is on screen, it uses Android's built-in model if this $device has one. In other apps, it uses the downloaded cleanup model you chose. Kirinki Edit goes first for English.")
                Note("Edit by Voice needs one of these: a cleanup model other than Kirinki Edit or S1-mini, a paired computer, an online model, or Android's built-in model while Hushpen is on screen.")
            }
        }
        if (stored.isNotEmpty()) ListGroup(Advanced, collapsed = true) {
            stored.forEach { entry -> danger("Delete ${entry.name}", "Delete ${entry.name}?", "This frees ${sizeLabel(entry.bytes)}. You can download it again.", "Delete") { model.delete(entry.id) } }
        }
    }
    if (choosing && packs.isNotEmpty()) PacksSheet(packs, selected, work) { choosing = false }
}

/** The TinyASR pack that stands for all of them: the one in use, else the recommended one, else one that is here. */
internal fun frontPack(packs: List<Model>, selected: String) =
    packs.firstOrNull { it.id == selected && it.status == ModelStatus.READY } ?: packs.firstOrNull { it.recommended } ?: packs.firstOrNull { it.status == ModelStatus.READY } ?: packs.firstOrNull()

/** The packs share one card, so they have one place on the page. */
private fun place(entry: Model) = if (entry.id.startsWith(TINY_ASR)) TINY_ASR else entry.id

/** "Spanish" for "TinyASR Spanish". */
private fun packName(entry: Model) = entry.name.removePrefix("TinyASR ")

/** What the cards of the page need for their buttons. */
private class ModelWork(val model: ModelsViewModel, val download: State<Map<String, DownloadState>>, val status: DownloadStatus, val beforeDownload: () -> Unit)

/** What a model is doing now. */
private class Doing(private val entry: Model, selected: String, private val download: DownloadState?, private val status: DownloadStatus) {
    val queued = download?.queued == true
    val active = !queued && (download != null || entry.id in status.active)
    val ready = entry.status == ModelStatus.READY
    val inUse = ready && entry.id == selected
    private val failure = status.failureFor(entry.id)?.takeIf { !ready && !active }
    val broken = failure != null || entry.status == ModelStatus.DAMAGED
    val part = if (download != null && download.total > 0u && !download.verifying) (download.done.toDouble() / download.total.toDouble()).toFloat() else null

    /** What there is to say about it, or nothing while it only waits to be used. */
    val news = when {
        status.active[entry.id] == Attempt.Offline -> "Waiting for a network connection"
        status.active[entry.id] == Attempt.Retrying -> "Connection lost. Trying again"
        active && download?.verifying == true -> CHECKING_FILE
        active && download != null && download.total > 0u -> "Downloading ${sizeLabel(download.done)} of ${sizeLabel(download.total)}"
        active -> "Starting the download"
        queued -> "Queued"
        failure != null -> "Download failed. ${readable(failure.message)}"
        entry.status == ModelStatus.DAMAGED -> "${sizeLabel(entry.bytes)} \u00B7 Damaged. Download it again."
        entry.status == ModelStatus.NEEDS_VERIFICATION -> "${sizeLabel(entry.bytes)} \u00B7 Not verified. Tap the shield to verify."
        else -> null
    }
}

/** Only the card of the model that downloads is made again while its file arrives. */
@Composable
private fun doing(entry: Model, selected: String, work: ModelWork): Doing {
    val mine by remember(entry.id, work.download) { derivedStateOf { work.download.value[entry.id] } }
    return Doing(entry, selected, mine, work.status)
}

/** The pack in use or the recommended one, and under a faint line the row that opens all packs. */
@Composable
private fun PacksCard(front: Model, packs: List<Model>, selected: String, work: ModelWork, onOpen: () -> Unit) {
    val ios = LocalIos.current
    val others = packs.filter { it.id != front.id }
    Column(Modifier.fillMaxWidth().clip(CardShape).background(ios.item).padding(PartGap)) {
        val now = doing(front, selected, work)
        Column(
            Modifier.fillMaxWidth().clip(EntryShape).then(if (now.ready && !now.inUse) Modifier.clickable(role = Role.Button) { work.model.select(front.id) } else Modifier)
                .testTag("models.${front.id}").padding(16.dp - PartGap),
        ) { ModelBody(front, now, work) }
        // The line has the same room above and below it.
        Box(Modifier.padding(vertical = PartGap)) { FadedLine() }
        // One of the other packs that downloads, waits or has failed shows here too.
        val busy = others.map { it to doing(it, selected, work) }.filter { (_, now) -> now.active || now.queued || now.broken }.minByOrNull { (_, now) -> if (now.active) 0 else if (now.queued) 1 else 2 }
        Row(
            Modifier.fillMaxWidth().clip(EntryShape).clickable(role = Role.Button, onClick = onOpen).testTag("models.packs").padding(horizontal = 16.dp - PartGap, vertical = 8.dp),
            Arrangement.spacedBy(8.dp), Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("More language packs")
                val (text, color) = busy?.let { (entry, now) -> "${packName(entry)}: ${now.news}" to if (now.broken) ios.red else ios.secondary } ?: (others.take(3).joinToString(", ", postfix = if (others.size > 3) " and more" else "", transform = ::packName) to ios.secondary)
                Text(text, style = MaterialTheme.typography.bodySmall, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (busy != null && !busy.second.broken) TouchBox("Cancel download", 32, onClick = { work.model.cancelDownload(busy.first.id) }) { ProgressRing(busy.second.part) }
            else {
                Text("${others.size}", color = ios.secondary)
                Chevron()
            }
        }
    }
}

/** The room between the edge of a card and the parts in it that take a tap. */
private val PartGap = 4.dp

/** Every TinyASR pack with its languages. The downloaded ones come first. */
@Composable
private fun PacksSheet(packs: List<Model>, selected: String, work: ModelWork, onClose: () -> Unit) {
    // Taken once, so no row moves under the finger.
    val order = remember { packs.sortedWith(compareByDescending<Model> { it.status == ModelStatus.READY && it.id == selected }.thenByDescending { it.status == ModelStatus.READY }.thenByDescending { it.recommended }.thenBy(::packName)).map { it.id } }
    val sorted = remember(packs) { packs.sortedBy { order.indexOf(it.id) } }
    IosListSheet("Language packs", onClose) {
        groupRows(sorted, key = { it.id }) { PackRow(it, selected, work) }
        item(key = "note") { GroupFooter("Each pack is a TinyASR speech model for these languages.", Modifier.padding(horizontal = LocalPageFrame.current.side).padding(bottom = 16.dp)) }
    }
}

@Composable
private fun PackRow(entry: Model, selected: String, work: ModelWork) {
    val ios = LocalIos.current
    val now = doing(entry, selected, work)
    // Many packs are named after their only language, which needs no second line.
    val languages = remember(entry.id) { work.model.languages(entry.id).joinToString(", ").takeIf { it.isNotEmpty() && it != packName(entry) } }
    val anchor = remember { Anchor() }
    var asking by remember { mutableStateOf(false) }
    ListRow(
        packName(entry), Modifier.testTag("packs.${entry.id}").then(if (now.ready && !now.inUse) Modifier.clickable(role = Role.Button) { work.model.select(entry.id) } else Modifier),
        detail = languages,
        below = { Fact(now.news ?: if (entry.recommended) "${sizeLabel(entry.bytes)} \u00B7 Recommended" else sizeLabel(entry.bytes), if (now.broken) ios.red else ios.secondary, Modifier.padding(top = 2.dp)) },
    ) {
        Spacer(Modifier.width(12.dp))
        if (now.ready) {
            GlyphButton(R.drawable.f7_trash, "Delete ${entry.name}", Modifier.anchor(anchor), size = 22, color = ios.secondary) { asking = true }
            IosConfirm(asking, anchor, "Delete ${entry.name}?", "This frees ${sizeLabel(entry.bytes)}. You can download it again.", "Delete", { work.model.delete(entry.id) }) { asking = false }
            Spacer(Modifier.width(20.dp))
        }
        ModelButton(entry, now, work)
    }
}

/** The models this phone is too small for, gray and last, each with the memory it needs. */
@Composable
private fun TooLarge(all: List<LargeModel>, kind: ModelKind) = all.filter { it.kind == kind }.distinctBy { if (it.id.startsWith(TINY_ASR)) TINY_ASR else it.id }.forEach { entry ->
    val device = deviceKind()
    Card(Modifier.semantics(mergeDescendants = true) { }.testTag("models.large.${entry.id}")) {
        Column(Modifier.alpha(.5f)) {
            Text(if (entry.id.startsWith(TINY_ASR)) "TinyASR" else entry.name, style = MaterialTheme.typography.titleMedium)
            if (entry.description.isNotEmpty()) Text(entry.description.onThis(device), style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 4.dp))
        }
        Fact("Needs a $device with ${entry.memoryGb} GB of memory", modifier = Modifier.padding(top = 12.dp))
    }
}

/** AI Cleanup, here too: a cleanup model does nothing while it is off. */
@Composable
private fun CleanupSwitch(on: Boolean, onChange: (Boolean) -> Unit) = Card(Modifier.clip(CardShape).toggleable(on, interactionSource = null, indication = FocusFill, role = Role.Switch, onValueChange = onChange)) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.f7_text_badge_checkmark), contentDescription = null, tint = LocalIos.current.tint, modifier = Modifier.size(24.dp))
        Text("AI Cleanup", modifier = Modifier.weight(1f))
        IosSwitch(on)
    }
}

@Composable
private fun Header(text: String, modifier: Modifier = Modifier) =
    Text(text, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = LocalIos.current.secondary, modifier = modifier.padding(horizontal = 4.dp).semantics { heading() })

@Composable
private fun Note(text: String) = Text(text, style = MaterialTheme.typography.bodySmall, color = LocalIos.current.secondary, modifier = Modifier.padding(horizontal = 4.dp))

/** A name with its button on one line, what the model is for, and one line of facts. Every state has the same height, so a download moves nothing. */
@Composable
private fun CardLines(name: String, description: String, button: @Composable () -> Unit, facts: @Composable () -> Unit) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Text(name, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
        // The button is higher than the line and takes no room for it.
        Box(Modifier.size(GlyphSize.dp, 22.dp).wrapContentSize(unbounded = true)) { button() }
    }
    Text(description, style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 4.dp))
    Box(Modifier.padding(top = 12.dp).fillMaxWidth().heightIn(min = 16.dp), Alignment.CenterStart) { facts() }
}

/** The iPhone's sign at the end of a card, in a place a finger can hit 44 around. */
private const val GlyphSize = 28

@Composable
private fun SystemCard(entry: Model, cleanup: Boolean, available: Boolean) = Card {
    val device = deviceKind()
    CardLines(entry.name, "Built into this $device", {
        if (cleanup && available) Icon(painterResource(R.drawable.f7_checkmark_circle_fill), contentDescription = "On", tint = LocalIos.current.tint, modifier = Modifier.size(GlyphSize.dp))
    }) { Fact(if (!cleanup) "Off. Turn on AI Cleanup above." else if (available) "Works only while the Hushpen app is on screen. The keyboard cannot use it in other apps." else "Not on this $device. Use a downloaded cleanup model below.") }
}

@Composable
private fun ModelCard(entry: Model, selected: String, work: ModelWork) {
    val now = doing(entry, selected, work)
    Card(Modifier.testTag("models.${entry.id}"), if (now.ready && !now.inUse) ({ work.model.select(entry.id) }) else null) { ModelBody(entry, now, work) }
}

@Composable
private fun ModelBody(entry: Model, now: Doing, work: ModelWork) {
    val details = remember(entry.id) { work.model.details(entry.id) }
    val purpose = details?.description?.onThis(deviceKind()) ?: speechPurpose(entry)
    CardLines(entry.name, if (entry.recommended) "Recommended. $purpose" else purpose, { ModelButton(entry, now, work) }) {
        // Large text takes a second line.
        if (now.news != null) Fact(now.news, if (now.broken) LocalIos.current.red else LocalIos.current.secondary)
        else FlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            if (details != null) {
                Meter("Accuracy", details.accuracy.toInt())
                Meter("Speed", details.speed.toInt())
            }
            Box(Modifier.weight(1f).width(IntrinsicSize.Max), Alignment.CenterEnd) { Fact(sizeLabel(entry.bytes)) }
        }
    }
}

/** Downloads, cancels, verifies or uses a model. */
@Composable
private fun ModelButton(entry: Model, now: Doing, work: ModelWork) {
    val ios = LocalIos.current
    when {
        now.active || now.queued -> TouchBox("Cancel download", GlyphSize, onClick = { work.model.cancelDownload(entry.id) }) { ProgressRing(now.part) }
        now.ready -> GlyphButton(R.drawable.f7_checkmark_circle_fill, if (now.inUse) "In use" else "Use ${entry.name}", size = GlyphSize, color = if (now.inUse) ios.tint else ios.tertiary) { if (!now.inUse) work.model.select(entry.id) }
        entry.status == ModelStatus.NEEDS_VERIFICATION -> GlyphButton(R.drawable.f7_checkmark_shield, "Verify ${entry.name}", size = GlyphSize) { work.model.verify(entry.id) }
        else -> GlyphButton(R.drawable.f7_arrow_down_circle, "Download ${entry.name}", size = GlyphSize, color = if (now.broken) ios.red else ios.tint) {
            work.beforeDownload()
            work.model.download(entry.id)
        }
    }
}

@Composable
private fun Fact(text: String, color: Color = LocalIos.current.secondary, modifier: Modifier = Modifier) = Text(text, style = MaterialTheme.typography.bodySmall, color = color, modifier = modifier)
