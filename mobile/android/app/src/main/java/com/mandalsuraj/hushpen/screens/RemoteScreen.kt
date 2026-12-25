package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import kotlinx.coroutines.CancellationException

private const val CHECKING = "Checking"

/** Computers that do speech or cleanup for this phone. Each has its own group, and new ones pair at the end. */
@Composable
fun RemoteScreen(repository: PhoneRepository, onBack: (() -> Unit)?) {
    val prefs by repository.remote.collectAsStateWithLifecycle()
    val computers by repository.desktops.collectAsStateWithLifecycle()
    val work = rememberWork("The computer could not be reached.")
    var code by rememberSaveable { mutableStateOf("") }
    var address by rememberSaveable { mutableStateOf("") }
    var pairing by remember { mutableStateOf(false) }
    val pings = remember { mutableStateMapOf<String, String>() }
    val device = deviceKind()
    LaunchedEffect(Unit) { work.run { repository.loadDesktops() } }
    fun ping(id: String) {
        pings[id] = CHECKING
        work.run {
            pings[id] = try {
                "Reached in ${repository.pingDesktop(id)} ms"
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                "Not reachable. The Hushpen server program must run on the computer."
            }
        }
    }
    fun pair() {
        pairing = true
        work.run {
            try {
                repository.pairDesktop(code, address)
                code = ""
            } finally {
                pairing = false
            }
        }
    }

    ListScreen("Remote Devices", onBack) {
        Notices(listOfNotNull(work.notice))
        val idle = prefs.enabled && computers.isNotEmpty() && prefs.speechDesktop() == null && prefs.cleanupDesktop() == null
        ListGroup(footer = if (computers.isEmpty()) "Pair a computer first. It can then run speech or cleanup for this $device." else null) {
            toggle("Use a Computer", prefs.enabled, if (idle) "Not used yet. Turn on Speech or Cleanup for a computer below." else "It runs speech or cleanup for you", enabled = computers.isNotEmpty() || prefs.enabled) { on -> work.run { repository.setRemote(prefs.copy(enabled = on)) } }
        }
        computers.forEachIndexed { index, computer ->
            val note = "Speech sends each recording to the computer and uses the speech model chosen on this $device, which the computer must also have. Live Text stays off while a computer does speech."
            ListGroup(computer.name, note.takeIf { index == computers.lastIndex }) {
                toggle("Speech", prefs.speech == computer.id, enabled = prefs.enabled) { on -> work.run { repository.setRemote(prefs.copy(speech = if (on) computer.id else "")) } }
                toggle("Cleanup", prefs.cleanup == computer.id, enabled = prefs.enabled) { on -> work.run { repository.setRemote(prefs.copy(cleanup = if (on) computer.id else "")) } }
                button("Test Connection", busy = pings[computer.id] == CHECKING, detail = pings[computer.id] ?: computer.address) { ping(computer.id) }
                danger("Forget This Computer", "Forget ${computer.name}?", "Pair it again to use it later.", "Forget") { work.run { repository.forgetDesktop(computer.id) } }
            }
        }
        ListGroup("Pair a Computer", "The Hushpen server program on the computer shows the code: run \"hushpen-host pair\". The code works for 2 minutes. The address is the computer's address on your network.") {
            field("Code", code, { code = it.filter(Char::isDigit).take(8) }, "8 digits", keyboard = KeyboardOptions(keyboardType = KeyboardType.Number), modifier = Modifier.testTag("remote.code"))
            field("Address", address, { address = it.trim() }, "192.168.1.20:47321", keyboard = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri), modifier = Modifier.testTag("remote.address"))
            button("Pair", enabled = code.length == 8 && address.isNotBlank(), busy = pairing) { pair() }
        }
    }
}
