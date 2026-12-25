package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.data.StatsRange
import com.mandalsuraj.hushpen.data.StatsSummary
import com.mandalsuraj.hushpen.data.Streak
import com.mandalsuraj.hushpen.data.wordCount
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.notes.Note
import com.mandalsuraj.hushpen.notes.NoteProgress
import com.mandalsuraj.hushpen.ui.BigNumber
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CardHeader
import com.mandalsuraj.hushpen.ui.CardSide
import com.mandalsuraj.hushpen.ui.CopyButton
import com.mandalsuraj.hushpen.ui.GroupGap
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.tap
import java.time.LocalDate

/** The opening page, most used first: recording, the latest dictations, the settings of every day, then notes and this week as rings. Setup shows only while something is missing. */
@Composable
fun HomeScreen(
    onboarding: OnboardingViewModel, home: HomeViewModel, models: ModelsViewModel, notes: NotesViewModel, settings: SettingsViewModel,
    actions: SetupActions, onOpen: (Screen) -> Unit, onTab: (Tab) -> Unit, onEntry: (HistoryItem) -> Unit, onNote: (Note) -> Unit,
) {
    val setup by onboarding.state.collectAsStateWithLifecycle()
    val catalog by models.models.collectAsStateWithLifecycle()
    val selected by models.selectedModel.collectAsStateWithLifecycle()
    val download by models.download.collectAsStateWithLifecycle()
    val status by models.status.collectAsStateWithLifecycle()
    val notice by models.notice.collectAsStateWithLifecycle()
    val activity by home.activity.collectAsStateWithLifecycle()
    val recent by home.recent.collectAsStateWithLifecycle()
    val storage by home.storage.collectAsStateWithLifecycle()
    val loaded by home.loaded.collectAsStateWithLifecycle()
    val typingSpeed = settings.historyPrefs.collectAsStateWithLifecycle().value.typingSpeed
    val shelf by notes.state.collectAsStateWithLifecycle()
    val labels by notes.labels.collectAsStateWithLifecycle()
    val recording by notes.recording.collectAsStateWithLifecycle()
    val progress by notes.progress.collectAsStateWithLifecycle()
    val speech = catalog.filter { it.kind == ModelKind.SPEECH }
    val model = speech.firstOrNull { it.id == selected } ?: speech.firstOrNull { it.recommended }
    val missing = !setup.keyboardEnabled || !setup.keyboardSelected || !setup.microphoneGranted || model != null && model.status != ModelStatus.READY
    val context = LocalContext.current
    val frame = LocalPageFrame.current

    val latest: @Composable () -> Unit = { recent?.let { Recent(it, onEntry) { onTab(Tab.History) } } }
    val quick: @Composable () -> Unit = {
        PartTitle("Quick Settings")
        QuickSettings(settings, onOpen)
    }
    val kept: @Composable () -> Unit = { if (shelf.loaded) LatestNotes(shelf.notes.take(HomeViewModel.NOTES), shelf.found.size, progress, onNote) { onTab(Tab.Notes) } }
    val rest: @Composable () -> Unit = {
        TryIt(setup.keyboardSelected, actions.pickKeyboard)
        storage?.takeIf { HomeViewModel.showsStorage(it) }?.let { usage ->
            Card(Modifier.testTag("home.storage"), { onOpen(Screen.Storage) }) {
                CardHeader(R.drawable.f7_tray, "Storage", trailing = "Clean Up")
                Text("${sizeLabel(usage.total.toULong())} used by Hushpen", Modifier.padding(top = 6.dp))
            }
        }
    }

    ListScreen("Home", above = dateLabel(context, System.currentTimeMillis()).uppercase()) {
        // The groups lie between the cards with the cards' gaps.
        if (loaded && (catalog.isNotEmpty() || notice != null)) CompositionLocalProvider(LocalPageFrame provides frame.copy(side = 0.dp, inset = 16.dp, after = 0.dp)) {
            BoxWithConstraints(Modifier.padding(start = CardSide, end = CardSide, bottom = GroupGap)) {
                // An upright tablet has one column, as our iPad app. A sideways one has two, and the numbers in one row under them.
                val wide = maxWidth > 900.dp
                val numbers: @Composable () -> Unit = { activity?.let { Numbers(it, typingSpeed, wide) { onTab(Tab.Stats) } } }
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Notices(listOfNotNull(notice))
                    if (missing) SetupCard(setup, model, download, status, actions) { onOpen(Screen.Models) }
                    val now = recording
                    if (now != null) RecordingCard(now, notes.level, notes.silent, { notes.stop() }, { notes.discard() })
                    else RecordCards(labels) { kind -> actions.beforeRecording { notes.record(kind) } }
                    if (wide) {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Column(Modifier.weight(1f), Arrangement.spacedBy(12.dp)) { latest(); kept() }
                            Column(Modifier.weight(1f), Arrangement.spacedBy(12.dp)) { quick(); rest() }
                        }
                        numbers()
                    } else {
                        latest()
                        quick()
                        kept()
                        numbers()
                        rest()
                    }
                }
            }
        }
    }
}

/** What is still missing before dictation works: the keyboard, the microphone, a speech model. */
@Composable
private fun SetupCard(setup: OnboardingState, model: Model?, download: DownloadState, status: DownloadStatus, actions: SetupActions, onModels: () -> Unit) = Card(Modifier.testTag("home.setup")) {
    Text("Finish Setup", style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(bottom = 4.dp).semantics { heading() })
    if (!setup.keyboardEnabled) SetupRow("Keyboard", R.drawable.f7_keyboard, "Turn On", actions.turnOnKeyboard)
    else if (!setup.keyboardSelected) SetupRow("Keyboard", R.drawable.f7_keyboard, "Switch to Hushpen", actions.pickKeyboard)
    if (!setup.microphoneGranted) SetupRow("Microphone", R.drawable.f7_mic, "Allow", actions.allowMicrophone)
    if (model?.status != ModelStatus.READY) SetupRow("Speech model", R.drawable.f7_waveform, modelState(model, download, status), onModels)
}

internal fun modelState(model: Model?, download: DownloadState, status: DownloadStatus): String = when {
    model == null -> "Loading"
    download.modelId == model.id && download.verifying -> "Checking"
    download.modelId == model.id && download.total > 0u -> "Downloading ${(download.done.toDouble() / download.total.toDouble() * 100).toInt()}%"
    status.modelId == model.id -> if (status.waitingForNetwork) "Waiting for Network" else "Starting"
    status.failureFor(model.id) != null -> "Try Again"
    model.status == ModelStatus.NEEDS_VERIFICATION -> "Not Verified"
    model.status == ModelStatus.DAMAGED -> "Damaged"
    else -> "Download"
}

@Composable
private fun SetupRow(title: String, icon: Int, action: String, onClick: () -> Unit) {
    val ios = LocalIos.current
    Row(Modifier.fillMaxWidth().tap(onClick = onClick).heightIn(min = 44.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Icon(painterResource(icon), contentDescription = null, tint = ios.tint, modifier = Modifier.size(24.dp))
        Text(title, maxLines = 1, modifier = Modifier.weight(1f))
        Text(action, color = ios.tint, maxLines = 1)
    }
}

/** The three rings of this week as in Stats, and the days in a row. They share a row on a [wide] page. */
@Composable
private fun Numbers(activity: List<Activity>, typingSpeed: Int, wide: Boolean, onStats: () -> Unit) {
    val today = LocalDate.now()
    val week = remember(activity, typingSpeed, today) { StatsSummary(activity, StatsRange.Week, typingSpeed = typingSpeed) }
    val streak = remember(activity, today) { Streak(activity) }
    if (wide) Row(Modifier.fillMaxWidth().height(IntrinsicSize.Max), Arrangement.spacedBy(12.dp)) {
        Rings(week, Modifier.weight(1f).fillMaxHeight().testTag("home.rings"), onStats)
        StreakCard(streak, Modifier.weight(1f).fillMaxHeight())
    } else {
        Rings(week, Modifier.testTag("home.rings"), onStats)
        StreakCard(streak, Modifier)
    }
}

@Composable
private fun StreakCard(streak: Streak, modifier: Modifier) = Card(modifier) {
    val context = LocalContext.current
    CardHeader(R.drawable.f7_flame, "Days in a Row")
    BigNumber("${streak.days}", if (streak.days == 1) "day" else "days", Modifier.padding(top = 6.dp))
    Text(streak.since?.let { "since ${shortDateLabel(context, it)}" } ?: "No days in a row yet", style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 2.dp))
}

/** The newest notes, and how many more were found among the dictations. */
@Composable
private fun LatestNotes(notes: List<Note>, found: Int, progress: NoteProgress?, onNote: (Note) -> Unit, onAll: () -> Unit) {
    // Without notes there is nothing to list: the record buttons are at the top of the page.
    if (notes.isEmpty() && found == 0) return
    PartTitle("Notes", "See All", onAll)
    if (found > 0) Card(Modifier.testTag("home.notes"), onAll) {
        CardHeader(R.drawable.f7_lightbulb, "Dictations That Look Like Notes", trailing = "Review")
        Text(
            if (found == 1) "1 dictation looks like a note." else "$found dictations look like notes.",
            style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 6.dp),
        )
    }
    notes.forEach { note -> NoteCard(note, progress?.takeIf { it.id == note.id }, open = false, inList = false) { onNote(note) } }
}

@Composable
private fun PartTitle(text: String, action: String? = null, onAction: () -> Unit = { }) {
    Row(Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = 10.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Text(text, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
        if (action != null) Text(action, color = LocalIos.current.tint, modifier = Modifier.tap(onClick = onAction))
    }
}

@Composable
private fun Recent(entries: List<HistoryItem>, onEntry: (HistoryItem) -> Unit, onAll: () -> Unit) {
    val ios = LocalIos.current
    val context = LocalContext.current
    PartTitle("Recent", "See All".takeIf { entries.isNotEmpty() }, onAll)
    if (entries.isEmpty()) Card {
        Text("Dictations you make with the Hushpen keyboard appear here. They stay on this ${deviceKind()}.", style = MaterialTheme.typography.bodyMedium, color = ios.secondary)
    }
    entries.forEach { entry ->
        Column(Modifier.fillMaxWidth().clip(EntryShape).background(ios.item).clickable(role = Role.Button) { onEntry(entry) }.padding(horizontal = 16.dp, vertical = 14.dp)) {
            Row(Modifier.fillMaxWidth().padding(bottom = 4.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                Text(timeLabel(context, entry.createdMs), style = MaterialTheme.typography.bodyMedium, color = ios.secondary, modifier = Modifier.weight(1f))
                Text(wordCount(entry.words), style = MaterialTheme.typography.bodyMedium, color = ios.secondary)
                CopyButton { copy(context, entry.text) }
            }
            Text(entry.text, maxLines = 3, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** A field to try the keyboard in, right after setup or at any time. */
@Composable
private fun TryIt(selected: Boolean, onPicker: () -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    PartTitle("Try It")
    ListGroup {
        field("Try it", text, { text = it }, "Tap here, then tap the mic and speak", lines = 3, showLabel = false, modifier = Modifier.testTag("home.try"))
        if (!selected) button("Switch Keyboard", onClick = onPicker)
        if (text.isNotEmpty()) button("Clear") { text = "" }
    }
}
