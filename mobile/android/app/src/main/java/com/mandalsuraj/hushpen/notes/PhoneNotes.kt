package com.mandalsuraj.hushpen.notes

import android.content.Context
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.ime.MicSettings
import com.mandalsuraj.hushpen.ime.Microphone
import java.io.File
import kotlinx.coroutines.flow.StateFlow

/** The app's own models behind the notes. */
internal class RepositorySpeech(private val repository: PhoneRepository) : NoteSpeech {
    override suspend fun transcribe(wav: File) = repository.transcribeRecording(wav)
    override suspend fun tidy(text: String) = repository.tidy(text)
    override fun canLabel() = repository.speakerLabels.value.ready
    override suspend fun turns(wav: File, onStep: (Float) -> Boolean) = repository.speakerTurns(wav, onStep)
}

/** The keyboard's microphone with the same settings, for up to [Notes.LONGEST_MS]. */
internal class PhoneMicrophone(context: Context, private val repository: PhoneRepository) : NoteMicrophone {
    private val microphone = Microphone(context)
    override val level: StateFlow<Float> = microphone.level
    override val silent: StateFlow<Boolean> = microphone.silent

    override suspend fun start(file: File, onEnd: () -> Unit) =
        microphone.start(file, Wav.bytesFor(Notes.LONGEST_MS), MicSettings.of(repository.keyboardPrefs.value), lasting = true) { onEnd() }

    override suspend fun pause() { microphone.pause() }

    override suspend fun unpause() { microphone.unpause() }

    override suspend fun stop() { microphone.stop() }
}
