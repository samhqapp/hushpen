package com.mandalsuraj.hushpen.share

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.IntentCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.download.DownloadService
import com.mandalsuraj.hushpen.screens.copy
import com.mandalsuraj.hushpen.screens.shareText
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CopyButton
import com.mandalsuraj.hushpen.ui.Empty
import com.mandalsuraj.hushpen.ui.EmptyText
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.HushpenTheme
import com.mandalsuraj.hushpen.ui.IosSheet
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.MainButton
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.readable
import com.mandalsuraj.hushpen.ui.rememberFlash

class ShareActivity : ComponentActivity() {
    private val model: ShareViewModel by viewModels {
        viewModelFactory { initializer { ShareViewModel(RepositoryShare((application as PhoneApplication).repository)) } }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) model.add(files(intent))
        setContent { HushpenTheme { ShareSheet(model, onClose = ::finish, onModels = ::openModels) } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        model.add(files(intent))
    }

    private fun files(intent: Intent?): List<Pair<String, String>> {
        val uris = when (intent?.action) {
            Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
            Intent.ACTION_SEND_MULTIPLE -> IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
            else -> emptyList()
        }
        return uris.take(MAX_FILES).map { it.toString() to name(it) }
    }

    private fun name(uri: Uri): String = runCatching {
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        }
    }.getOrNull() ?: uri.lastPathSegment?.takeIf { '.' in it } ?: "Audio file" // Android's own list of sounds ends in a number.

    private fun openModels() {
        startActivity(Intent(this, MainActivity::class.java).setAction(DownloadService.OPEN_MODELS))
        finish()
    }

    companion object {
        const val MAX_FILES = 10
    }
}

@Composable
private fun ShareSheet(model: ShareViewModel, onClose: () -> Unit, onModels: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val catalog by model.models.collectAsStateWithLifecycle()
    val ready = ShareViewModel.readySpeech(catalog)
    val button = Modifier.padding(horizontal = 16.dp).padding(bottom = 16.dp).fillMaxWidth()
    IosSheet("Transcribe Audio", onClose) {
        Notices(listOfNotNull(state.notice))
        when {
            state.jobs.isEmpty() -> EmptyText(Empty(R.drawable.f7_waveform, "No Audio File", "No audio file was shared."), Modifier.padding(vertical = 48.dp))
            state.loading -> IosSpinner(LocalIos.current.secondary, Modifier.padding(vertical = 72.dp).size(20.dp).align(Alignment.CenterHorizontally))
            ready.isEmpty() -> {
                EmptyText(Empty(R.drawable.f7_cube_box, "No Speech Model", "Download a speech model to transcribe files."), Modifier.padding(vertical = 48.dp))
                MainButton("Open Models", button, onClick = onModels)
            }
            !state.started -> {
                ListGroup("Speech Model", if (state.jobs.size == 1) state.jobs[0].name else "${state.jobs.size} files") {
                    ready.forEach { choice(it.name, it.id == state.modelId) { model.choose(it.id) } }
                }
                MainButton("Transcribe", button, enabled = state.modelId != null, onClick = model::start)
            }
            else -> Results(state, onRetry = model::start, button)
        }
    }
}

@Composable
private fun Results(state: ShareState, onRetry: () -> Unit, button: Modifier) {
    val ios = LocalIos.current
    val context = LocalContext.current
    val copied = rememberFlash()
    Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 16.dp), Arrangement.spacedBy(12.dp)) {
        state.jobs.forEach { job ->
            Card {
                Row(Modifier.fillMaxWidth().heightIn(min = 28.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                    Text(job.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    when (job.state) {
                        JobState.Working -> IosSpinner(ios.secondary)
                        JobState.Waiting -> Text("Waiting", style = MaterialTheme.typography.bodyMedium, color = ios.secondary)
                        JobState.Failed -> GlyphButton(R.drawable.f7_arrow_clockwise, "Retry", size = 20, enabled = !state.running, onClick = onRetry)
                        JobState.Done -> if (job.text.isNotEmpty()) {
                            GlyphButton(R.drawable.f7_square_arrow_up, "Share", size = 20) { shareText(context, job.text) }
                            CopyButton { copy(context, job.text) }
                        }
                    }
                }
                when {
                    job.state == JobState.Done && job.text.isEmpty() -> Text("No speech found.", color = ios.secondary, modifier = Modifier.padding(top = 4.dp))
                    job.state == JobState.Done -> SelectionContainer(Modifier.padding(top = 4.dp)) { Text(job.text) }
                    job.error != null -> Text(readable(job.error), style = MaterialTheme.typography.bodyMedium, color = ios.red, modifier = Modifier.padding(top = 4.dp))
                }
            }
        }
    }
    val texts = state.results.map { it.text }.filter(String::isNotEmpty)
    if (texts.size > 1) MainButton(if (copied.on) "Copied" else "Copy All", button, if (copied.on) R.drawable.f7_checkmark_bold else R.drawable.f7_doc_on_doc_bold) {
        copy(context, texts.joinToString("\n\n"))
        copied.show()
    }
}
