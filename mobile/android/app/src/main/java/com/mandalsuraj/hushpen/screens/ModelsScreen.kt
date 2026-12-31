package com.mandalsuraj.hushpen.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.TINY_ASR
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.ui.Advanced
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CardShape
import com.mandalsuraj.hushpen.ui.Chevron
import com.mandalsuraj.hushpen.ui.FocusFill
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.GroupGap
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.IosSwitch
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.Meter
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.ProgressRing
import com.mandalsuraj.hushpen.ui.TouchBox
import com.mandalsuraj.hushpen.ui.readable

/** The iPhone app's Models page: one card for each model. */
@Composable
fun ModelsScreen(model: ModelsViewModel, settings: SettingsViewModel, beforeDownload: () -> Unit, onBack: (() -> Unit)?) {
    val catalog by model.models.collectAsStateWithLifecycle()
    val selected by model.selectedModel.collectAsStateWithLifecycle()
    val selectedCleanup by model.selectedCleanupModel.collectAsStateWithLifecycle()
    val download by model.download.collectAsStateWithLifecycle()
    val status by model.status.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    val moved by model.moved.collectAsStateWithLifecycle()
    // It stays for this visit. Without a model it stays until one is there.
    DisposableEffect(Unit) { onDispose { if (model.models.value.any { it.id == model.selectedModel.value && it.status == ModelStatus.READY }) model.seenMoved() } }
    val cleanup by settings.cleanupEnabled.collectAsStateWithLifecycle()
    val available by settings.systemAvailable.collectAsStateWithLifecycle()
    val failed by settings.notice.collectAsStateWithLifecycle()
    val (speech, others) = catalog.partition { it.kind == ModelKind.SPEECH }
    val device = deviceKind()
    // The model in use, then the other downloaded ones, then the recommended one. Taken once, so no card moves when a tap or a download changes that.
    val order = remember(speech.map { it.id }) {
        speech.sortedWith(compareByDescending<Model> { it.status == ModelStatus.READY && it.id == selected }.thenByDescending { it.status == ModelStatus.READY }.thenByDescending { it.recommended }).map { it.id }
    }
    val folded = remember(speech.map { it.id }) { foldedPacks(speech, selected).map { it.id }.toSet() }
    val (packs, listed) = speech.partition { it.id in folded }
    val stored = catalog.filter { it.kind != ModelKind.SYSTEM_CLEANUP && it.status != ModelStatus.MISSING && it.id != download.modelId }

    ListScreen("Models", onBack, actions = { GlassButton(R.drawable.f7_arrow_clockwise, "Refresh") { model.refresh() } }) {
        Notices(listOfNotNull(moved, notice, failed))
        val side = LocalPageFrame.current.side
        Column(Modifier.padding(start = side, end = side, bottom = GroupGap), Arrangement.spacedBy(8.dp)) {
            Header("Speech to text")
            if (speech.isEmpty()) IosSpinner(LocalIos.current.secondary, Modifier.padding(24.dp).size(20.dp).align(Alignment.CenterHorizontally))
            listed.sortedBy { order.indexOf(it.id) }.forEach { ModelCard(it, selected, download, status, model, beforeDownload) }
            if (packs.isNotEmpty()) Packs { packs.forEach { ModelCard(it, selected, download, status, model, beforeDownload) } }
            Note(if (status.busy) DOWNLOAD_NOTE else "Tap a downloaded model to use it for the keyboard.")
            if (others.isNotEmpty()) {
                Header("Text cleanup", Modifier.padding(top = 14.dp))
                CleanupSwitch(cleanup) { settings.setCleanup(it) }
                others.forEach { if (it.kind == ModelKind.SYSTEM_CLEANUP) SystemCard(it, cleanup, available) else ModelCard(it, selectedCleanup, download, status, model, beforeDownload) }
                Note("While Hushpen is on screen, it uses Android's built-in model if this $device has one. In other apps, it uses the downloaded cleanup model you chose. Kirinki Edit, if you chose it, comes first for English with the unchanged General preset.")
                Note("Edit by Voice needs one of these: a cleanup model other than Kirinki Edit or S1-mini, a paired computer, an online model, or Android's built-in model while Hushpen is on screen.")
            }
        }
        if (stored.isNotEmpty()) ListGroup(Advanced, collapsed = true) {
            stored.forEach { entry -> danger("Delete ${entry.name}", "Delete ${entry.name}?", "This frees ${sizeLabel(entry.bytes)}. You can download it again.", "Delete") { model.delete(entry.id) } }
        }
    }
}

/** The TinyASR packs for languages the person has not asked for: not downloaded, not in use, and not recommended. */
internal fun foldedPacks(speech: List<Model>, selected: String) =
    speech.filter { it.id.startsWith(TINY_ASR) && it.status == ModelStatus.MISSING && !it.recommended && it.id != selected }

/** There is a TinyASR pack for each group of languages. One row opens the [cards] of all that are left. */
@Composable
private fun Packs(cards: @Composable () -> Unit) = Column {
    var open by rememberSaveable { mutableStateOf(false) }
    val turn by animateFloatAsState(if (open) 90f else 0f, tween(180), label = "packs")
    Card(Modifier.testTag("models.packs").semantics { stateDescription = if (open) "Expanded" else "Collapsed" }, onClick = { open = !open }) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Text("TinyASR for Other Languages", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            Chevron(turn)
        }
    }
    AnimatedVisibility(open, enter = expandVertically(tween(180), Alignment.Top) + fadeIn(tween(180)), exit = shrinkVertically(tween(180), Alignment.Top) + fadeOut(tween(180))) {
        Column(Modifier.padding(top = 8.dp), Arrangement.spacedBy(8.dp)) { cards() }
    }
}

/** AI Cleanup, here too: a cleanup model does nothing while it is off. */
@Composable
private fun CleanupSwitch(on: Boolean, onChange: (Boolean) -> Unit) = Card(Modifier.clip(CardShape).toggleable(on, interactionSource = null, indication = FocusFill, role = Role.Switch, onValueChange = onChange)) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Text("AI Cleanup", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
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
private fun CardBody(entry: Model, description: String, modifier: Modifier, onClick: (() -> Unit)?, button: @Composable () -> Unit, facts: (@Composable () -> Unit)?) = Card(modifier, onClick) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Text(entry.name, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
        // The button is higher than the line and takes no room for it.
        Box(Modifier.size(44.dp, 22.dp).wrapContentSize(unbounded = true)) { button() }
    }
    Text(description, style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 4.dp))
    if (facts != null) Box(Modifier.padding(top = 12.dp).fillMaxWidth().heightIn(min = 16.dp), Alignment.CenterStart) { facts() }
}

@Composable
private fun SystemCard(entry: Model, cleanup: Boolean, available: Boolean) {
    val device = deviceKind()
    CardBody(entry, "Built into this $device", Modifier, null, {
        if (cleanup && available) Icon(painterResource(R.drawable.f7_checkmark_circle_fill), contentDescription = "On", tint = LocalIos.current.tint, modifier = Modifier.size(32.dp))
    }) { Fact(if (!cleanup) "Off. Turn on AI Cleanup above." else if (available) "Works only while the Hushpen app is on screen. The keyboard cannot use it in other apps." else "Not on this $device. Use a downloaded cleanup model below.") }
}

@Composable
private fun ModelCard(entry: Model, selected: String, download: DownloadState, status: DownloadStatus, model: ModelsViewModel, beforeDownload: () -> Unit) {
    val ios = LocalIos.current
    val details = model.details(entry.id)
    val active = download.modelId == entry.id || status.modelId == entry.id
    val queued = entry.id in status.queued
    val ready = entry.status == ModelStatus.READY
    val inUse = ready && entry.id == selected
    val failure = status.failureFor(entry.id)?.takeIf { !ready && !active }
    val broken = failure != null || entry.status == ModelStatus.DAMAGED
    val part = if (download.modelId == entry.id && download.total > 0u && !download.verifying) (download.done.toDouble() / download.total.toDouble()).toFloat() else null
    val size = sizeLabel(entry.bytes)
    val purpose = details?.description?.onThis(deviceKind()) ?: speechPurpose(entry)

    CardBody(
        entry, if (entry.recommended) "Recommended. $purpose" else purpose, Modifier.testTag("models.${entry.id}"), if (ready && !inUse) ({ model.select(entry.id) }) else null,
        button = {
            when {
                active || queued -> TouchBox("Cancel download", 32, onClick = model::cancelDownload) { ProgressRing(part) }
                ready -> GlyphButton(R.drawable.f7_checkmark_circle_fill, if (inUse) "In use" else "Use ${entry.name}", color = if (inUse) ios.tint else ios.tertiary) { if (!inUse) model.select(entry.id) }
                entry.status == ModelStatus.NEEDS_VERIFICATION -> GlyphButton(R.drawable.f7_checkmark_shield, "Verify ${entry.name}") { model.verify(entry.id) }
                else -> GlyphButton(R.drawable.f7_arrow_down_circle, "Download ${entry.name}", color = if (broken) ios.red else ios.tint) {
                    beforeDownload()
                    model.download(entry.id)
                }
            }
        },
    ) {
        when {
            active && status.waitingForNetwork -> Fact("Waiting for a network connection")
            active && status.retryInMs > 0 -> Fact("Connection lost. Trying again")
            active && download.verifying -> Fact(CHECKING_FILE)
            active && download.total > 0u -> Fact("Downloading ${sizeLabel(download.done)} of ${sizeLabel(download.total)}")
            active -> Fact("Starting the download")
            queued -> Fact("Queued")
            failure != null -> Fact("Download failed. ${readable(failure.message)}", ios.red)
            entry.status == ModelStatus.DAMAGED -> Fact("$size \u00B7 Damaged. Download it again.", ios.red)
            entry.status == ModelStatus.NEEDS_VERIFICATION -> Fact("$size \u00B7 Not verified. Tap the shield to verify.")
            // Large text takes a second line.
            else -> FlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                if (details != null) {
                    Meter("Accuracy", details.accuracy.toInt())
                    Meter("Speed", details.speed.toInt())
                }
                Box(Modifier.weight(1f).width(IntrinsicSize.Max), Alignment.CenterEnd) { Fact(size) }
            }
        }
    }
}

@Composable
private fun Fact(text: String, color: Color = LocalIos.current.secondary) = Text(text, style = MaterialTheme.typography.bodySmall, color = color)
