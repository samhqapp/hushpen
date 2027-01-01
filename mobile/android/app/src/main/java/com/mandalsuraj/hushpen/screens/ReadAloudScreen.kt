package com.mandalsuraj.hushpen.screens

import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.ClonedVoice
import com.mandalsuraj.hushpen.core.VoiceChoice
import com.mandalsuraj.hushpen.data.ReadAloudPrefs
import com.mandalsuraj.hushpen.download.DownloadControl
import com.mandalsuraj.hushpen.ui.Advanced
import com.mandalsuraj.hushpen.ui.IosSheet
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import kotlinx.coroutines.Job

private const val SAMPLE = "This is a test of the voice."

@Composable
fun ReadAloudScreen(repository: PhoneRepository, downloads: DownloadControl, beforeDownload: () -> Unit, onBack: (() -> Unit)?) {
    val models by repository.voiceModels.collectAsStateWithLifecycle()
    val parts by repository.neuttsParts.collectAsStateWithLifecycle()
    val prefs by repository.readAloud.collectAsStateWithLifecycle()
    val heard by repository.voiceHeard.collectAsStateWithLifecycle()
    val loads = rememberVoiceDownloads(repository, downloads, beforeDownload)
    val work = rememberWork("Read aloud failed.")
    val device = deviceKind()
    val context = LocalContext.current
    var systemVoice by remember { mutableStateOf(isSystemVoice(context)) }
    // The choice is made in Android's settings, so it is read again on the way back.
    LifecycleResumeEffect(Unit) {
        systemVoice = isSystemVoice(context)
        onPauseOrDispose { }
    }
    var voices by remember { mutableStateOf<List<VoiceChoice>>(emptyList()) }
    val reading = remember { ReadingAloud() }
    val speaking = reading.speaking
    var sample by rememberSaveable { mutableStateOf(SAMPLE) }
    var opened by remember { mutableStateOf<ClonedVoice?>(null) }
    val downloaded = models.filter { it.ready }
    val ready = downloaded.any { it.id == prefs.model }
    val extras = parts?.extras.orEmpty()
    val optional = extras.filter { it.id != ReadAloudPrefs.VoiceEncoder }
    val ownVoices = parts?.ownVoices.orEmpty()
    // Decided once for each visit: the downloads come first only while there is no voice to use.
    val downloadFirst = rememberSaveable(models.isEmpty()) { downloaded.isEmpty() }
    LaunchedEffect(Unit) { work.run { repository.loadVoices() } }
    // An extra can bring voices too, and a voice of the person can go.
    LaunchedEffect(prefs.model, parts) { work.run { voices = repository.voiceChoices(prefs.model) } }
    DisposableEffect(Unit) { onDispose { reading.end(repository::stopSpeaking) } }
    fun save(next: ReadAloudPrefs) = work.run { repository.setReadAloud(next) }
    // After a download or a delete, a voice model that is on the phone is in use without another tap.
    LaunchedEffect(models) {
        val before = prefs
        val next = before.among(downloaded.map { it.id })
        if (next != before) work.run { repository.setReadAloud(next, expected = before) }
    }
    fun speak(with: ReadAloudPrefs = prefs) {
        reading.toggle(repository::stopSpeaking) { work.run { repository.speak(sample.ifBlank { SAMPLE }, with) } }
    }

    val voiceModels = @Composable {
        val languages = if (models.any { it.id == ReadAloudPrefs.OwnVoicesModel }) "NeuTTS Mini 1 speaks 9 languages, the others only English." else "English voices."
        ListGroup("Voice Model", if (loads.status.busy) DOWNLOAD_NOTE else "$languages They run on this $device.") {
            models.forEach { model -> voiceModel(model, loads, inUse = model.id == prefs.model) { save(prefs.copy(model = model.id, voice = "")) } }
        }
    }
    val voice = @Composable {
        ListGroup("Try It", if (ready) null else "Download a voice model to hear it.") {
            field("Text to read", sample, { sample = it.take(2000) }, "Type something", grows = true, showLabel = false, modifier = Modifier.testTag("voice.sample"))
            button(if (speaking) "Stop" else "Speak", enabled = speaking || (ready && sample.isNotBlank()), spinner = speaking && !heard) { speak() }
        }
        ListGroup(footer = if (ready) null else "Each voice model has its own voices. Download one to choose a voice.", lone = true) {
            val choices = listOf(VoiceChoice("", "Default")) + voices
            menu("Voice", choices, choices.firstOrNull { it.id == prefs.voice } ?: choices.first(), VoiceChoice::name, enabled = ready, singleLineValue = true) { save(prefs.copy(voice = it.id)) }
            menu("Speed", ReadAloudPrefs.Speeds, prefs.speed, { "${"%.2f".format(it).trimEnd('0').trimEnd('.', ',')}\u00D7" }) { save(prefs.copy(speed = it)) }
        }
        ListGroup("Other Apps", "Select text in any app and tap Speak with Hushpen. Android decides where that stands in the menu. With Hushpen as the preferred engine, apps that read with the system voice use these voices too, at the speed set there.") {
            link("System Voice", if (systemVoice) "Hushpen" else "Not Hushpen", "Opens Android's text-to-speech settings", "engine shortcut", onClick = { openVoiceSettings(context) })
        }
        // Voices from an earlier version. They stay until the person deletes them, also without the model that reads in them.
        if (ownVoices.isNotEmpty()) ListGroup("Your Voices", "You made these with an earlier version of Hushpen. They stay on this $device and need NeuTTS Mini 1.") {
            ownVoices.forEach { own -> link(own.name, value = own.language) { opened = own } }
        }
        if (ready && prefs.model == ReadAloudPrefs.OwnVoicesModel && optional.isNotEmpty()) ListGroup("Optional Parts", if (loads.status.busy) DOWNLOAD_NOTE else "The Japanese part is for reading Japanese.") {
            optional.forEach { voiceModel(it, loads) }
        }
    }

    ListScreen("Read Aloud", onBack) {
        Notices(listOfNotNull(work.notice))
        // Nothing shows until the list is there, so no group changes its place.
        if (models.isNotEmpty()) {
            if (downloadFirst) voiceModels()
            voice()
            if (!downloadFirst) voiceModels()
            val added = extras.filter { it.ready }
            if (downloaded.isNotEmpty() || added.isNotEmpty() || loads.hasToken) ListGroup(Advanced, collapsed = true) {
                (downloaded + added).forEach { model -> danger("Delete ${model.name}", "Delete ${model.name}?", "This frees ${sizeLabel(model.bytes)}. ${if (model.id == ReadAloudPrefs.VoiceEncoder) "Nothing on this $device needs it." else "You can download it again."}", "Delete") { work.run { repository.deleteVoice(model.id) } } }
                if (loads.hasToken) danger("Remove Hugging Face Token", "Remove the token?", "Downloaded models stay. The next download of NeuTTS asks for a token again.", "Remove") { work.run { repository.setModelToken("") } }
            }
        }
    }

    TokenSheet(loads, models + extras)
    opened?.let { own ->
        OwnVoiceSheet(
            own, work, speaking, waiting = speaking && !heard, able = downloaded.any { it.id == ReadAloudPrefs.OwnVoicesModel },
            onSpeak = { speak(prefs.copy(model = ReadAloudPrefs.OwnVoicesModel, voice = own.id)) },
            onRename = { repository.renameClonedVoice(own.id, it) },
            onDelete = { repository.deleteClonedVoice(own.id) },
        ) { opened = null }
    }
}

/** The one text that the page reads aloud. */
@Stable
internal class ReadingAloud {
    private var job by mutableStateOf<Job?>(null)
    val speaking get() = job != null

    /** Starts to read, or stops. A stop cancels the job too: it may not have reached the voice yet, where [stop] cannot end it. */
    fun toggle(stop: () -> Unit, start: () -> Job) {
        if (speaking) return end(stop)
        val started = start()
        job = started
        // Runs also for a job that is cancelled before its first line.
        started.invokeOnCompletion { job = null }
    }

    /** Ends what reads or is about to, also when the page closes. */
    fun end(stop: () -> Unit) {
        job?.cancel()
        stop()
    }
}

private fun isSystemVoice(context: Context) = Settings.Secure.getString(context.contentResolver, Settings.Secure.TTS_DEFAULT_SYNTH) == context.packageName

/** Android has no public name for its page of text-to-speech engines. Where the usual one is missing, the page is a part of Accessibility. */
private fun openVoiceSettings(context: Context) {
    listOf("com.android.settings.TTS_SETTINGS", Settings.ACTION_ACCESSIBILITY_SETTINGS, Settings.ACTION_SETTINGS).firstOrNull { page ->
        runCatching { context.startActivity(Intent(page)) }.isSuccess
    }
}

/** A voice that the person made. A name that is refused stays in its field. */
@Composable
private fun OwnVoiceSheet(
    voice: ClonedVoice, work: Work, speaking: Boolean, waiting: Boolean, able: Boolean,
    onSpeak: () -> Unit, onRename: suspend (String) -> Unit, onDelete: suspend () -> Unit, onClose: () -> Unit,
) {
    var name by remember(voice.id) { mutableStateOf(voice.name) }
    IosSheet(voice.name, onClose) { close ->
        Notices(listOfNotNull(work.notice))
        ListGroup { button(if (speaking) "Stop" else "Preview", enabled = able || speaking, spinner = waiting, detail = if (able) null else "Download NeuTTS Mini 1 to hear it", onClick = onSpeak) }
        ListGroup("Name") {
            field("Name", name, { name = it.take(ReadAloudPrefs.NameLimit) }, voice.name, showLabel = false, modifier = Modifier.testTag("own.name"))
            button("Save Name", enabled = name.isNotBlank() && name.trim() != voice.name) {
                work.run {
                    onRename(name)
                    close()
                }
            }
        }
        ListGroup(lone = true) {
            danger("Delete Voice", "Delete ${voice.name}?", "Its recording is deleted too. This cannot be undone.", "Delete") {
                work.run {
                    onDelete()
                    close()
                }
            }
        }
    }
}
