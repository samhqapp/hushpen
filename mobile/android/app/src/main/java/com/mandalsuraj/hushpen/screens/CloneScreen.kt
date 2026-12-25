package com.mandalsuraj.hushpen.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.NewVoice
import com.mandalsuraj.hushpen.core.VoiceChoice
import com.mandalsuraj.hushpen.data.spokenLabel
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.ReadyMark

/** Makes a voice from a recording: first what must be downloaded, then the form, then the new voice. */
@Composable
internal fun CloneScreen(model: CloneViewModel, loads: VoiceDownloads, beforeRecording: (start: () -> Unit) -> Unit, onBack: (() -> Unit)?) {
    val cloning by model.cloning.collectAsStateWithLifecycle()
    val state by model.state.collectAsStateWithLifecycle()
    val missing = cloning?.missing
    val made = state.made
    ListScreen("Clone a Voice", onBack) {
        Notices(listOfNotNull(state.notice, made?.warning))
        if (made != null) NewVoiceGroups(made, state.speaking, model, onBack)
        else if (missing != null && missing.isNotEmpty()) ListGroup("Download First", "This is needed to make a voice from a recording. It runs on this ${deviceKind()}.") {
            missing.forEach { voiceModel(it, loads) }
        }
        // Nothing shows until it is known whether a download is missing.
        else if (missing != null) CloneForm(state, model, beforeRecording)
    }
    TokenSheet(loads, missing.orEmpty())
}

@Composable
private fun CloneForm(state: CloneState, model: CloneViewModel, beforeRecording: (start: () -> Unit) -> Unit) {
    val player = remember { NotePlayer() }
    DisposableEffect(state.clip) { onDispose { player.stop() } }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri -> if (uri != null) model.choose(uri.toString()) }
    val recording = state.recording
    if (recording != null) RecordingCard(
        recording, model.level, model.silent, model::stopRecording, model::discard,
        Modifier.padding(horizontal = LocalPageFrame.current.side).padding(bottom = 18.dp), "Recording Your Voice",
    )
    else ListGroup("Recording", "Say one full sentence of 5 to 8 seconds in a quiet room. The recording stops after 10 seconds.") {
        state.clip?.let { clip ->
            row("Your Recording") {
                ListRow("Your Recording", Modifier.testTag("clone.clip"), detail = if (clip.cut) "The first ${spokenLabel(clip.lengthMs)} are used" else spokenLabel(clip.lengthMs)) {
                    GlyphButton(if (player.playing) R.drawable.f7_stop_fill else R.drawable.f7_play_fill, if (player.playing) "Stop" else "Play") { if (player.playing) player.stop() else player.play(clip.file, 0) }
                }
            }
        }
        button(if (state.clip == null) "Record" else "Record Again", enabled = !state.busy, spinner = state.reading) {
            player.stop()
            beforeRecording { model.record() }
        }
        button("Choose an Audio File", enabled = !state.busy) {
            player.stop()
            runCatching { files.launch("audio/*") }
        }
    }
    ListGroup("Words in the Recording", if (state.listening) "The words are being filled in." else "Every word, just as it is spoken.") {
        field("Words in the recording", state.words, model::setWords, "Type the words", lines = 3, showLabel = false, modifier = Modifier.testTag("clone.words"))
    }
    ListGroup("Voice") {
        val none = VoiceChoice("", "")
        menu("Language", state.languages, state.languages.firstOrNull { it.id == state.language } ?: none, VoiceChoice::name) { model.setLanguage(it.id) }
        field("Name", state.name, model::setName, "My voice", modifier = Modifier.testTag("clone.name"))
    }
    ListGroup(footer = "Only clone a voice that you have the right to use. The recording and the voice stay on this ${deviceKind()}.", lone = true) {
        button(
            "Create Voice", enabled = !state.busy && state.todo == null, busy = state.creating,
            detail = if (state.creating) "This takes a few seconds" else state.todo,
        ) {
            player.stop()
            model.create()
        }
    }
}

@Composable
private fun NewVoiceGroups(made: NewVoice, speaking: Boolean, model: CloneViewModel, onBack: (() -> Unit)?) {
    val heard by model.heard.collectAsStateWithLifecycle()
    ListGroup("Voice Created", "Read Aloud uses this voice now. You can rename or delete it on the Read Aloud page.") {
        row(made.voice.name) { ListRow(made.voice.name, detail = made.voice.language) { ReadyMark("Created") } }
        button(if (speaking) "Stop" else "Preview", spinner = speaking && !heard, onClick = model::preview)
    }
    if (onBack != null) ListGroup(lone = true) { button("Done", onClick = onBack) }
}
