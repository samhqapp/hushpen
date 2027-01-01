package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardType
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.VoiceModel
import com.mandalsuraj.hushpen.download.DownloadControl
import com.mandalsuraj.hushpen.download.DownloadFailure
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.download.Attempt
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.GroupScope
import com.mandalsuraj.hushpen.ui.IosSheet
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.ProgressRing
import com.mandalsuraj.hushpen.ui.ReadyMark
import com.mandalsuraj.hushpen.ui.TouchBox
import com.mandalsuraj.hushpen.ui.readable

private const val TOKENS_PAGE = "https://huggingface.co/settings/tokens"

/** The downloads of voice models and their extras. One that sits behind terms asks for a Hugging Face token first. */
@Stable
internal class VoiceDownloads(
    private val control: DownloadControl,
    status: State<DownloadStatus>,
    download: State<Map<String, DownloadState>>,
    hasToken: State<Boolean>,
    private val saveToken: suspend (String) -> Unit,
    private val beforeDownload: () -> Unit,
) {
    val status by status
    val download by download
    val hasToken by hasToken

    /** The model that waits for a token. */
    var asking by mutableStateOf<VoiceModel?>(null)
        private set

    /** Why Hugging Face did not take the saved token. */
    var refused by mutableStateOf<DownloadFailure?>(null)
        private set

    fun start(model: VoiceModel) {
        if (model.gated && !hasToken) ask(model, null) else begin(model)
    }

    fun begin(model: VoiceModel) {
        beforeDownload()
        control.start(model.id)
    }

    suspend fun save(token: String) = saveToken(token)

    fun ask(model: VoiceModel, why: DownloadFailure?) {
        asking = model
        refused = why
    }

    /** What was read in the sheet does not open it again. A failure that came meanwhile does. */
    fun close() {
        refused?.let { if (status.failureFor(it.modelId) === it) control.dismiss(it.modelId) }
        asking = null
        refused = null
    }

    fun cancel(id: String) = control.cancel(id)
}

@Composable
internal fun rememberVoiceDownloads(repository: PhoneRepository, downloads: DownloadControl, beforeDownload: () -> Unit): VoiceDownloads {
    val status = downloads.status.collectAsStateWithLifecycle()
    val download = repository.download.collectAsStateWithLifecycle()
    val hasToken = repository.hasModelToken.collectAsStateWithLifecycle()
    return remember { VoiceDownloads(downloads, status, download, hasToken, repository::setModelToken, beforeDownload) }
}

/** One model or extra: how far its download is, and what can be done with it. [onUse] is for a model that can be chosen. */
internal fun GroupScope.voiceModel(model: VoiceModel, loads: VoiceDownloads, inUse: Boolean = false, onUse: (() -> Unit)? = null) = row(model.name) {
    val download = loads.download[model.id] ?: DownloadState()
    val status = loads.status
    val queued = download.queued
    val loading = !queued && (download.modelId == model.id || model.id in status.active)
    val failure = status.failureFor(model.id)?.takeIf { !model.ready && !loading }
    val part = if (download.modelId == model.id && download.total > 0u && !download.verifying) download.done.toFloat() / download.total.toFloat() else null
    ListRow(
        model.name,
        Modifier.then(if (model.ready && !inUse && onUse != null) Modifier.clickable(role = Role.Button, onClick = onUse) else Modifier).testTag("voice.${model.id}"),
        detail = when {
            status.active[model.id] == Attempt.Offline -> "Waiting for a network connection"
            status.active[model.id] == Attempt.Retrying -> "Connection lost. Trying again"
            loading && download.verifying -> CHECKING_FILE
            part != null -> "Downloading ${sizeLabel(download.done)} of ${sizeLabel(download.total)}"
            loading -> "Starting the download"
            queued -> "Queued"
            failure != null -> "Download failed. ${readable(failure.message)}"
            else -> sizeLabel(model.bytes)
        },
    ) {
        when {
            loading || queued -> TouchBox("Cancel download", 32, onClick = { loads.cancel(model.id) }) { ProgressRing(part) }
            model.ready && onUse != null -> GlyphButton(R.drawable.f7_checkmark_circle_fill, if (inUse) "In use" else "Use ${model.name}", color = if (inUse) LocalIos.current.tint else LocalIos.current.tertiary, onClick = onUse)
            model.ready -> ReadyMark("Downloaded")
            else -> GlyphButton(R.drawable.f7_arrow_down_circle, "Download ${model.name}") { loads.start(model) }
        }
    }
}

/** The steps to a gated download. It opens when a token is missing, and again with the reason when Hugging Face refused one of [models]. */
@Composable
internal fun TokenSheet(loads: VoiceDownloads, models: List<VoiceModel>) {
    val failure = loads.status.failures.values.firstOrNull { it.needsAccess }
    val model = loads.asking
    LaunchedEffect(failure, model == null, models) {
        if (failure != null && model == null) models.firstOrNull { it.id == failure.modelId }?.let { loads.ask(it, failure) }
    }
    if (model == null) return
    val pages = LocalUriHandler.current
    val work = rememberWork("The token could not be saved.")
    var token by remember { mutableStateOf("") }
    fun browse(page: String) = work.run {
        // Android's own words for a phone without a browser help nobody.
        runCatching { pages.openUri(page) }.getOrElse { error("No browser could open $page.") }
    }
    IosSheet("Download ${model.name}", loads::close) { close ->
        Notices(listOfNotNull(work.notice ?: loads.refused?.message))
        ListGroup("1. Accept the Terms", "Sign in with a free Hugging Face account and accept the terms on the model's page.") {
            button("Open the Model's Page") { browse(model.sourcePage) }
        }
        ListGroup("2. Create a Token", "Create a token with Read access and copy it.") {
            button("Open Hugging Face Tokens") { browse(TOKENS_PAGE) }
        }
        ListGroup("3. Paste the Token", "It stays on this ${deviceKind()} and is sent only to Hugging Face.") {
            field(
                "Token", token, { token = it }, "Starts with hf_", secret = true,
                keyboard = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password), modifier = Modifier.testTag("token.field"),
            )
            // The saved token may be right and only the terms were not accepted yet.
            val saved = token.isBlank() && loads.hasToken
            button(if (saved) "Download with the Saved Token" else "Save and Download", enabled = saved || token.isNotBlank()) {
                work.run {
                    if (!saved) loads.save(token)
                    loads.begin(model)
                    close()
                }
            }
        }
    }
}
