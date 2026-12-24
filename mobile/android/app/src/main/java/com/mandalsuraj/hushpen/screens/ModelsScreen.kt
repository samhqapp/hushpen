package com.mandalsuraj.hushpen.screens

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
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.GroupGap
import com.mandalsuraj.hushpen.ui.IosSpinner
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
    val cleanup by settings.cleanupEnabled.collectAsStateWithLifecycle()
    val available by settings.systemAvailable.collectAsStateWithLifecycle()
    val (speech, others) = catalog.partition { it.kind == ModelKind.SPEECH }

    ListScreen("Models", onBack, actions = { GlassButton(R.drawable.f7_arrow_clockwise, "Refresh") { model.refresh() } }) {
        Notices(listOfNotNull(notice))
        val side = LocalPageFrame.current.side
        Column(Modifier.padding(start = side, end = side, bottom = GroupGap), Arrangement.spacedBy(8.dp)) {
            Header("Speech to text")
            if (speech.isEmpty()) IosSpinner(LocalIos.current.secondary, Modifier.padding(24.dp).size(20.dp).align(Alignment.CenterHorizontally))
            speech.sortedByDescending { it.recommended }.forEach { ModelCard(it, selected, download, status, model, beforeDownload) }
            Note("Tap a downloaded model to use it for the keyboard.")
            if (others.isNotEmpty()) {
                Header("Text cleanup", Modifier.padding(top = 14.dp))
                others.forEach { if (it.kind == ModelKind.SYSTEM_CLEANUP) SystemCard(it, cleanup, available) else ModelCard(it, selectedCleanup, download, status, model, beforeDownload) }
                Note("The system model is first when available. Otherwise, Hushpen uses your selected downloaded cleanup model. Turn AI Cleanup on in Settings.")
            }
        }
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
    }) { Fact(if (!cleanup) "Off. Turn on AI Cleanup in Settings." else if (available) "Works while Hushpen itself is open." else "Not on this $device. Use a downloaded cleanup model below.") }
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
                entry.status == ModelStatus.NEEDS_VERIFICATION -> GlyphButton(R.drawable.f7_checkmark_shield, "Check ${entry.name}") { model.verify(entry.id) }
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
            active && download.verifying -> Fact("Checking the file")
            active && download.total > 0u -> Fact("Downloading ${sizeLabel(download.done)} of ${sizeLabel(download.total)}")
            active -> Fact("Starting the download")
            queued -> Fact("Queued")
            failure != null -> Fact("Download failed. ${readable(failure.message)}", ios.red)
            entry.status == ModelStatus.DAMAGED -> Fact("$size \u00B7 Damaged. Download it again.", ios.red)
            entry.status == ModelStatus.NEEDS_VERIFICATION -> Fact("$size \u00B7 Not checked")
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
