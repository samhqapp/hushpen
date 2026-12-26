package com.mandalsuraj.hushpen.ime

import android.Manifest
import android.app.Application
import android.media.AudioRecord
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowAudioRecord

/** The real recorder with a made-up sound: it is heard only while Android records. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class MicrophonePauseTest {
    @get:Rule val folder = TemporaryFolder()
    private val app: Application = RuntimeEnvironment.getApplication()
    private val microphone = Microphone(app)
    private val file by lazy { File(folder.root, "note.wav") }
    @Volatile private var sound: Byte = 1
    @Volatile private var failure: Throwable? = null

    @Before fun sound() {
        shadowOf(app).grantPermissions(Manifest.permission.RECORD_AUDIO)
        ShadowAudioRecord.setSourceProvider { record ->
            object : ShadowAudioRecord.AudioRecordSource {
                override fun readInByteArray(audioData: ByteArray, offsetInBytes: Int, sizeInBytes: Int, isBlocking: Boolean): Int {
                    Thread.sleep(2)
                    if (record.recordingState != AudioRecord.RECORDSTATE_RECORDING) return 0
                    audioData.fill(sound, offsetInBytes, offsetInBytes + sizeInBytes)
                    return sizeInBytes
                }
            }
        }
    }

    @After fun reset() = ShadowAudioRecord.clearSource()

    private fun start() = runBlocking { microphone.start(file, 10_000_000, lasting = true) { failure = it } }

    private fun waitForMore() {
        val before = file.length()
        val end = System.currentTimeMillis() + 5_000
        while (file.length() <= before + 5_000) {
            check(System.currentTimeMillis() < end) { "No more sound came: ${file.length()} bytes." }
            Thread.sleep(5)
        }
    }

    @Test fun aPauseHearsNothingAndTheSameFileGoesOn() = runBlocking {
        start()
        waitForMore()
        microphone.pause()
        val before = file.length()
        sound = 2
        Thread.sleep(100)
        assertEquals("nothing is written in a pause", before, file.length())
        assertEquals(0f, microphone.level.value, 0f)
        sound = 3
        microphone.unpause()
        waitForMore()
        microphone.stop()
        assertNull(failure)
        val bytes = file.readBytes()
        assertEquals("the header counts both parts", bytes.size - 44, ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).getInt(40))
        assertEquals("no sound of the pause", setOf<Byte>(1, 3), bytes.drop(44).toSet())
        assertTrue(bytes.drop(44).take((before - 44).toInt()).all { it == 1.toByte() })
    }

    @Test fun quickPausesDoNotHoldAnythingUp() = runBlocking {
        start()
        val began = System.currentTimeMillis()
        repeat(20) {
            microphone.pause()
            microphone.unpause()
        }
        microphone.pause()
        microphone.pause()
        microphone.stop()
        val took = System.currentTimeMillis() - began
        assertTrue("$took ms", took < 4_000)
        assertNull(failure)
        assertTrue(file.length() >= 44)
    }
}
