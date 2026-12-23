package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.data.HistoryStats
import com.mandalsuraj.hushpen.data.StorageUsage
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.Gauge
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalWidthClass
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.Panel
import com.mandalsuraj.hushpen.ui.ReadyMark
import com.mandalsuraj.hushpen.ui.SectionHeader
import com.mandalsuraj.hushpen.ui.WidthClass

@Composable
fun HomeScreen(
    onboarding: OnboardingViewModel,
    home: HomeViewModel,
    models: ModelsViewModel,
    onMicrophone: () -> Unit,
    onKeyboardSettings: () -> Unit,
    onKeyboardPicker: () -> Unit,
    beforeDownload: () -> Unit,
    onOpen: (Screen) -> Unit,
) {
    val setup by onboarding.state.collectAsStateWithLifecycle()
    val catalog by models.models.collectAsStateWithLifecycle()
    val selected by models.selectedModel.collectAsStateWithLifecycle()
    val download by models.download.collectAsStateWithLifecycle()
    val status by models.status.collectAsStateWithLifecycle()
    val notice by models.notice.collectAsStateWithLifecycle()
    val stats by home.stats.collectAsStateWithLifecycle()
    val week by home.week.collectAsStateWithLifecycle()
    val storage by home.storage.collectAsStateWithLifecycle()
    val speech = catalog.filter { it.kind == ModelKind.SPEECH }
    val current = speech.firstOrNull { it.id == selected } ?: speech.firstOrNull { it.recommended }
    val size = LocalWidthClass.current
    val ready = setup.keyboardEnabled && setup.keyboardSelected && setup.microphoneGranted

    val primary: @Composable ColumnScope.() -> Unit = {
        if (!ready) SetupGuide(setup, onKeyboardSettings, onKeyboardPicker, onMicrophone)
        SectionHeader("Try it")
        TryKeyboard(setup.keyboardSelected, onKeyboardPicker)
        Spacer(Modifier.height(16.dp))
        ListGroup { row { shape -> SpeechModelSetup(shape, current, download, status, models, beforeDownload, onOpen) } }
    }
    val secondary: @Composable ColumnScope.() -> Unit = {
        stats?.let { all ->
            SectionHeader("Your dictation")
            StatsPanel(all, week)
        }
        storage?.takeIf { HomeViewModel.showsStorage(it) }?.let { usage ->
            SectionHeader("Storage")
            StoragePanel(usage) { onOpen(Screen.Storage) }
        }
        if (size == WidthClass.Compact) {
            Spacer(Modifier.height(16.dp))
            ListGroup {
                link("Models", "Speech and cleanup models", R.drawable.ms_deployed_code) { onOpen(Screen.Models) }
                link("History", "Search, copy, and export dictations", R.drawable.ms_replay) { onOpen(Screen.History) }
                link("Settings", "Dictation, cleanup, keyboard, and more", R.drawable.ms_settings) { onOpen(Screen.Settings) }
            }
        }
    }

    ListScreen(title = "Hushpen", maxWidth = if (size == WidthClass.Expanded) 1120.dp else 720.dp) {
        Notices(listOfNotNull(notice))
        if (size == WidthClass.Expanded) {
            Row(Modifier.fillMaxWidth()) {
                Column(Modifier.weight(1f), content = primary)
                Column(Modifier.weight(1f), content = secondary)
            }
        } else {
            primary()
            secondary()
        }
    }
}

private fun com.mandalsuraj.hushpen.ui.GroupScope.link(headline: String, supporting: String, icon: Int, onClick: () -> Unit) = row { shape ->
    GroupItem(
        shape = shape,
        headline = headline,
        supporting = supporting,
        icon = icon,
        modifier = Modifier.clickable(onClick = onClick),
        trailing = { Icon(painterResource(R.drawable.ms_arrow_forward), contentDescription = null) },
    )
}

@Composable
private fun SetupGuide(setup: OnboardingState, onKeyboardSettings: () -> Unit, onKeyboardPicker: () -> Unit, onMicrophone: () -> Unit) {
    SectionHeader("Set up the keyboard")
    ListGroup(Modifier.testTag("home.setup")) {
        row { shape -> SetupStep(shape, 1, "Turn on Hushpen", "In your phone's keyboard settings", setup.keyboardEnabled, "Turn on", true, onKeyboardSettings) }
        row { shape -> SetupStep(shape, 2, "Switch to Hushpen", "Pick it as your keyboard", setup.keyboardSelected, "Switch", setup.keyboardEnabled, onKeyboardPicker) }
        row { shape -> SetupStep(shape, 3, "Allow the microphone", "Needed to hear you dictate", setup.microphoneGranted, "Allow", true, onMicrophone) }
    }
}

@Composable
private fun SetupStep(shape: Shape, number: Int, headline: String, supporting: String, done: Boolean, action: String, enabled: Boolean, onClick: () -> Unit) {
    GroupItem(
        shape = shape,
        headline = headline,
        supporting = if (done) "Done" else supporting,
        modifier = if (done || !enabled) Modifier else Modifier.clickable(onClick = onClick),
        leading = {
            Box(
                Modifier.size(32.dp).background(if (done) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.secondaryContainer, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                if (done) {
                    Icon(painterResource(R.drawable.ms_check), contentDescription = "Done", tint = MaterialTheme.colorScheme.onPrimary, modifier = Modifier.size(18.dp))
                } else {
                    Text("$number", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSecondaryContainer)
                }
            }
        },
        trailing = if (done) null else {
            { FilledTonalButton(onClick = onClick, enabled = enabled) { Text(action) } }
        },
    )
}

@Composable
private fun TryKeyboard(selected: Boolean, onKeyboardPicker: () -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    Panel {
        OutlinedTextField(
            value = text,
            onValueChange = { text = it },
            placeholder = { Text("Tap here, then tap the mic and speak") },
            modifier = Modifier.fillMaxWidth().heightIn(min = 120.dp).testTag("home.try"),
        )
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
            if (!selected) TextButton(onClick = onKeyboardPicker) { Text("Switch keyboard") }
            TextButton(onClick = { text = "" }, enabled = text.isNotEmpty()) { Text("Clear") }
        }
    }
}

@Composable
private fun StatsPanel(all: HistoryStats, week: HistoryStats?) {
    Panel {
        Row(Modifier.fillMaxWidth()) {
            Stat(Modifier.weight(1f), formatCount(all.words), "words")
            Stat(Modifier.weight(1f), formatCount(all.dictations), "dictations")
            Stat(Modifier.weight(1f), minutesLabel(all.spokenMs), "spoken")
        }
        if (week != null && week.dictations > 0) {
            Text(
                "${formatCount(week.words)} words in the last 7 days",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 12.dp),
            )
        }
    }
}

@Composable
private fun Stat(modifier: Modifier, value: String, label: String) {
    Column(modifier) {
        Text(value, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold, maxLines = 1)
        Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
    }
}

@Composable
private fun StoragePanel(usage: StorageUsage, onClean: () -> Unit) {
    val total = usage.total.coerceAtLeast(1).toFloat()
    Panel(Modifier.testTag("home.storage")) {
        Text("${sizeLabel(usage.total.toULong())} used by Hushpen", style = MaterialTheme.typography.titleMedium)
        Row(Modifier.fillMaxWidth().padding(top = 16.dp)) {
            storageParts(usage).forEach { (label, bytes) ->
                Gauge(bytes / total, label, sizeLabel(bytes.toULong()), Modifier.weight(1f), size = 48.dp)
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalArrangement = Arrangement.End) {
            FilledTonalButton(onClick = onClean) { Text("Clean up") }
        }
    }
}

internal fun storageParts(usage: StorageUsage) = listOf(
    "Models" to usage.models,
    "History" to usage.history,
    "Audio" to usage.audio,
    "Cache" to usage.cache,
    "Clipboard" to usage.clipboard,
)

internal fun formatCount(value: Long): String = when {
    value >= 1_000_000 -> String.format("%.1fM", value / 1e6)
    value >= 10_000 -> "${value / 1000}K"
    else -> "%,d".format(value)
}

internal fun minutesLabel(ms: Long): String {
    val minutes = ms / 60_000
    return if (minutes >= 60) "${minutes / 60}h ${minutes % 60}m" else "${minutes}m"
}

@Composable
private fun SpeechModelSetup(shape: Shape, current: Model?, download: DownloadState, status: DownloadStatus, models: ModelsViewModel, beforeDownload: () -> Unit, onOpen: (Screen) -> Unit) {
    val active = current != null && (download.modelId == current.id || status.modelId == current.id)
    val failed = current != null && current.status != ModelStatus.READY && !active && status.failureFor(current.id) != null
    val fraction = if (download.total > 0u) (download.done.toDouble() / download.total.toDouble()).toFloat() else 0f
    GroupItem(
        shape = shape,
        headline = "Speech model",
        supporting = when {
            current == null -> "Loading models"
            active && status.waitingForNetwork -> "${current.name} · Waiting for network"
            active && status.retryInMs > 0 -> "${current.name} · Trying again"
            active && download.verifying -> "${current.name} · Checking"
            active -> "${current.name} · Downloading ${(fraction * 100).toInt()}%"
            current.status == ModelStatus.READY -> "${current.name} · Ready"
            failed -> "${current.name} · Download failed"
            current.status == ModelStatus.NEEDS_VERIFICATION -> "${current.name} · Not checked"
            current.status == ModelStatus.DAMAGED -> "${current.name} · Damaged"
            else -> "${current.name} · Not downloaded"
        },
        supportingColor = if (failed) MaterialTheme.colorScheme.error else androidx.compose.ui.graphics.Color.Unspecified,
        icon = R.drawable.ms_graphic_eq,
        modifier = Modifier.clickable { onOpen(Screen.Models) },
        trailing = {
            when {
                current == null -> Unit
                active -> CircularProgressIndicator(progress = { fraction }, modifier = Modifier.size(28.dp))
                current.status == ModelStatus.READY -> ReadyMark()
                current.status == ModelStatus.NEEDS_VERIFICATION -> FilledTonalButton(onClick = { models.verify(current.id) }) { Text("Verify") }
                else -> FilledTonalButton(onClick = {
                    beforeDownload()
                    models.download(current.id)
                }) { Text(if (failed) "Retry" else "Download") }
            }
        },
    )
}
