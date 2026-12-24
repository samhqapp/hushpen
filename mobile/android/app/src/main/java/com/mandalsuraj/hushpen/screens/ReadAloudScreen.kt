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
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.ProgressRing
import com.mandalsuraj.hushpen.ui.TouchBox

@Composable
fun ReadAloudScreen(repository: PhoneRepository, onBack: (() -> Unit)?) {
    val models by repository.voiceModels.collectAsStateWithLifecycle()
    val prefs by repository.readAloud.collectAsStateWithLifecycle()
    val download by repository.voiceDownload.collectAsStateWithLifecycle()
    val heard by repository.voiceHeard.collectAsStateWithLifecycle()
    val work = rememberWork("Read aloud failed.")
    val device = deviceKind()
    var voices by remember { mutableStateOf<List<VoiceChoice>>(emptyList()) }
    var speaking by remember { mutableStateOf(false) }
    var sample by rememberSaveable { mutableStateOf("Hushpen reads this aloud on your $device. Nothing you write leaves it.") }
    val current = models.firstOrNull { it.id == prefs.model }
    val ready = current?.ready == true
    LaunchedEffect(Unit) { work.run { repository.loadVoices() } }
    LaunchedEffect(prefs.model) { work.run { voices = repository.voiceChoices(prefs.model) } }
    DisposableEffect(Unit) { onDispose { repository.stopSpeaking() } }
    fun save(next: ReadAloudPrefs) = work.run { repository.setReadAloud(next) }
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

    ListScreen("Read Aloud", onBack) {
        Notices(listOfNotNull(work.notice))
        ListGroup("Voice Model", "Natural English voices that run on this $device.") {
            models.forEach { model ->
                val loading = download.modelId == model.id
                val part = if (download.total > 0u && !download.verifying) download.done.toFloat() / download.total.toFloat() else null
                row(model.name) {
                    ListRow(
                        model.name,
                        Modifier.then(if (model.ready && model.id != prefs.model) Modifier.clickable(role = Role.Button) { save(prefs.copy(model = model.id, voice = "")) } else Modifier).testTag("voice.${model.id}"),
                        detail = when {
                            loading && download.verifying -> "Checking the file"
                            loading && download.total > 0u -> "Downloading ${sizeLabel(download.done)} of ${sizeLabel(download.total)}"
                            else -> sizeLabel(model.bytes)
                        },
                    ) {
                        when {
                            loading -> TouchBox("Cancel download", 32, onClick = repository::cancelVoiceDownload) { ProgressRing(part) }
                            model.ready -> GlyphButton(R.drawable.f7_checkmark_circle_fill, if (model.id == prefs.model) "In use" else "Use ${model.name}", color = if (model.id == prefs.model) LocalIos.current.tint else LocalIos.current.tertiary) { save(prefs.copy(model = model.id, voice = "")) }
                            else -> GlyphButton(R.drawable.f7_arrow_down_circle, "Download ${model.name}", enabled = download.modelId == null) { work.run { repository.downloadVoice(model.id) } }
                        }
                    }
                }
            }
            if (current?.ready == true) danger("Delete Voice Model", "Delete ${current.name}?", "This frees ${sizeLabel(current.bytes)}. You can download it again.", "Delete") { work.run { repository.deleteVoice(current.id) } }
        }
        ListGroup(lone = true) {
            val choices = listOf(VoiceChoice("", "Default")) + voices
            menu("Voice", choices, choices.firstOrNull { it.id == prefs.voice } ?: choices.first(), VoiceChoice::name) { save(prefs.copy(voice = it.id)) }
            menu("Speed", ReadAloudPrefs.Speeds, prefs.speed, { "${"%.2f".format(it).trimEnd('0').trimEnd('.', ',')}\u00D7" }) { save(prefs.copy(speed = it)) }
        }
        ListGroup("Try It", if (ready) null else "Download the voice model to hear it.") {
            field("Text to read", sample, { sample = it.take(2000) }, "Type something", lines = 2, showLabel = false, modifier = Modifier.testTag("voice.sample"))
            button(if (speaking) "Stop" else "Speak", enabled = speaking || (ready && sample.isNotBlank()), spinner = speaking && !heard) { speak() }
        }
    }
}
