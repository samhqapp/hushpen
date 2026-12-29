package com.mandalsuraj.hushpen.screens

import android.media.MediaPlayer
import android.util.Log
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.NO_SPEECH_MODEL
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.SPEAKER_LABELS
import com.mandalsuraj.hushpen.SpeakerModel
import com.mandalsuraj.hushpen.data.spokenLabel
import com.mandalsuraj.hushpen.notes.Note
import com.mandalsuraj.hushpen.notes.NoteEdit
import com.mandalsuraj.hushpen.notes.NoteKind
import com.mandalsuraj.hushpen.notes.NoteLine
import com.mandalsuraj.hushpen.notes.NoteState
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.Empty
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.IosColors
import com.mandalsuraj.hushpen.ui.IosSheet
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.LazyListScreen
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.WithActions
import com.mandalsuraj.hushpen.ui.firstFocus
import com.mandalsuraj.hushpen.ui.readable
import com.mandalsuraj.hushpen.ui.tap
import java.io.File
import java.io.IOException
import kotlinx.coroutines.delay

/** One note: what was said, by whom in a meeting, and the recording it comes from. */
@Composable
fun NoteScreen(model: NotesViewModel, models: ModelsViewModel, id: String, actions: SetupActions, onModels: () -> Unit, onBack: (() -> Unit)?, onDeleted: () -> Unit) {
    val all by model.all.collectAsStateWithLifecycle()
    val note = all?.firstOrNull { it.id == id }
    if (note == null) {
        LazyListScreen("Note", onBack, empty = if (all != null) Empty(R.drawable.f7_doc_text, "No Note", "It is no longer on this ${deviceKind()}.") else null) { }
        return
    }
    val progress by model.progress.collectAsStateWithLifecycle()
    val labels by model.labels.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    val sound by produceState<File?>(null, id, note.state) { value = model.audio(id) }
    val player = remember(id) { NotePlayer() }
    var naming by rememberSaveable(id) { mutableStateOf<Int?>(null) }
    var titling by rememberSaveable(id) { mutableStateOf(false) }
    val written = note.text.isNotBlank()
    DisposableEffect(player) { onDispose { player.stop() } }
    LaunchedEffect(player, player.playing) {
        while (player.playing) {
            player.follow()
            delay(200)
        }
    }

    WithActions(true, {
        TextActions(written, note::plain, "Delete this note?", "Its recording is deleted too.", deletable = true) {
            player.stop()
            model.delete(id)
            onDeleted()
        }
    }) {
        LazyListScreen(
            if (note.kind == NoteKind.Meeting) "Meeting" else if (note.kind == NoteKind.Voice) "Voice Note" else "Note", onBack,
            actions = {
                sound?.let { file -> GlassButton(if (player.playing) R.drawable.f7_stop_fill else R.drawable.f7_play_fill, if (player.playing) "Stop Playing" else "Play Recording") { if (player.playing) player.stop() else player.play(file, 0) } }
                if (note.state == NoteState.Done) GlassButton(R.drawable.f7_pencil, "Edit Note") { titling = true }
            },
        ) {
            val side = Modifier.padding(horizontal = 16.dp)
            notice?.let { item(key = "notice") { Notices(listOf(it)) } }
            item(key = "head") { NoteHead(note, side) }
            note.stateLabel(progress?.takeIf { it.id == id })?.takeIf { note.state == NoteState.Waiting }?.let { text ->
                item(key = "work") {
                    Card(side.padding(bottom = 12.dp).testTag("note.work")) {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                            IosSpinner(LocalIos.current.secondary)
                            Text(text)
                        }
                    }
                }
            }
            if (note.state == NoteState.Failed) item(key = "failed") {
                val noModel = note.problem == NO_SPEECH_MODEL
                Notices(listOf(if (noModel) "This recording needs a speech model. Download one, then tap Try Again." else note.problem ?: "This recording could not be transcribed."))
                ListGroup {
                    if (noModel) link("Download a Speech Model", icon = R.drawable.f7_arrow_down_circle, onClick = onModels)
                    if (sound != null) button("Try Again") { model.again(id) }
                }
            }
            if (note.state == NoteState.Done) note.problem?.let { item(key = "problem") { Notices(listOf(it)) } }
            if (note.labeled) items(note.lines.size, key = { "line:$it" }) { index ->
                val line = note.lines[index]
                SpokenLine(note, line, index == 0 || note.lines[index - 1].speaker != line.speaker, player.playing && player.atMs in line.startMs until line.endMs, side, { naming = line.speaker }) {
                    sound?.let { player.play(it, line.startMs) }
                }
            } else if (written) item(key = "text") {
                Card(side) { SelectionContainer(Modifier.padding(vertical = 4.dp)) { Text(note.text, fontSize = 20.sp, lineHeight = 26.sp, modifier = Modifier.testTag("note.text")) } }
            }
            if (note.kind == NoteKind.Meeting && note.lines.isEmpty() && sound != null && note.state == NoteState.Done) item(key = "speakers") {
                Column(Modifier.padding(top = 28.dp)) {
                    if (labels.ready) ListGroup(footer = "Hushpen transcribes the meeting again and labels each speaker.") { button("Label Speakers") { model.again(id) } }
                    else GetLabels(labels, models, explained = true, actions.beforeDownload)
                }
            }
        }
    }

    if (titling) {
        // Sync can replace note while the sheet is open. Restore the baseline with the draft.
        val originalTitle = rememberSaveable(id) { note.title }
        val originalBody = rememberSaveable(id) { note.text }
        var title by rememberSaveable(id) { mutableStateOf(originalTitle) }
        var body by rememberSaveable(id) { mutableStateOf(originalBody) }
        val edit = NoteEdit.changes(originalTitle, originalBody, title, body)
        val empty = (edit ?: NoteEdit()).wouldBeEmpty(note)
        IosSheet("Edit Note", { titling = false }, {
            if (edit != null) model.edit(id, edit)
        }, canFinish = !empty) {
            val first = Modifier.firstFocus()
            ListGroup(footer = if (empty) NoteEdit.EMPTY else null) {
                field("Title", title, { title = it }, "Title", showLabel = false, modifier = first.testTag("note.editTitle"))
                field("Text", body, { body = it }, "Text", lines = 8, showLabel = false, modifier = Modifier.testTag("note.editBody"))
            }
        }
    }
    naming?.let { speaker ->
        var name by rememberSaveable(id, speaker) { mutableStateOf(note.names[speaker].orEmpty()) }
        IosSheet("Speaker ${speaker + 1}", { naming = null }, { model.name(id, speaker, name) }) {
            val first = Modifier.firstFocus()
            ListGroup(footer = "The name shows on every line of this speaker, and in what you copy and share.") {
                field("Name", name, { name = it }, "Speaker ${speaker + 1}", showLabel = false, modifier = first.testTag("note.name"))
            }
        }
    }
}

@Composable
private fun NoteHead(note: Note, modifier: Modifier) {
    val context = LocalContext.current
    Column(modifier.padding(start = 4.dp, end = 4.dp, bottom = 16.dp)) {
        Text(note.shownTitle(), style = MaterialTheme.typography.titleLarge, modifier = Modifier.testTag("note.title").semantics { heading() })
        val facts = listOfNotNull(dateLabel(context, note.createdMs), timeLabel(context, note.createdMs), note.durationMs.takeIf { it > 0 }?.let(::spokenLabel))
        Text(facts.joinToString(" \u00B7 "), style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary, modifier = Modifier.padding(top = 4.dp))
    }
}

/** The colors of the speakers, in the order in which they first speak. */
internal fun speakerColor(ios: IosColors, speaker: Int): Color = listOf(ios.tint, ios.green, ios.orange, ios.red)[speaker % 4]

/** What one person said. The name stands over their first line and opens a sheet to change it. A tap on the words plays them. */
@Composable
private fun SpokenLine(note: Note, line: NoteLine, named: Boolean, playing: Boolean, modifier: Modifier, onName: () -> Unit, onPlay: () -> Unit) {
    val ios = LocalIos.current
    Column(modifier.fillMaxWidth().padding(horizontal = 4.dp).testTag("note.line")) {
        if (named) Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).padding(top = 8.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
            Text(note.nameOf(line.speaker), color = speakerColor(ios, line.speaker), fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.weight(1f, fill = false).tap(onClick = onName))
            Text(clock(line.startMs / 1000), style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"), color = ios.secondary, maxLines = 1, modifier = Modifier.padding(start = 12.dp))
        }
        Text(line.text, color = if (playing) ios.tint else ios.label, modifier = Modifier.fillMaxWidth().clickable(interactionSource = null, indication = null, onClickLabel = "Play", role = Role.Button, onClick = onPlay).padding(bottom = 8.dp))
    }
}

/** Offers the model that labels the speakers. The row stays when the download ends, and then says so. */
@Composable
internal fun GetLabels(labels: SpeakerModel, models: ModelsViewModel, explained: Boolean, beforeDownload: () -> Unit) {
    val download by models.download.collectAsStateWithLifecycle()
    val status by models.status.collectAsStateWithLifecycle()
    val mine = download.modelId == SPEAKER_LABELS
    val busy = mine || status.modelId == SPEAKER_LABELS || SPEAKER_LABELS in status.queued
    val size = sizeLabel(labels.bytes.toULong())
    val failure = status.failureFor(SPEAKER_LABELS)?.let { "Download failed. ${readable(it.message)}" }
    ListGroup(footer = failure ?: DOWNLOAD_NOTE.takeIf { busy } ?: "This model labels up to 8 speakers in a meeting. It runs on this ${deviceKind()}.".takeIf { explained }) {
        button("Download Speaker Labels", enabled = !labels.ready, busy = busy, detail = if (labels.ready) "Downloaded" else if (mine && download.done > 0u) "${sizeLabel(download.done)} of $size" else size) {
            beforeDownload()
            models.download(SPEAKER_LABELS)
        }
    }
}

/** Plays a recording from any place in it. */
@Stable
internal class NotePlayer {
    var playing by mutableStateOf(false)
        private set
    var atMs by mutableLongStateOf(0L)
        private set
    private var player: MediaPlayer? = null

    fun play(file: File, fromMs: Long) {
        stop()
        val next = MediaPlayer()
        try {
            next.setDataSource(file.path)
            next.prepare()
            next.seekTo(fromMs, MediaPlayer.SEEK_CLOSEST)
            next.setOnCompletionListener { stop() }
            next.start()
            player = next
            atMs = fromMs
            playing = true
        } catch (problem: IOException) {
            Log.w("Hushpen", "The recording could not be played.", problem)
            next.release()
        } catch (problem: IllegalStateException) {
            Log.w("Hushpen", "The recording could not be played.", problem)
            next.release()
        }
    }

    fun follow() { player?.let { atMs = it.currentPosition.toLong() } }

    fun stop() {
        player?.release()
        player = null
        playing = false
    }
}
