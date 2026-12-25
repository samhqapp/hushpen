package com.mandalsuraj.hushpen.data

import android.content.SharedPreferences
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.core.OnlineEndpoint
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged

class OnlineStore(private val preferences: SharedPreferences) {
    fun read() = OnlinePrefs(
        enabled = preferences.getBoolean("enabled", false),
        baseUrl = preferences.getString("baseUrl", "").orEmpty(),
        apiKey = preferences.getString("apiKey", "").orEmpty(),
        speechModel = preferences.getString("speechModel", "").orEmpty(),
        cleanupModel = preferences.getString("cleanupModel", "").orEmpty(),
        useForSpeech = preferences.getBoolean("useForSpeech", false),
        useForCleanup = preferences.getBoolean("useForCleanup", false),
    )

    fun write(prefs: OnlinePrefs) = preferences.edit()
        .putBoolean("enabled", prefs.enabled)
        .putString("baseUrl", prefs.baseUrl)
        .putString("apiKey", prefs.apiKey)
        .putString("speechModel", prefs.speechModel)
        .putString("cleanupModel", prefs.cleanupModel)
        .putBoolean("useForSpeech", prefs.useForSpeech)
        .putBoolean("useForCleanup", prefs.useForCleanup)
        .commit()
}

fun OnlinePrefs.trimmed() = copy(baseUrl = baseUrl.trim(), apiKey = apiKey.trim(), speechModel = speechModel.trim(), cleanupModel = cleanupModel.trim())

fun OnlinePrefs.endpoint(model: String) = OnlineEndpoint(baseUrl, apiKey, model)

fun OnlinePrefs.speechEndpoint() = takeIf { enabled && useForSpeech && baseUrl.isNotBlank() && speechModel.isNotBlank() }?.endpoint(speechModel)

fun OnlinePrefs.cleanupEndpoint() = takeIf { enabled && useForCleanup && baseUrl.isNotBlank() && cleanupModel.isNotBlank() }?.endpoint(cleanupModel)

fun OnlinePrefs.missingModels(listed: List<String>) =
    if (listed.isEmpty()) emptyList() else listOf(speechModel, cleanupModel).filter { it.isNotBlank() && it !in listed }

/** AI Cleanup is on, but nothing the keyboard can use does it. Android's own model works only while the app is on screen, so it does not count. */
internal fun cleanupMissing(on: Boolean, models: List<Model>, chosen: String, remote: RemotePrefs, online: OnlinePrefs) =
    on && models.isNotEmpty() && models.none { it.id == chosen && it.status == ModelStatus.READY } && remote.cleanupDesktop() == null && online.cleanupEndpoint() == null

internal fun PhoneRepository.cleanupMissing() = cleanupMissing(cleanupEnabled.value, models.value, selectedCleanupModel.value, remote.value, online.value)

internal fun PhoneRepository.cleanupMissingChanges(): Flow<Boolean> =
    combine(cleanupEnabled, models, selectedCleanupModel, remote, online) { _, _, _, _, _ -> cleanupMissing() }.distinctUntilChanged()

data class RemotePrefs(val enabled: Boolean = false, val speech: String = "", val cleanup: String = "") {
    fun speechDesktop() = speech.takeIf { enabled && it.isNotEmpty() }
    fun cleanupDesktop() = cleanup.takeIf { enabled && it.isNotEmpty() }
    fun without(id: String) = copy(speech = if (speech == id) "" else speech, cleanup = if (cleanup == id) "" else cleanup)

    internal fun write(editor: SharedPreferences.Editor): SharedPreferences.Editor = editor
        .putBoolean("remote.enabled", enabled)
        .putString("remote.speech", speech)
        .putString("remote.cleanup", cleanup)

    companion object {
        internal fun read(preferences: SharedPreferences) = RemotePrefs(
            preferences.getBoolean("remote.enabled", false),
            preferences.getString("remote.speech", "").orEmpty(),
            preferences.getString("remote.cleanup", "").orEmpty(),
        )
    }
}
