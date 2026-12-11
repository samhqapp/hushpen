package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.data.OnlinePrefs
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.SectionHeader
import com.mandalsuraj.hushpen.ui.ToggleItem
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
fun OnlineScreen(repository: PhoneRepository, onBack: () -> Unit) {
    val saved by repository.online.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var draft by remember { mutableStateOf(saved) }
    var notice by remember { mutableStateOf<String?>(null) }
    var result by remember { mutableStateOf<String?>(null) }
    var testing by remember { mutableStateOf(false) }
    fun run(work: suspend () -> Unit) = scope.launch {
        result = null
        notice = try {
            work()
            null
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            problem.message ?: "The online settings could not be used."
        }
    }
    fun save(next: OnlinePrefs) {
        draft = next
        run { repository.setOnline(next) }
    }

    ListScreen(title = "Online models", onBack = onBack) {
        Notices(listOfNotNull(notice))
        ListGroup {
            row { ToggleItem(it, "Use online models", draft.enabled, { on -> save(draft.copy(enabled = on)) }, supporting = "Off keeps everything on this phone") }
            row { ToggleItem(it, "Speech", draft.useForSpeech, { on -> save(draft.copy(useForSpeech = on)) }, supporting = "Send recordings to the server", enabled = draft.enabled) }
            row { ToggleItem(it, "Cleanup and edits", draft.useForCleanup, { on -> save(draft.copy(useForCleanup = on)) }, supporting = "Send dictated text to the server", enabled = draft.enabled) }
        }
        SectionHeader("Server")
        Column(Modifier.padding(horizontal = 16.dp)) {
            Field("Base URL", draft.baseUrl, "online.url", KeyboardType.Uri) { draft = draft.copy(baseUrl = it) }
            Field("API key", draft.apiKey, "online.key", KeyboardType.Password) { draft = draft.copy(apiKey = it) }
            Field("Speech model", draft.speechModel, "online.speech") { draft = draft.copy(speechModel = it) }
            Field("Cleanup model", draft.cleanupModel, "online.cleanup") { draft = draft.copy(cleanupModel = it) }
            Row {
                Button(onClick = { save(draft) }, enabled = draft != saved, modifier = Modifier.testTag("online.save")) { Text("Save") }
                Spacer(Modifier.width(12.dp))
                OutlinedButton(
                    onClick = {
                        testing = true
                        run {
                            try {
                                result = repository.testOnline(draft)
                            } finally {
                                testing = false
                            }
                        }
                    },
                    enabled = !testing && draft.baseUrl.isNotBlank(),
                    modifier = Modifier.testTag("online.test"),
                ) { Text(if (testing) "Testing" else "Test") }
            }
        }
        result?.let { GroupFooter(it) }
        GroupFooter("Works with servers that follow the OpenAI API, for example https://api.openai.com/v1. The address must use https. The key stays in private app storage on this phone.")
    }
}

@Composable
private fun Field(label: String, value: String, tag: String, type: KeyboardType = KeyboardType.Text, onChange: (String) -> Unit) {
    OutlinedTextField(
        value,
        onChange,
        label = { Text(label) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = type, autoCorrectEnabled = false),
        visualTransformation = if (type == KeyboardType.Password) PasswordVisualTransformation() else VisualTransformation.None,
        modifier = Modifier.fillMaxWidth().testTag(tag),
    )
    Spacer(Modifier.height(12.dp))
}
