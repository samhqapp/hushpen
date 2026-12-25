package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.VoiceChoice
import com.mandalsuraj.hushpen.data.ReadAloudPrefs
import com.mandalsuraj.hushpen.download.DownloadControl
import com.mandalsuraj.hushpen.ui.Advanced
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.ProgressRing
import com.mandalsuraj.hushpen.ui.TouchBox
import com.mandalsuraj.hushpen.ui.readable

@Composable
fun ReadAloudScreen(repository: PhoneRepository, downloads: DownloadControl, beforeDownload: () -> Unit, onBack: (() -> Unit)?) {
    val models by repository.voiceModels.collectAsStateWithLifecycle()
    val prefs by repository.readAloud.collectAsStateWithLifecycle()
    val download by repository.download.collectAsStateWithLifecycle()
    val status by downloads.status.collectAsStateWithLifecycle()
    val heard by repository.voiceHeard.collectAsStateWithLifecycle()
    val work = rememberWork("Read aloud failed.")
    val device = deviceKind()
    var voices by remember { mutableStateOf<List<VoiceChoice>>(emptyList()) }
    var speaking by remember { mutableStateOf(false) }
    var sample by rememberSaveable { mutableStateOf("This is a test of the voice.") }
    val downloaded = models.filter { it.ready }
    val ready = downloaded.any { it.id == prefs.model }
    // Decided once for each visit: the downloads come first only while there is no voice to use.
    val downloadFirst = rememberSaveable(models.isEmpty()) { downloaded.isEmpty() }
    LaunchedEffect(Unit) { work.run { repository.loadVoices() } }
    LaunchedEffect(prefs.model) { work.run { voices = repository.voiceChoices(prefs.model) } }
    DisposableEffect(Unit) { onDispose { repository.stopSpeaking() } }
    fun save(next: ReadAloudPrefs) = work.run { repository.setReadAloud(next) }
    // After a download or a delete, a voice model that is on the phone is in use without another tap.
    LaunchedEffect(models) {
        val next = prefs.among(downloaded.map { it.id })
        if (next != prefs) save(next)
    }
    fun speak() {
        if (speaking) return repository.stopSpeaking()
        speaking = true
        work.run {
            try {
                repository.speak(sample)
            } finally {
                speaking = false
            }
        }
    }

    val voiceModels = @Composable {
        ListGroup("Voice Model", "English voices. They run on this $device.") {
            models.forEach { model ->
                val loading = download.modelId == model.id || status.modelId == model.id
                val queued = model.id in status.queued
                val failure = status.failureFor(model.id)?.takeIf { !model.ready && !loading }
                val part = if (download.modelId == model.id && download.total > 0u && !download.verifying) download.done.toFloat() / download.total.toFloat() else null
                row(model.name) {
                    ListRow(
                        model.name,
                        Modifier.then(if (model.ready && model.id != prefs.model) Modifier.clickable(role = Role.Button) { save(prefs.copy(model = model.id, voice = "")) } else Modifier).testTag("voice.${model.id}"),
                        detail = when {
                            loading && status.waitingForNetwork -> "Waiting for a network connection"
                            loading && status.retryInMs > 0 -> "Connection lost. Trying again"
                            loading && download.verifying -> "Checking the file"
                            part != null -> "Downloading ${sizeLabel(download.done)} of ${sizeLabel(download.total)}"
                            loading -> "Starting the download"
                            queued -> "Queued"
                            failure != null -> "Download failed. ${readable(failure.message)}"
                            else -> sizeLabel(model.bytes)
                        },
                    ) {
                        when {
                            loading || queued -> TouchBox("Cancel download", 32, onClick = downloads::cancel) { ProgressRing(part) }
                            model.ready -> GlyphButton(R.drawable.f7_checkmark_circle_fill, if (model.id == prefs.model) "In use" else "Use ${model.name}", color = if (model.id == prefs.model) LocalIos.current.tint else LocalIos.current.tertiary) { save(prefs.copy(model = model.id, voice = "")) }
                            else -> GlyphButton(R.drawable.f7_arrow_down_circle, "Download ${model.name}") {
                                beforeDownload()
                                downloads.start(model.id)
                            }
                        }
                    }
                }
            }
        }
    }
    val voice = @Composable {
        ListGroup("Try It", if (ready) null else "Download a voice model to hear it.") {
            field("Text to read", sample, { sample = it.take(2000) }, "Type something", lines = 2, showLabel = false, modifier = Modifier.testTag("voice.sample"))
            button(if (speaking) "Stop" else "Speak", enabled = speaking || (ready && sample.isNotBlank()), spinner = speaking && !heard) { speak() }
        }
        ListGroup(footer = if (ready) null else "Each voice model has its own voices. Download one to choose a voice.", lone = true) {
            val choices = listOf(VoiceChoice("", "Default")) + voices
            menu("Voice", choices, choices.firstOrNull { it.id == prefs.voice } ?: choices.first(), VoiceChoice::name, enabled = ready) { save(prefs.copy(voice = it.id)) }
            menu("Speed", ReadAloudPrefs.Speeds, prefs.speed, { "${"%.2f".format(it).trimEnd('0').trimEnd('.', ',')}\u00D7" }) { save(prefs.copy(speed = it)) }
        }
    }

    ListScreen("Read Aloud", onBack) {
        Notices(listOfNotNull(work.notice))
        // Nothing shows until the list is there, so no group changes its place.
        if (models.isNotEmpty()) {
            if (downloadFirst) voiceModels()
            voice()
            if (!downloadFirst) voiceModels()
            if (downloaded.isNotEmpty()) ListGroup(Advanced, collapsed = true) {
                downloaded.forEach { model -> danger("Delete ${model.name}", "Delete ${model.name}?", "This frees ${sizeLabel(model.bytes)}. You can download it again.", "Delete") { work.run { repository.deleteVoice(model.id) } } }
            }
        }
    }
}
