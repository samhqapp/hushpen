package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.SectionHeader
import com.mandalsuraj.hushpen.ui.ToggleItem
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
fun RemoteScreen(repository: PhoneRepository, onBack: () -> Unit) {
    val prefs by repository.remote.collectAsStateWithLifecycle()
    val desktops by repository.desktops.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var notice by remember { mutableStateOf<String?>(null) }
    var code by rememberSaveable { mutableStateOf("") }
    var address by rememberSaveable { mutableStateOf("") }
    var pairing by remember { mutableStateOf(false) }
    val pings = remember { mutableStateMapOf<String, String>() }
    fun run(work: suspend () -> Unit) = scope.launch {
        notice = try {
            work()
            null
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            problem.message ?: "The desktop could not be reached."
        }
    }
    LaunchedEffect(Unit) { run { repository.loadDesktops() } }

    ListScreen(title = "Remote devices", onBack = onBack) {
        Notices(listOfNotNull(notice))
        ListGroup {
            row {
                ToggleItem(
                    it,
                    "Use a desktop",
                    prefs.enabled,
                    { on -> run { repository.setRemote(prefs.copy(enabled = on)) } },
                    supporting = "A paired computer runs speech or cleanup for this phone",
                    icon = R.drawable.ms_computer,
                    enabled = desktops.isNotEmpty() || prefs.enabled,
                )
            }
        }
        if (desktops.isNotEmpty()) {
            SectionHeader("Desktops")
            ListGroup {
                desktops.forEach { desktop ->
                    row { shape ->
                        GroupItem(
                            shape = shape,
                            headline = desktop.name,
                            supporting = listOfNotNull(desktop.address, pings[desktop.id]).joinToString("\n"),
                            modifier = Modifier.testTag("remote.${desktop.id}"),
                            below = {
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    FilterChip(
                                        selected = prefs.speech == desktop.id,
                                        onClick = { run { repository.setRemote(prefs.copy(speech = if (prefs.speech == desktop.id) "" else desktop.id)) } },
                                        label = { Text("Speech") },
                                    )
                                    FilterChip(
                                        selected = prefs.cleanup == desktop.id,
                                        onClick = { run { repository.setRemote(prefs.copy(cleanup = if (prefs.cleanup == desktop.id) "" else desktop.id)) } },
                                        label = { Text("Cleanup") },
                                    )
                                    TextButton(onClick = {
                                        pings[desktop.id] = "Checking"
                                        run {
                                            pings[desktop.id] = try {
                                                "Reached in ${repository.pingDesktop(desktop.id)} ms"
                                            } catch (cancelled: CancellationException) {
                                                throw cancelled
                                            } catch (problem: Exception) {
                                                "Not reachable"
                                            }
                                        }
                                    }) { Text("Test") }
                                    TextButton(onClick = { run { repository.forgetDesktop(desktop.id) } }) { Text("Forget") }
                                }
                            },
                        )
                    }
                }
            }
            GroupFooter("Speech sends each recording to the desktop and uses the speech model selected on this phone, which the desktop must also have. Live preview stays off while a desktop does speech.")
        }
        SectionHeader("Pair a desktop")
        Column(Modifier.padding(horizontal = 16.dp)) {
            OutlinedTextField(
                code,
                { code = it.filter(Char::isDigit).take(8) },
                label = { Text("8 digit code") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.fillMaxWidth().testTag("remote.code"),
            )
            Spacer(Modifier.height(12.dp))
            OutlinedTextField(
                address,
                { address = it.trim() },
                label = { Text("Address, for example 192.168.1.20:47321") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false),
                modifier = Modifier.fillMaxWidth().testTag("remote.address"),
            )
            Spacer(Modifier.height(12.dp))
            Button(
                onClick = {
                    pairing = true
                    run {
                        try {
                            repository.pairDesktop(code, address)
                            code = ""
                        } finally {
                            pairing = false
                        }
                    }
                },
                enabled = !pairing && code.length == 8 && address.isNotBlank(),
                modifier = Modifier.testTag("remote.pair"),
            ) { Text(if (pairing) "Pairing" else "Pair") }
        }
        GroupFooter("On the computer, start pairing in Hushpen to see the code and the address. Both devices must be on the same network. This phone never runs as a server.")
    }
}
