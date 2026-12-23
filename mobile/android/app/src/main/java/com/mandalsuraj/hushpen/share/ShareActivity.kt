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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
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
import com.mandalsuraj.hushpen.ui.HushpenTheme
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.readable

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
    }.getOrNull() ?: uri.lastPathSegment ?: "Audio file"

    private fun openModels() {
        startActivity(Intent(this, MainActivity::class.java).setAction(DownloadService.OPEN_MODELS))
        finish()
    }

    companion object {
        const val MAX_FILES = 10
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ShareSheet(model: ShareViewModel, onClose: () -> Unit, onModels: () -> Unit) {
    val context = LocalContext.current
    val state by model.state.collectAsStateWithLifecycle()
    val catalog by model.models.collectAsStateWithLifecycle()
    val ready = ShareViewModel.readySpeech(catalog)
    ModalBottomSheet(onDismissRequest = onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp).navigationBarsPadding()) {
            Text("Transcribe audio", style = MaterialTheme.typography.headlineSmall)
            Text(
                if (state.jobs.size == 1) state.jobs[0].name else "${state.jobs.size} files",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(12.dp))
            Notices(listOfNotNull(state.notice))
            when {
                state.jobs.isEmpty() -> Text("No audio file was shared.", modifier = Modifier.padding(vertical = 16.dp))
                state.loading -> CircularProgressIndicator(Modifier.padding(16.dp).align(Alignment.CenterHorizontally))
                ready.isEmpty() -> {
                    Text("Download a speech model to transcribe files.", modifier = Modifier.padding(vertical = 8.dp))
                    FilledTonalButton(onClick = onModels) { Text("Open Models") }
                }
                !state.started -> ModelPicker(ready.map { it.id to it.name }, state.modelId, model::choose) { model.start() }
                else -> Results(state, onRetry = model::start)
            }
            Spacer(Modifier.height(16.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                if (state.results.size > 1) {
                    TextButton(onClick = { copy(context, state.results.joinToString("\n\n") { it.text }) }) { Text("Copy all") }
                }
                TextButton(onClick = onClose) { Text("Done") }
            }
        }
    }
}

@Composable
private fun ModelPicker(models: List<Pair<String, String>>, chosen: String?, onChoose: (String) -> Unit, onStart: () -> Unit) {
    Text("Model", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
    LazyColumn(Modifier.heightIn(max = 280.dp)) {
        items(models, key = { it.first }) { (id, name) ->
            Row(
                Modifier.fillMaxWidth().selectable(selected = id == chosen, role = Role.RadioButton) { onChoose(id) }.padding(vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RadioButton(selected = id == chosen, onClick = null)
                Text(name, modifier = Modifier.padding(start = 12.dp))
            }
        }
    }
    Button(onClick = onStart, enabled = chosen != null, modifier = Modifier.fillMaxWidth().padding(top = 12.dp)) { Text("Transcribe") }
}

@Composable
private fun Results(state: ShareState, onRetry: () -> Unit) {
    val context = LocalContext.current
    LazyColumn(Modifier.heightIn(max = 420.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        items(state.jobs, key = { it.uri }) { job ->
            Column(Modifier.fillMaxWidth()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(job.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    when (job.state) {
                        JobState.Working -> CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                        JobState.Waiting -> Text("Waiting", style = MaterialTheme.typography.bodySmall)
                        JobState.Failed -> TextButton(onClick = onRetry, enabled = !state.running) { Text("Retry") }
                        JobState.Done -> Row {
                            IconButton(onClick = { copy(context, job.text) }) { Icon(painterResource(R.drawable.ms_content_paste), contentDescription = "Copy") }
                            IconButton(onClick = { shareText(context, job.text) }) { Icon(painterResource(R.drawable.ms_send), contentDescription = "Share") }
                        }
                    }
                }
                when {
                    job.state == JobState.Done -> SelectionContainer { Text(job.text.ifEmpty { "No speech found." }, style = MaterialTheme.typography.bodyLarge) }
                    job.error != null -> Text(readable(job.error), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
    }
}
