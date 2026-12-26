package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.RemoteDesktop
import com.mandalsuraj.hushpen.core.SyncPhase
import com.mandalsuraj.hushpen.core.SyncStatus
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import java.text.DateFormat
import java.util.Date
import kotlin.coroutines.resume

private const val CHECKING = "Checking"

/** Cancel never submits a partially filled code. The Rust client validates the unmodified payload. */
internal suspend fun pairFromScan(cancelled: Boolean, payload: String?, pair: suspend (String) -> Unit) {
    if (cancelled) return
    check(!payload.isNullOrBlank()) { "Could not scan a QR code. Enter the code and address below." }
    pair(payload)
}

/** Computers that do speech or cleanup for this phone. Each has its own group, and new ones pair at the end. */
@Composable
fun RemoteScreen(repository: PhoneRepository, onBack: (() -> Unit)?) {
    val prefs by repository.remote.collectAsStateWithLifecycle()
    val computers by repository.desktops.collectAsStateWithLifecycle()
    val work = rememberWork("The computer could not be reached.")
    val context = LocalContext.current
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
    fun pair(scan: Boolean = false) {
        if (pairing) return
        pairing = true
        work.run {
            try {
                if (scan) {
                    val options = GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
                    val (cancelled, payload) = suspendCancellableCoroutine<Pair<Boolean, String?>> { continuation ->
                        GmsBarcodeScanning.getClient(context, options).startScan().addOnCompleteListener { task ->
                            continuation.resume(task.isCanceled to if (task.isSuccessful) task.result.rawValue else null)
                        }
                    }
                    pairFromScan(cancelled, payload) {
                        repository.pairDesktopQr(it)
                        code = ""
                    }
                } else {
                    repository.pairDesktop(code, address)
                    code = ""
                }
            } finally {
                pairing = false
            }
        }
    }

    ListScreen("Remote Devices", onBack) {
        Notices(listOfNotNull(work.notice))
        SyncGroup(repository, computers)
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
        ListGroup("Pair a Computer", "Run \"hushpen-host pair\" on the computer. Scan its QR code or enter the code and address within 2 minutes.") {
            button("Scan QR Code", enabled = !pairing) { pair(scan = true) }
            field("Code", code, { code = it.filter(Char::isDigit).take(8) }, "8 digits", keyboard = KeyboardOptions(keyboardType = KeyboardType.Number), modifier = Modifier.testTag("remote.code"))
            field("Address", address, { address = it.trim() }, "192.168.1.20:47321", keyboard = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri), modifier = Modifier.testTag("remote.address"))
            button("Pair", enabled = code.length == 8 && address.isNotBlank(), busy = pairing) { pair() }
        }
    }
}

internal val SyncStatus.actionTitle: String?
    get() = when (phase) {
        SyncPhase.OFF, SyncPhase.RUNNING -> null
        else -> if (canRetry) "Retry" else "Sync Now"
    }

@Composable
private fun SyncGroup(repository: PhoneRepository, computers: List<RemoteDesktop>) {
    val work = rememberWork("Could not sync. Try again.")
    var status by remember { mutableStateOf<SyncStatus?>(null) }
    var busy by remember { mutableStateOf(false) }
    var code by remember { mutableStateOf("") }
    var revealed by remember { mutableStateOf<String?>(null) }
    var syncing by remember { mutableStateOf(false) }

    suspend fun refresh() {
        status = repository.syncStatus()
        while (status?.phase == SyncPhase.RUNNING) {
            delay(500)
            status = repository.syncStatus()
        }
    }
    fun perform(message: String, action: suspend () -> Unit) = work.run {
        if (busy) return@run
        busy = true
        try {
            action()
            refresh()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            throw IllegalStateException(message)
        } finally {
            busy = false
            syncing = false
        }
    }
    fun load() = perform("Could not check sync. Try again.") {}
    LaunchedEffect(repository) { load() }
    val current = status
    val running = busy || current?.phase == SyncPhase.RUNNING
    ListGroup("Encrypted Sync", if (syncing) "Syncing…" else work.notice ?: current?.text) {
        if (current == null) {
            button(if (busy) "Checking…" else "Retry", busy = busy) { load() }
        } else if (current.phase == SyncPhase.OFF) {
            field("Sync code", code, { code = it }, "From another device", secret = true)
            button(if (code.isBlank()) "Start New Sync" else "Join Sync", busy = busy) {
                perform("Could not start sync. Check the code and try again.") {
                    repository.startSync(code.trim().ifEmpty { null })
                    code = ""
                }
            }
        } else {
            val last = repository.lastSynced
            reading("Last synced", if (last == 0L) "Never" else DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT).format(Date(last)))
            if (computers.isEmpty()) reading("Pair a computer below", "")
            current.actionTitle?.let { title ->
                computers.forEach { computer ->
                    button("$title · ${computer.name}", busy = busy) {
                        perform("Could not sync. Try again.") {
                            syncing = true
                            status = repository.syncNow(computer.id)
                        }
                    }
                }
            }
            button(if (revealed == null) "Show Sync Code" else "Hide Sync Code", enabled = !running) {
                perform("Could not read the code. Try again.") {
                    revealed = if (revealed == null) repository.syncCode() else null
                }
            }
            revealed?.let { value -> row("Sync code") { SelectionContainer { Text(value) } } }
            danger("Stop Sync", "Stop syncing this device?", "Your notes and history stay here. Keep the code to join again.", "Stop", enabled = !running) {
                perform("Could not stop sync. Try again.") { repository.stopSync(); revealed = null }
            }
        }
    }
}
