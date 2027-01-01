package com.mandalsuraj.hushpen

import android.app.ActivityManager
import android.content.ContextWrapper
import android.os.Debug
import android.os.SystemClock
import android.util.Log
import androidx.test.platform.app.InstrumentationRegistry
import com.mandalsuraj.hushpen.core.LocalCleanup
import com.mandalsuraj.hushpen.core.Engine
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.core.SyncPhase
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelRepository
import com.mandalsuraj.hushpen.notes.Note
import com.mandalsuraj.hushpen.notes.NoteKind
import com.mandalsuraj.hushpen.notes.NoteState
import java.io.File
import java.io.RandomAccessFile
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

class PhoneModelsTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val data = File(context.filesDir, "hushpen")
    private val memory: ActivityManager.MemoryInfo
        get() = ActivityManager.MemoryInfo().also {
            context.getSystemService(ActivityManager::class.java).getMemoryInfo(it)
        }

    @Test(timeout = 240_000) fun s1MiniCleansWithTheDesktopPrompt() = cleanup("s1-mini")

    @Test fun speechMemory() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("speechMemory") == "true")
        val models = ModelRepository.withMemory(data.absolutePath, memory.totalMem.toULong())
            .models().filter { it.kind == ModelKind.SPEECH && it.status == ModelStatus.READY }
        assertTrue("Install a speech model before measuring.", models.isNotEmpty())
        val input = InstrumentationRegistry.getInstrumentation().context.assets.open("speech-short.wav").use { it.readBytes() }
        val wav = File.createTempFile("speech_memory", ".wav", context.cacheDir)
        fun fixture(seconds: Int) {
            // The bundled 16 kHz mono fixture has a LIST chunk before its PCM data.
            check(String(input, 70, 4, Charsets.US_ASCII) == "data")
            val size = seconds * 32000
            RandomAccessFile(wav, "rw").use { file ->
                file.setLength(0)
                file.write(input, 0, 78)
                file.seek(4)
                file.writeInt(Integer.reverseBytes(size + 70))
                file.seek(74)
                file.writeInt(Integer.reverseBytes(size))
                var remaining = size
                while (remaining > 0) {
                    val count = minOf(remaining, input.size - 78)
                    file.write(input, 78, count)
                    remaining -= count
                }
            }
        }
        fun measure(id: String, stage: String) {
            SystemClock.sleep(250)
            val rss = statusBytes("VmRSS")
            val mapped = File("/proc/self/smaps").useLines { lines ->
                var weights = false
                var bytes = 0L
                for (line in lines) {
                    val first = line.firstOrNull() ?: continue
                    if (first in '0'..'9' || first in 'a'..'f') {
                        weights = line.contains("/models/whisper/")
                    } else if (weights && line.startsWith("Rss:")) {
                        bytes += line.substringAfter(':').trim().substringBefore(' ').toLong() * 1024
                    }
                }
                bytes
            }
            Log.i("SpeechMemory", "model=$id stage=$stage rss=$rss mapped=$mapped pss=${Debug.getPss() * 1024}")
        }
        val engine = Engine(data.absolutePath)
        try {
            for (model in models) {
                engine.load(model.id)
                measure(model.id, "loaded")
                val lengths = listOf(5, 60, 1800) + List(10) { 15 } + List(50) { 5 }
                lengths.forEachIndexed { index, seconds ->
                    if (index == 0 || seconds != lengths[index - 1]) fixture(seconds)
                    engine.transcribeWith(wav.absolutePath, null, null)
                    measure(model.id, "${seconds}s_$index")
                    if (index == 12) {
                        SystemClock.sleep(60000)
                        measure(model.id, "rest")
                    }
                }
            }
            if (models.size > 1) repeat(10) {
                val model = models[it % models.size]
                engine.load(model.id)
                measure(model.id, "switch_$it")
            }
        } finally {
            engine.shutdown()
            wav.delete()
        }
    }

    @Test fun syncNeedsAPairedComputerAndMirrorsOnlyFinishedNotes() = runBlocking {
        val folder = File(context.cacheDir, "sync_${UUID.randomUUID()}")
        val phone = PhoneRepository(object : ContextWrapper(context) {
            override fun getFilesDir(): File = folder
        })
        try {
            assertTrue(phone.syncCode() == null)
            phone.startSync(null)
            val code = checkNotNull(phone.syncCode())
            val note = Note("local", NoteKind.Voice, "Title", "Body", 1000)
            phone.saveNoteForSync(note.copy(state = NoteState.Recording), 1000)
            assertTrue(phone.syncedNotes().isEmpty())
            phone.saveNoteForSync(note, 2000)
            assertEquals(SyncPhase.CHOOSE_COMPUTER, phone.syncNow("unknown").phase)
            assertEquals(SyncPhase.CHOOSE_COMPUTER, phone.syncStatus().phase)
            phone.stopSync()
            assertEquals(SyncPhase.OFF, phone.syncStatus().phase)
            assertTrue(phone.syncCode() == null)
            phone.startSync(code.lowercase())
            assertTrue(phone.syncCode() == code)
            val saved = phone.syncedNotes().single()
            assertEquals(note.text, saved.body)
            assertEquals(2000L, saved.updatedMs)
            phone.deleteNoteForSync(saved.id)
            assertTrue(phone.syncedNotes().isEmpty())
        } finally {
            phone.shutdown()
            folder.deleteRecursively()
        }
    }

    @Test fun catalogUsesThePhonesPhysicalMemoryWithoutModelFixtures() {
        val capacity = memory.totalMem.toULong()
        val catalog = ModelRepository.withMemory(data.absolutePath, capacity)
        val models = catalog.models()
        val ids = models.map { it.id }
        val speech = listOf(
            "base-q5_1", "tdt_ctc-110m-q8_0", "small-q5_1", "parakeet-v3-q4_k",
            "cohere-transcribe-2-nano-q8_0", "nemotron-labs-unified-asr-0.6b-q8_0",
        )
        speech.forEach { id ->
            val peak = ModelRepository.withMemory(data.absolutePath, ULong.MAX_VALUE).facts(id)!!.ramPeakBytes
            assertEquals(id, capacity >= peak * 3uL, ids.contains(id))
        }
        if (capacity >= 5_000_000_000uL) assertEquals(speech + listOf("system", "kirinki-edit-14m", "s1-mini"), ids.filterNot { it.startsWith(TINY_ASR) })
        assertEquals(capacity >= 4_000_000_000uL, ids.contains("s1-mini"))
        assertFalse(ids.contains("qwen3.5-2b"))
        assertFalse(ids.contains("cohere-transcribe-2-q4_k"))
        fun recommended() = catalog.models().single { it.kind == ModelKind.SPEECH && it.recommended }.id
        assertEquals("tinyasr-en", recommended())
        catalog.setLanguages(listOf("hi-IN", "en-IN"))
        assertTrue(recommended().startsWith(TINY_ASR))
        assertTrue(catalog.facts(recommended())!!.languages.any { it.code == "hi" })
        assertEquals(listOf("en"), catalog.facts("tdt_ctc-110m-q8_0")!!.languages.map { it.code })
    }

    @Test(timeout = 60_000) fun selectionsAndDisabledCleanupSurviveRepositoryRestart() = runBlocking {
        requireModelFixtures(6_000_000_000)
        val preferences = context.getSharedPreferences("phone", android.content.Context.MODE_PRIVATE)
        val savedSpeech = preferences.getString("speechModel", null)
        val savedCleanup = preferences.getString("cleanupModel", null)
        val savedEnabled = preferences.getBoolean("cleanup", false)
        val first = PhoneRepository(context)
        val repositories = mutableListOf<PhoneRepository>()
        try {
            first.initialize()
            repositories += first
            assertTrue(first.verify("small-q5_1"))
            assertTrue(first.verify("s1-mini"))
            first.selectModel("small-q5_1")
            first.selectModel("s1-mini")
            assertEquals("small-q5_1", first.selectedModel.value)
            assertEquals("s1-mini", first.selectedCleanupModel.value)
            first.setCleanup(false)
            val expected = first.cleanup("um this is a test")
            assertEquals("This is a test.", expected)

            val restarted = PhoneRepository(context)
            repositories += restarted
            restarted.initialize()
            assertEquals("small-q5_1", restarted.selectedModel.value)
            assertEquals("s1-mini", restarted.selectedCleanupModel.value)
            assertFalse(restarted.cleanupEnabled.value)
            assertEquals(expected, restarted.cleanup("um this is a test"))
        } finally {
            repositories.forEach { it.shutdown() }
            assertTrue(preferences.edit().apply {
                if (savedSpeech == null) remove("speechModel") else putString("speechModel", savedSpeech)
                if (savedCleanup == null) remove("cleanupModel") else putString("cleanupModel", savedCleanup)
                putBoolean("cleanup", savedEnabled)
            }.commit())
        }
    }

    private fun cleanup(id: String) {
        requireModelFixtures(4_000_000_000)
        val capacity = InstrumentationRegistry.getArguments().getString("catalogMemoryBytes")
            ?.toULong() ?: memory.totalMem.toULong()
        val catalog = ModelRepository.withMemory(data.absolutePath, capacity)
        assertTrue("Stage the pinned $id fixture before running this test.", catalog.verify(id))
        val cleanup = LocalCleanup(data.absolutePath, capacity)
        try {
            cleanup.setModel(id)
            cleanup.setMemoryBudget(memory.availMem.toULong())
            assertTrue("The emulator has too little free memory for $id.", cleanup.available())
            measure(id) {
                val result = cleanup.clean("this is a test", "general")
                assertEquals("The real cleanup model must run.", "used", result.outcome)
                assertEquals("This is a test.", result.text)
            }
        } finally {
            cleanup.shutdown()
        }
    }

    private fun requireModelFixtures(minimumMemory: Long) {
        assumeTrue("Enable staged model tests with -e phoneModelFixtures true.",
            InstrumentationRegistry.getArguments().getString("phoneModelFixtures") == "true")
        assumeTrue("This phone has too little physical RAM for this model.", memory.totalMem >= minimumMemory)
    }

    private fun measure(name: String, action: () -> Unit) {
        val baseline = statusBytes("VmRSS")
        val peak = AtomicLong(baseline)
        val samples = Executors.newSingleThreadScheduledExecutor()
        samples.scheduleAtFixedRate({
            peak.accumulateAndGet(statusBytes("VmRSS")) { current, sample -> maxOf(current, sample) }
        }, 0, 25, TimeUnit.MILLISECONDS)
        val start = SystemClock.elapsedRealtime()
        try {
            action()
        } finally {
            val elapsed = SystemClock.elapsedRealtime() - start
            samples.shutdownNow()
            assertTrue("Memory sampling must stop.", samples.awaitTermination(5, TimeUnit.SECONDS))
            val pss = Debug.MemoryInfo().also { Debug.getMemoryInfo(it) }.totalPss.toLong() * 1024
            val gate = InstrumentationRegistry.getArguments().getString("catalogMemoryBytes") ?: memory.totalMem.toString()
            val report = "model=$name elapsed_ms=$elapsed baseline_rss_bytes=$baseline peak_rss_bytes=${peak.get()} process_hwm_bytes=${statusBytes("VmHWM")} final_pss_bytes=$pss physical_memory_bytes=${memory.totalMem} catalog_memory_bytes=$gate"
            Log.i("PhoneModelsTest", report)
            InstrumentationRegistry.getInstrumentation().sendStatus(0, android.os.Bundle().apply {
                putString("stream", "PHONE_MODEL_MEASUREMENT $report\n")
            })
        }
    }

    private fun statusBytes(field: String): Long = File("/proc/self/status").useLines { lines ->
        val value = checkNotNull(lines.firstOrNull { it.startsWith("$field:") }) {
            "Missing $field memory counter."
        }
        value.substringAfter(':').trim().substringBefore(' ').toLong() * 1024
    }
}
