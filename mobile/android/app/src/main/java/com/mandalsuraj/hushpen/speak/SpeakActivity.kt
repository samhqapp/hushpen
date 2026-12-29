package com.mandalsuraj.hushpen.speak

import android.content.Intent
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.Empty
import com.mandalsuraj.hushpen.ui.EmptyText
import com.mandalsuraj.hushpen.ui.HushpenTheme
import com.mandalsuraj.hushpen.ui.IosSheet
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.MainButton
import com.mandalsuraj.hushpen.ui.Notices
import kotlinx.coroutines.flow.first

/** "Speak with Hushpen" in the menu that Android shows over selected text, in any app that uses Android's own menu. */
class SpeakActivity : ComponentActivity() {
    private val model: SpeakViewModel by viewModels {
        viewModelFactory { initializer { SpeakViewModel(RepositorySpeak((application as PhoneApplication).repository)) } }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) model.open(text(intent))
        setContent { HushpenTheme { SpeakSheet(model, ::keepOn, onClose = ::finish, onVoices = ::openVoices) } }
    }

    /** The wait for a voice ends with onStop, so it starts again here. */
    override fun onStart() {
        super.onStart()
        if (!model.state.value.hasVoice) model.speak()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        model.open(text(intent))
    }

    /** The button that stops the voice is on this sheet, so the voice ends with it. */
    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations) model.stop()
    }

    private fun text(intent: Intent?) = intent?.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString().orEmpty()

    /** A long text takes longer than the screen stays on by itself. */
    private fun keepOn(on: Boolean) = if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

    private fun openVoices() {
        startActivity(Intent(this, MainActivity::class.java).setAction(MainActivity.OPEN_READ_ALOUD).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        finish()
    }
}

private class RepositorySpeak(private val repository: PhoneRepository) : SpeakData {
    override val heard get() = repository.voiceHeard
    override suspend fun hasVoice() = repository.systemVoices().all.isNotEmpty()
    override suspend fun awaitVoice() {
        repository.voiceModels.first { models -> models.any { it.ready } }
    }
    override suspend fun speak(text: String) = repository.speak(text)
    override fun stop() = repository.stopSpeaking()
}

@Composable
private fun SpeakSheet(model: SpeakViewModel, keepOn: (Boolean) -> Unit, onClose: () -> Unit, onVoices: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val heard by model.heard.collectAsStateWithLifecycle()
    val button = Modifier.padding(16.dp).fillMaxWidth()
    LaunchedEffect(state.speaking) { keepOn(state.speaking) }
    IosSheet("Speak", onClose) {
        Notices(listOfNotNull(state.notice))
        when {
            state.text.isEmpty() -> EmptyText(Empty(R.drawable.f7_speaker_2, "No Text", "No text was selected."), Modifier.padding(vertical = 48.dp))
            state.loading -> IosSpinner(LocalIos.current.secondary, Modifier.padding(vertical = 72.dp).size(20.dp).align(Alignment.CenterHorizontally))
            !state.hasVoice -> {
                EmptyText(Empty(R.drawable.f7_speaker_2, "No Voice", "Download a voice model to hear the text."), Modifier.padding(vertical = 48.dp))
                MainButton("Open Read Aloud", button, onClick = onVoices)
            }
            else -> {
                Card(Modifier.padding(horizontal = 16.dp)) { Text(state.text, maxLines = 8, overflow = TextOverflow.Ellipsis) }
                val label = if (!state.speaking) "Speak Again" else if (heard) "Stop" else "Preparing the Voice"
                MainButton(label, button, if (state.speaking && heard) R.drawable.f7_stop_fill else null, onClick = if (state.speaking) model::stop else model::speak)
            }
        }
    }
}
