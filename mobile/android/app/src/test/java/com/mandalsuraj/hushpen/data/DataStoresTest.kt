package com.mandalsuraj.hushpen.data

import com.mandalsuraj.hushpen.DictationPrefs
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.ime.FakePreferences
import java.io.File
import java.nio.file.Files
import java.security.ProviderException
import javax.crypto.KeyGenerator
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class DataStoresTest {
    private val builtIns = listOf(CleanupPreset("general", "General", "Tidy it.", true), CleanupPreset("email", "Email", "Write an email.", true))

    private fun presets(preferences: FakePreferences = FakePreferences()) = PresetStore(preferences, builtIns) { it.isNotBlank() && it.length <= PresetStore.PromptLimit }

    @Test
    fun builtInPresetsKeepEditsAndReset() {
        val preferences = FakePreferences()
        val store = presets(preferences)
        assertEquals(builtIns, store.list())
        assertEquals(PresetPlan("email", ""), store.plan("email"))
        store.save(builtIns[1].copy(prompt = " Short and polite. "))
        assertEquals("Short and polite.", presets(preferences).list()[1].prompt)
        assertEquals(PresetPlan("email", "Short and polite."), store.plan("email"))
        store.delete("email")
        assertEquals(builtIns, store.list())
    }

    @Test
    fun customPresetsAreStoredEditedAndDeleted() {
        val preferences = FakePreferences()
        val store = presets(preferences)
        val saved = store.save(CleanupPreset("", " Standup ", "Bullet points.", false))
        assertEquals("Standup", saved.name)
        assertFalse(saved.builtIn)
        assertEquals(PresetPlan("general", "Bullet points."), presets(preferences).plan(saved.id))
        store.save(saved.copy(name = "Daily", prompt = "Three bullets."))
        assertEquals(listOf("General", "Email", "Daily"), store.list().map { it.name })
        store.delete(saved.id)
        assertEquals(builtIns, store.list())
        assertEquals(PresetPlan("general", ""), store.plan(saved.id))
        assertThrows(IllegalArgumentException::class.java) { store.save(CleanupPreset("", "", "Prompt.", false)) }
        assertThrows(IllegalArgumentException::class.java) { store.save(CleanupPreset("", "Name", " ", false)) }
    }

    @Test
    fun dictationPrefsKeepACustomPresetId() {
        val preferences = FakePreferences()
        DictationPrefs(profile = "custom-1").write(preferences.edit()).commit()
        assertEquals("custom-1", DictationPrefs.read(preferences).profile)
    }

    @Test
    fun onlineRoutesNeedTheSwitchAddressAndModel() {
        val preferences = FakePreferences()
        val store = OnlineStore(preferences)
        assertEquals(OnlinePrefs(), store.read())
        val prefs = OnlinePrefs(true, " https://api.example.com/v1 ", " key ", "whisper-1", "", useForSpeech = true, useForCleanup = true).trimmed()
        assertTrue(store.write(prefs))
        assertEquals(prefs, store.read())
        assertEquals("whisper-1", prefs.speechEndpoint()?.model)
        assertEquals("https://api.example.com/v1", prefs.speechEndpoint()?.baseUrl)
        assertNull(prefs.cleanupEndpoint())
        assertNull(prefs.copy(enabled = false).speechEndpoint())
        assertNull(prefs.copy(useForSpeech = false).speechEndpoint())
        assertEquals(listOf("whisper-1"), prefs.missingModels(listOf("gpt-4o-mini")))
        assertEquals(emptyList<String>(), prefs.missingModels(emptyList()))
    }

    @Test
    fun theModelTokenStaysOutOfTheOnlineSettings() {
        val key = KeyGenerator.getInstance("AES").generateKey()
        val preferences = FakePreferences()
        val store = OnlineStore(preferences) { key }
        assertEquals("", store.modelToken())
        assertFalse(store.hasModelToken())
        assertTrue(store.writeModelToken(" hf_test\n"))
        assertEquals("hf_test", store.modelToken())
        assertTrue(store.hasModelToken())
        assertFalse("It is encrypted.", "hf_test" in preferences.all.toString())
        assertFalse("hf_test" in store.read().toString())
        assertTrue(store.write(OnlinePrefs(apiKey = "key")))
        assertEquals("Other settings leave it alone.", "hf_test", store.modelToken())
        assertTrue(store.writeModelToken(""))
        assertEquals("", store.modelToken())
        assertFalse(store.hasModelToken())
        assertEquals("key", store.read().apiKey)
    }

    @Test
    fun aTokenThatCannotBeOpenedOrSavedIsNoToken() {
        val preferences = FakePreferences()
        assertTrue(OnlineStore(preferences) { KeyGenerator.getInstance("AES").generateKey() }.writeModelToken("hf_test"))
        assertEquals("Another key", "", OnlineStore(preferences) { KeyGenerator.getInstance("AES").generateKey() }.modelToken())
        val broken = OnlineStore(preferences) { throw ProviderException("No Keystore") }
        assertEquals("", broken.modelToken())
        assertFalse(broken.writeModelToken("hf_new"))
        preferences.edit().putString("modelToken", "hf_plain").commit()
        assertEquals("Not encrypted", "", OnlineStore(preferences) { KeyGenerator.getInstance("AES").generateKey() }.modelToken())
    }

    @Test
    fun remoteRoutesFollowTheSwitchAndForgetADesktop() {
        val preferences = FakePreferences()
        val prefs = RemotePrefs(true, "a", "b")
        prefs.write(preferences.edit()).commit()
        assertEquals(prefs, RemotePrefs.read(preferences))
        assertEquals("a", prefs.speechDesktop())
        assertNull(prefs.copy(enabled = false).cleanupDesktop())
        assertEquals(RemotePrefs(true, "", "b"), prefs.without("a"))
    }

    @Test
    fun readAloudPrefsRoundTrip() {
        val preferences = FakePreferences()
        assertEquals(ReadAloudPrefs(), ReadAloudPrefs.read(preferences))
        ReadAloudPrefs("chatterbox-nano", "", 1.25f).write(preferences.edit()).commit()
        assertEquals(ReadAloudPrefs("chatterbox-nano", "", 1.25f), ReadAloudPrefs.read(preferences))
    }

    @Test
    fun aDownloadedVoiceModelReplacesOneThatIsNotThere() {
        val prefs = ReadAloudPrefs("a", "a-voice", 1.25f)
        assertEquals(prefs, prefs.among(emptyList()))
        assertEquals(prefs, prefs.among(listOf("b", "a")))
        assertEquals(ReadAloudPrefs("b", "", 1.25f), prefs.among(listOf("b")))
    }

    @Test
    fun cleanupIsMissingOnlyWhileNothingCanDoIt() {
        fun model(status: ModelStatus) = listOf(Model("c", "Cleanup", ModelKind.CLEANUP, 1uL, true, status))
        val missing = model(ModelStatus.MISSING)
        assertTrue(cleanupMissing(true, missing, "c", RemotePrefs(), OnlinePrefs()))
        assertFalse(cleanupMissing(false, missing, "c", RemotePrefs(), OnlinePrefs()))
        assertFalse("The list is not loaded yet.", cleanupMissing(true, emptyList(), "c", RemotePrefs(), OnlinePrefs()))
        assertFalse(cleanupMissing(true, model(ModelStatus.READY), "c", RemotePrefs(), OnlinePrefs()))
        assertFalse(cleanupMissing(true, missing, "c", RemotePrefs(true, "", "desk"), OnlinePrefs()))
        assertFalse(cleanupMissing(true, missing, "c", RemotePrefs(), OnlinePrefs(true, "https://api.example.com/v1", "", "", "gpt", useForCleanup = true)))
    }

    @Test
    fun resamplerHalvesDoublesAndMixesChannels() {
        fun run(rate: Int, channels: Int, input: FloatArray): List<Short> {
            val out = mutableListOf<Short>()
            MonoResampler(rate, channels).push(input, input.size) { out += it }
            return out
        }
        assertEquals(1_600, run(32_000, 1, FloatArray(3_200) { 0.5f }).size)
        assertEquals(1_600, run(16_000, 2, FloatArray(3_200) { 0.25f }).size)
        val doubled = run(8_000, 1, FloatArray(800) { 0.5f })
        assertTrue(doubled.size in 1_598..1_600)
        assertTrue(doubled.all { it in 16_382..16_384 })
        assertEquals(listOf<Short>(0, 0), run(16_000, 2, floatArrayOf(1f, -1f, 0.5f, -0.5f)))
        assertEquals(44, AudioDecoder.wavHeader(32_000).size)
    }

    @Test
    fun storageListsSizesAndDeletesOnlyKnownItems() {
        val root = Files.createTempDirectory("hushpen-storage").toFile()
        try {
            val files = File(root, "files")
            val cache = File(root, "cache")
            val data = File(files, "hushpen")
            fun write(file: File, bytes: Int, modified: Long = 1_000) = file.apply {
                parentFile?.mkdirs()
                writeBytes(ByteArray(bytes))
                setLastModified(modified)
            }
            write(File(data, "history/history.db"), 100)
            write(File(data, "models/tts/kokoro-82m-int8/model.int8.onnx"), 700)
            write(File(data, "cache/downloads/a.download"), 50)
            write(File(data, "cache/resources/vad.bin"), 5)
            write(File(files, "clipboard/clipboard.db"), 30)
            val old = write(File(cache, "dictation/old.wav"), 40)
            val fresh = write(File(cache, "dictation/new.wav"), 60, 10_000_000)
            write(File(cache, "other/tmp.bin"), 7)
            val scanner = StorageScanner(files, cache, data) { 10_000_000 }
            val items = scanner.items(listOf(StorageItem("model:tiny", "model", "Tiny", 1_000, 5)))
            assertEquals(StorageUsage(1_700, 100, 100, 57, 30), scanner.usage(items))
            assertTrue(items.none { it.bytes == 0L })
            assertEquals("Kokoro 82M", scanner.items(emptyList(), mapOf("kokoro-82m-int8" to "Kokoro 82M")).single { it.kind == "voice" }.name)
            assertTrue(scanner.delete("audio:dictation/old.wav"))
            assertFalse(old.exists())
            assertFalse(scanner.delete("audio:dictation/new.wav"))
            assertTrue(fresh.exists())
            assertTrue(scanner.delete("audio:dictation/../../files/clipboard/clipboard.db"))
            assertTrue(File(files, "clipboard/clipboard.db").exists())
            assertFalse(scanner.delete("voice:.."))
            assertFalse(scanner.delete("model:tiny"))
            assertTrue(scanner.delete("cache:downloads"))
            assertTrue(scanner.delete(StorageScanner.OtherCacheId))
            assertTrue(scanner.delete("voice:kokoro-82m-int8"))
            assertTrue(File(data, "cache/resources/vad.bin").exists())
            assertEquals(StorageUsage(1_000, 100, 60, 0, 30), scanner.usage(scanner.items(listOf(StorageItem("model:tiny", "model", "Tiny", 1_000, 5)))))
        } finally {
            root.deleteRecursively()
        }
    }
}
