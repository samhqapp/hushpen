package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.VoiceChoice
import com.mandalsuraj.hushpen.data.ReadAloudPrefs
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.ReadyMark
import com.mandalsuraj.hushpen.ui.SectionHeader
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
fun ReadAloudScreen(repository: PhoneRepository, onBack: () -> Unit) {
    val models by repository.voiceModels.collectAsStateWithLifecycle()
    val prefs by repository.readAloud.collectAsStateWithLifecycle()
    val download by repository.voiceDownload.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var notice by remember { mutableStateOf<String?>(null) }
    var voices by remember { mutableStateOf<List<VoiceChoice>>(emptyList()) }
    var speaking by remember { mutableStateOf(false) }
    var sample by rememberSaveable { mutableStateOf("Hushpen reads this aloud on your phone. Nothing you write leaves it.") }
    fun run(work: suspend () -> Unit) = scope.launch {
        notice = try {
            work()
            null
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            problem.message ?: "Read aloud failed."
        }
    }
    LaunchedEffect(Unit) { run { repository.loadVoices() } }
    LaunchedEffect(prefs.model) { run { voices = repository.voiceChoices(prefs.model) } }
    DisposableEffect(Unit) { onDispose { repository.stopSpeaking() } }
    val ready = models.any { it.id == prefs.model && it.ready }

    ListScreen(title = "Read aloud", onBack = onBack) {
        Notices(listOfNotNull(notice))
        ListGroup {
            models.forEach { model ->
                row { shape ->
                    val loading = download.modelId == model.id
                    GroupItem(
                        shape = shape,
                        headline = model.name,
                        supporting = listOf(sizeLabel(model.bytes), model.description).filter { it.isNotBlank() }.joinToString("\n"),
                        leading = { RadioButton(selected = prefs.model == model.id, onClick = null) },
                        modifier = Modifier.clickable { run { repository.setReadAloud(prefs.copy(model = model.id, voice = "")) } }.testTag("voice.${model.id}"),
                        below = if (loading) {
                            {
                                val fraction = if (download.total > 0u) download.done.toFloat() / download.total.toFloat() else 0f
                                LinearProgressIndicator(progress = { fraction }, modifier = Modifier.fillMaxWidth().padding(top = 8.dp))
                            }
                        } else null,
                        trailing = {
                            when {
                                loading -> TextButton(onClick = repository::cancelVoiceDownload) { Text("Cancel") }
                                model.ready -> Row {
                                    ReadyMark()
                                    TextButton(onClick = { run { repository.deleteVoice(model.id) } }) { Text("Delete") }
                                }
                                else -> TextButton(onClick = { run { repository.downloadVoice(model.id) } }, enabled = download.modelId == null) { Text("Download") }
                            }
                        },
                    )
                }
            }
        }
        GroupFooter("Voices run on this phone. Kokoro is the lightest. The Chatterbox voices need more memory and time.")
        if (voices.isNotEmpty()) {
            SectionHeader("Voice")
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                voices.forEach { voice ->
                    FilterChip(
                        selected = prefs.voice == voice.id,
                        onClick = { run { repository.setReadAloud(prefs.copy(voice = if (prefs.voice == voice.id) "" else voice.id)) } },
                        label = { Text(voice.name) },
                    )
                }
            }
        }
        SectionHeader("Speed")
        Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            ReadAloudPrefs.Speeds.forEach { speed ->
                FilterChip(selected = prefs.speed == speed, onClick = { run { repository.setReadAloud(prefs.copy(speed = speed)) } }, label = { Text("${speed}x") })
            }
        }
        SectionHeader("Try it")
        Column(Modifier.padding(horizontal = 16.dp)) {
            OutlinedTextField(sample, { sample = it.take(2000) }, minLines = 2, maxLines = 6, modifier = Modifier.fillMaxWidth().testTag("voice.sample"))
            Spacer(Modifier.height(12.dp))
            Button(
                onClick = {
                    if (speaking) repository.stopSpeaking() else {
                        speaking = true
                        run {
                            try {
                                repository.speak(sample)
                            } finally {
                                speaking = false
                            }
                        }
                    }
                },
                enabled = speaking || (ready && sample.isNotBlank()),
                modifier = Modifier.testTag("voice.speak"),
            ) { Text(if (speaking) "Stop" else "Speak") }
        }
        if (!ready) GroupFooter("Download the selected voice to hear it.")
    }
}
