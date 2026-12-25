package com.mandalsuraj.hushpen.data

import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.core.OnlineEndpoint
import java.security.KeyStore
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** [key] encrypts the token. A test gives its own, because only a device has the Android Keystore. */
class OnlineStore(private val preferences: SharedPreferences, private val key: () -> SecretKey = ::keystoreKey) {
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

    fun hasModelToken() = sealedToken().isNotEmpty()

    /**
     * The person's Hugging Face token, for models that sit behind terms. It is kept encrypted, and [read] leaves it out.
     * Empty when the Keystore cannot open it any more, so the app asks for it again.
     */
    fun modelToken(): String {
        val sealed = sealedToken().ifEmpty { return "" }
        return try {
            val bytes = Base64.getDecoder().decode(sealed)
            val cipher = Cipher.getInstance(TokenCipher)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, IvBytes))
            String(cipher.doFinal(bytes, IvBytes, bytes.size - IvBytes))
        } catch (_: Exception) { // The Keystore throws checked and unchecked ones.
            ""
        }
    }

    /** False when the token could not be saved. */
    fun writeModelToken(token: String): Boolean {
        val plain = token.trim().ifEmpty { return preferences.edit().remove("modelToken").commit() }
        val sealed = try {
            val cipher = Cipher.getInstance(TokenCipher)
            cipher.init(Cipher.ENCRYPT_MODE, key())
            Base64.getEncoder().encodeToString(cipher.iv + cipher.doFinal(plain.toByteArray()))
        } catch (_: Exception) {
            return false
        }
        return preferences.edit().putString("modelToken", sealed).commit()
    }

    private fun sealedToken() = preferences.getString("modelToken", "").orEmpty()
}

private const val TokenCipher = "AES/GCM/NoPadding"
private const val IvBytes = 12

/** An AES key that never leaves the Android Keystore, made on first use. */
private fun keystoreKey(): SecretKey {
    val alias = "modelToken"
    (KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.getKey(alias, null) as? SecretKey)?.let { return it }
    val use = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(use) }.generateKey()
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
