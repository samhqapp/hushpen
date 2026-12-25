package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.data.OnlinePrefs
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.readable
import kotlinx.coroutines.CancellationException

/** The address and key of the user's own server. Every change is saved at once, as in Apple's Settings. */
@Composable
fun OnlineScreen(repository: PhoneRepository, onBack: (() -> Unit)?) {
    val saved by repository.online.collectAsState()
    val work = rememberWork("The online settings could not be saved.")
    var draft by remember { mutableStateOf(saved) }
    var result by remember { mutableStateOf<String?>(null) }
    var testing by remember { mutableStateOf(false) }
    val device = deviceKind()
    fun save(next: OnlinePrefs) {
        draft = next
        result = null
        work.run { repository.setOnline(next) }
    }
    fun test() {
        testing = true
        work.run {
            try {
                result = repository.testOnline(draft)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (problem: Exception) {
                result = readable(problem.message ?: "The server could not be reached.")
            } finally {
                testing = false
            }
        }
    }

    ListScreen("Online Models", onBack) {
        Notices(listOfNotNull(work.notice))
        ListGroup {
            toggle("Use Online Models", draft.enabled, "Off keeps everything on this $device") { save(draft.copy(enabled = it)) }
            fun note(on: Boolean, name: String, sends: String) = when {
                !draft.enabled || !on -> sends
                draft.baseUrl.isBlank() -> "Not used yet. Enter the server address below."
                name.isBlank() -> "Not used yet. Enter a model name below."
                else -> sends
            }
            toggle("Speech", draft.useForSpeech, note(draft.useForSpeech, draft.speechModel, "Sends recordings to the server"), enabled = draft.enabled) { save(draft.copy(useForSpeech = it)) }
            toggle("Cleanup and Edits", draft.useForCleanup, note(draft.useForCleanup, draft.cleanupModel, "Sends dictated text to the server"), enabled = draft.enabled) { save(draft.copy(useForCleanup = it)) }
        }
        ListGroup("Server", "Works with servers that follow the OpenAI API. The address must use https. The key stays in private app storage on this $device.") {
            val plain = KeyboardOptions(autoCorrectEnabled = false)
            field("Address", draft.baseUrl, { save(draft.copy(baseUrl = it)) }, "https://api.openai.com/v1", keyboard = plain.copy(keyboardType = KeyboardType.Uri), modifier = Modifier.testTag("online.url"))
            field("API Key", draft.apiKey, { save(draft.copy(apiKey = it)) }, "Required by most servers", secret = true, keyboard = plain.copy(keyboardType = KeyboardType.Password), modifier = Modifier.testTag("online.key"))
            field("Speech", draft.speechModel, { save(draft.copy(speechModel = it)) }, "Model name", keyboard = plain, modifier = Modifier.testTag("online.speech"))
            field("Cleanup", draft.cleanupModel, { save(draft.copy(cleanupModel = it)) }, "Model name", keyboard = plain, modifier = Modifier.testTag("online.cleanup"))
        }
        ListGroup(lone = true) { button("Test Connection", enabled = draft.baseUrl.isNotBlank(), busy = testing, detail = result ?: "Gets the list of models. Sends no text or audio.") { test() } }
    }
}
