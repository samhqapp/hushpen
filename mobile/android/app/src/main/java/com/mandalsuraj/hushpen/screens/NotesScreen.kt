package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.SpeakerModel
import com.mandalsuraj.hushpen.data.spokenLabel
import com.mandalsuraj.hushpen.ime.Silence
import com.mandalsuraj.hushpen.notes.FoundKind
import com.mandalsuraj.hushpen.notes.FoundNote
import com.mandalsuraj.hushpen.notes.Note
import com.mandalsuraj.hushpen.notes.NoteKind
import com.mandalsuraj.hushpen.notes.NoteProgress
import com.mandalsuraj.hushpen.notes.NoteState
import com.mandalsuraj.hushpen.notes.Recording
import com.mandalsuraj.hushpen.ui.Anchor
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CardHeader
import com.mandalsuraj.hushpen.ui.CardSide
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.IosConfirm
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.LazyListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.MainButton
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.Search
import com.mandalsuraj.hushpen.ui.anchor
import com.mandalsuraj.hushpen.ui.noResults
import com.mandalsuraj.hushpen.ui.tap
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.StateFlow

/** So many found notes show before "Show All". With more, a new recording would land under the screen's edge. */
private const val FOUND_AT_FIRST = 1

/** Records a voice note or a meeting, offers the notes found among the dictations, and lists all that were kept. */
@Composable
fun NotesScreen(model: NotesViewModel, models: ModelsViewModel, open: String?, actions: SetupActions, onOpen: (Note) -> Unit) {
    val labels by model.labels.collectAsStateWithLifecycle()
    val state by model.state.collectAsStateWithLifecycle()
    val recording by model.recording.collectAsStateWithLifecycle()
    val progress by model.progress.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    var allFound by rememberSaveable { mutableStateOf(false) }
    // Decided once for each visit, so nothing moves up when the download ends.
    val offerLabels = rememberSaveable(labels.bytes > 0) { labels.missing }
    val searching = state.query.isNotBlank()
    val side = Modifier.padding(horizontal = CardSide)

    LazyListScreen(
        "Notes",
        search = Search(state.query, stays = false, onQuery = model::search),
        empty = if (searching && state.notes.isEmpty()) noResults(state.query) else null,
    ) {
        notice?.let { item(key = "notice") { Notices(listOf(it)) } }
        if (!searching) item(key = "record") {
            val now = recording
            if (now != null) RecordingCard(now, model.level, model.silent, { model.stop() }, { model.discard() }, side, onPause = { model.togglePause() })
            else RecordCards(labels, side) { kind -> actions.beforeRecording { model.record(kind) } }
        }
        if (offerLabels && !searching) item(key = "labels") { Box(Modifier.padding(top = 12.dp)) { GetLabels(labels, models, explained = false, actions.beforeDownload) } }
        if (state.found.isNotEmpty()) {
            item(key = "found") { NotesTitle("Dictations That Look Like Notes", if (state.found.size <= FOUND_AT_FIRST) null else if (allFound) "Show Less" else "Show All") { allFound = !allFound } }
            val shown = if (allFound) state.found else state.found.take(FOUND_AT_FIRST)
            items(shown.size, key = { "found:${shown[it].id}" }) { index ->
                val found = shown[index]
                FoundCard(found, Modifier.animateItem(), { model.keep(found) }) { model.putAway(found) }
            }
        }
        val none = state.notes.isEmpty()
        if (state.loaded && !searching && !(none && recording != null)) item(key = "yours") { NotesTitle("Your Notes") }
        if (state.loaded && !searching && none && recording == null) item(key = "none") {
            Card(side.testTag("notes.none")) {
                Text("Record a voice note or a meeting. Hushpen transcribes it.", style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary)
            }
        }
        items(state.notes.size, key = { state.notes[it].id }) { index ->
            val note = state.notes[index]
            NoteCard(note, progress?.takeIf { it.id == note.id }, note.id == open, Modifier.animateItem()) { onOpen(note) }
        }
    }
}

@Composable
private fun NotesTitle(text: String, action: String? = null, onAction: () -> Unit = { }) {
    Row(Modifier.fillMaxWidth().padding(start = CardSide + 4.dp, end = CardSide + 4.dp, top = 22.dp, bottom = 10.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Text(text, style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f).semantics { heading() })
        if (action != null) Text(action, color = LocalIos.current.tint, maxLines = 1, modifier = Modifier.padding(start = 12.dp).tap(onClick = onAction))
    }
}

/** The two buttons that start a recording, on this page and on Home. */
@Composable
internal fun RecordCards(labels: SpeakerModel, modifier: Modifier = Modifier, onRecord: (NoteKind) -> Unit) = Row(modifier.fillMaxWidth().height(IntrinsicSize.Max), Arrangement.spacedBy(12.dp)) {
    RecordCard(R.drawable.f7_mic_fill, "Voice Note", "Record yourself", "notes.voice") { onRecord(NoteKind.Voice) }
    RecordCard(R.drawable.f7_person_2_fill, "Meeting", if (labels.missing) "Without speaker labels" else "Labels each speaker", "notes.meeting") { onRecord(NoteKind.Meeting) }
}

@Composable
private fun RowScope.RecordCard(icon: Int, title: String, text: String, tag: String, onClick: () -> Unit) = Card(Modifier.weight(1f).fillMaxHeight().testTag(tag), onClick) {
    val ios = LocalIos.current
    Box(Modifier.size(40.dp).background(ios.tint, CircleShape), Alignment.Center) { Icon(painterResource(icon), contentDescription = null, tint = Color.White, modifier = Modifier.size(24.dp)) }
    Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 12.dp))
    Text(text, style = MaterialTheme.typography.bodySmall, color = ios.secondary, modifier = Modifier.padding(top = 2.dp))
}

/** The recording in work: how long it is, how loud it is right now, and the ways to end it. */
@Composable
internal fun RecordingCard(
    recording: Recording, level: StateFlow<Float>, silent: StateFlow<Boolean>, onStop: () -> Unit, onDiscard: () -> Unit, modifier: Modifier = Modifier,
    title: String = when (recording.kind) {
        NoteKind.Meeting -> if (recording.paused) "Meeting Paused" else "Recording Meeting"
        else -> if (recording.paused) "Voice Note Paused" else "Recording Voice Note"
    },
    /** Pauses, and goes on after a pause. Null where a recording has no pause. */
    onPause: (() -> Unit)? = null,
) = Card(modifier.testTag("notes.recording")) {
    val ios = LocalIos.current
    val anchor = remember { Anchor() }
    var asking by remember { mutableStateOf(false) }
    val nothing by silent.collectAsStateWithLifecycle()
    val seconds by produceState(0L, recording) {
        while (true) {
            value = recording.lengthMs(System.currentTimeMillis()) / 1000
            delay(250)
        }
    }
    CardHeader(R.drawable.f7_mic_fill, title)
    Row(Modifier.fillMaxWidth().padding(top = 10.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
        Text(clock(seconds), style = MaterialTheme.typography.displaySmall.copy(fontFeatureSettings = "tnum"), maxLines = 1, modifier = Modifier.testTag("notes.clock"))
        if (nothing) Text(Silence.NOTICE, style = MaterialTheme.typography.bodySmall, color = ios.orange, modifier = Modifier.weight(1f))
        else LevelBars(level, Modifier.weight(1f).height(40.dp))
    }
    Row(Modifier.fillMaxWidth().padding(top = 16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        GlassButton(R.drawable.f7_trash, "Discard Recording", Modifier.anchor(anchor), tint = ios.red, size = 50.dp, iconSize = 22.dp) { asking = true }
        if (onPause != null) GlassButton(
            if (recording.paused) R.drawable.f7_mic_fill else R.drawable.f7_pause_fill, if (recording.paused) "Resume Recording" else "Pause Recording",
            Modifier.testTag("notes.pause"), size = 50.dp, iconSize = 22.dp, onClick = onPause,
        )
        MainButton("Stop", Modifier.weight(1f).height(50.dp).testTag("notes.stop"), R.drawable.f7_stop_fill, ios.red, onClick = onStop)
    }
    IosConfirm(asking, anchor, "Discard this recording?", "This cannot be undone.", "Discard", onDiscard) { asking = false }
}

/** "4:05", and "1:02:09" from an hour on. */
internal fun clock(seconds: Long): String = if (seconds < 3600) "%d:%02d".format(seconds / 60, seconds % 60) else "%d:%02d:%02d".format(seconds / 3600, seconds / 60 % 60, seconds % 60)

/** The last few seconds of sound as bars that wander to the left. A new level only draws again. */
@Composable
private fun LevelBars(level: StateFlow<Float>, modifier: Modifier) {
    val color = LocalIos.current.red
    val levels = remember { FloatArray(LEVELS) }
    var newest by remember { mutableIntStateOf(0) }
    LaunchedEffect(level) {
        while (true) {
            levels[(newest + 1) % LEVELS] = level.value
            newest = (newest + 1) % LEVELS
            delay(60)
        }
    }
    Canvas(modifier.clearAndSetSemantics { }) {
        val bar = 3.dp.toPx()
        val pitch = bar + 3.dp.toPx()
        val count = (size.width / pitch).toInt().coerceAtMost(LEVELS)
        repeat(count) { back ->
            val value = levels[(newest - back + LEVELS) % LEVELS]
            val tall = (size.height * value).coerceAtLeast(bar)
            drawRoundRect(color, Offset(size.width - (back + 1) * pitch, (size.height - tall) / 2), Size(bar, tall), CornerRadius(bar / 2), alpha = 1f - .7f * back / count)
        }
    }
}

private const val LEVELS = 120

private fun iconOf(kind: FoundKind) = when (kind) {
    FoundKind.Reminder -> R.drawable.f7_bell
    FoundKind.Idea -> R.drawable.f7_lightbulb
    FoundKind.List -> R.drawable.f7_square_list
    FoundKind.Meeting -> R.drawable.f7_person_2
    FoundKind.Note -> R.drawable.f7_doc_text
}

@Composable
private fun FoundCard(found: FoundNote, modifier: Modifier, onKeep: () -> Unit, onPutAway: () -> Unit) {
    val ios = LocalIos.current
    val context = LocalContext.current
    Card(modifier.padding(start = CardSide, end = CardSide, bottom = 8.dp).testTag("found.${found.id}")) {
        CardHeader(iconOf(found.kind), found.kind.label)
        Text(found.title, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
        Text(dayLabel(context, found.createdMs), style = MaterialTheme.typography.bodySmall, color = ios.secondary, modifier = Modifier.padding(top = 2.dp))
        // As high as the words need. The room for the finger reaches into the space around them.
        Row(Modifier.fillMaxWidth().padding(top = 12.dp).height(28.dp).wrapContentHeight(unbounded = true), Arrangement.spacedBy(24.dp)) {
            CardWord("Keep", ios.tint, FontWeight.SemiBold, onKeep)
            CardWord("Dismiss", ios.secondary, FontWeight.Normal, onPutAway)
        }
    }
}

@Composable
private fun CardWord(text: String, color: Color, weight: FontWeight, onClick: () -> Unit) = Row(Modifier.tap(onClick = onClick).heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
    Text(text, color = color, fontWeight = weight, maxLines = 1)
}

/** One note: its title, the start of its text, and what it is. Beside a page the open one is marked, as in the history. */
@Composable
internal fun NoteCard(note: Note, progress: NoteProgress?, open: Boolean, modifier: Modifier = Modifier, inList: Boolean = true, onClick: () -> Unit) {
    val ios = LocalIos.current
    val context = LocalContext.current
    val frame = LocalPageFrame.current
    Column(
        modifier
            .then(if (inList) Modifier.padding(start = CardSide, end = CardSide, bottom = 8.dp) else Modifier)
            .fillMaxWidth()
            .clip(EntryShape)
            .background(if (!frame.list) ios.item else if (open) ios.sideChosen else Color.Transparent)
            .clickable(role = Role.Button, onClick = onClick)
            .testTag("note.${note.id}")
            .padding(horizontal = 16.dp, vertical = 14.dp),
    ) {
        Text(note.shownTitle(), fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
        val state = note.stateLabel(progress)
        if (state != null) Row(Modifier.padding(top = 4.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            if (note.state == NoteState.Waiting) IosSpinner(ios.secondary, Modifier.size(16.dp))
            Text(state, style = MaterialTheme.typography.bodyMedium, color = if (note.state == NoteState.Failed) ios.orange else ios.secondary)
        } else {
            Text(note.preview(), style = MaterialTheme.typography.bodyMedium, color = ios.secondary, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
        }
        Row(Modifier.fillMaxWidth().padding(top = 12.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Icon(painterResource(note.icon()), contentDescription = null, tint = ios.secondary, modifier = Modifier.size(16.dp))
            Text(note.facts(dayLabel(context, note.createdMs)), style = MaterialTheme.typography.bodySmall, color = ios.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

internal fun Note.icon() = when (kind) {
    NoteKind.Voice -> R.drawable.f7_mic
    NoteKind.Meeting -> R.drawable.f7_person_2
    NoteKind.Found -> R.drawable.f7_doc_text
}

internal fun Note.shownTitle() = title.ifBlank { if (kind == NoteKind.Meeting) "Meeting" else "Voice Note" }

/** The text without the words that already are the title. */
private fun Note.preview(): String = plain().replace('\n', ' ').let { all -> all.removePrefix(title.trimEnd('\u2026')).trimStart(' ', '.', ',').ifBlank { all } }

private fun Note.facts(day: String) = listOfNotNull(day, durationMs.takeIf { it > 0 }?.let(::spokenLabel), "${speakers.size} speakers".takeIf { labeled }).joinToString(" \u00B7 ")

/** What is going on with a note that has no text yet, or null. */
internal fun Note.stateLabel(progress: NoteProgress?): String? = when (state) {
    NoteState.Done -> null
    NoteState.Recording -> "Recording"
    NoteState.Waiting -> if (progress == null) "Waiting" else {
        val percent = (progress.part * 100).toInt().takeIf { it > 0 }?.let { " $it%" }.orEmpty()
        if (progress.labeling) "Labeling speakers$percent" else "Transcribing$percent"
    }
    NoteState.Failed -> if (text.isBlank()) "Not transcribed" else null
}
