package com.mandalsuraj.hushpen.ime

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityServiceInfo
import android.app.UiAutomation
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.PointF
import android.graphics.Rect
import android.media.AudioManager
import android.media.AudioRecord
import android.os.Build
import android.os.PersistableBundle
import android.os.SystemClock
import android.provider.Settings
import android.text.InputFilter
import android.text.InputType
import android.view.MotionEvent
import android.view.InputDevice
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import androidx.compose.ui.platform.ComposeView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.lifecycle.ViewModelStore
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.core.Gif
import com.mandalsuraj.hushpen.core.GifFile
import com.mandalsuraj.hushpen.core.GifPage
import com.mandalsuraj.hushpen.core.GifSearchInterface
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardProvider
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardStore
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.Base64
import java.util.concurrent.CopyOnWriteArrayList

@RunWith(AndroidJUnit4::class)
class KeyboardSmokeTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val app = ApplicationProvider.getApplicationContext<PhoneApplication>()

    @Test fun microphoneWritesARealCaptureWav() {
        enableKeyboard()
        openEditor().use {
            val file = File.createTempFile("microphone-", ".wav", app.cacheDir)
            val microphone = Microphone(app)
            val failure = java.util.concurrent.atomic.AtomicReference<Throwable>()
            try {
                runBlocking {
                    microphone.start(file, 16_000 * 2 * 5L) { failure.set(it) }
                    kotlinx.coroutines.delay(500)
                    microphone.stop()
                }
                assertEquals(null, failure.get())
                assertTrue("AudioRecord must write PCM samples.", file.length() > 44)
                file.inputStream().use { stream ->
                    val header = ByteArray(4)
                    assertEquals(4, stream.read(header))
                    assertEquals("RIFF", String(header, Charsets.US_ASCII))
                }
            } finally {
                runBlocking { microphone.stop() }
                microphone.close { file.delete() }
            }
        }
    }

    /** The keyboard can close in the moment in which the microphone opens. */
    @Test fun aStopRightBehindAStartLeavesNoMicrophoneOn() {
        enableKeyboard()
        openEditor().use {
            val file = File.createTempFile("microphone-", ".wav", app.cacheDir)
            val microphone = Microphone(app)
            val recordings = app.getSystemService(AudioManager::class.java)
            try {
                // Several times, because the first round is slowed down by code that is loaded only then.
                repeat(8) {
                    runBlocking(Dispatchers.Main) {
                        val start = launch(start = CoroutineStart.UNDISPATCHED) { microphone.start(file, 16_000 * 2 * 5L) {} }
                        microphone.stop()
                        start.join()
                    }
                }
                waitFor("a microphone that is off", 3_000) { recordings.activeRecordingConfigurations.isEmpty() }
            } finally {
                runBlocking { microphone.stop() }
                microphone.close { file.delete() }
            }
        }
    }

    @Test fun theMicrophoneKeepsItsSoundWhileNobodyReadsIt() {
        enableKeyboard()
        openEditor().use {
            val record = Microphone.open(app)
            try {
                record.startRecording()
                SystemClock.sleep(2_000)
                val sound = ByteArray(Microphone.SAMPLE_RATE * 2 * 3)
                val kept = record.read(sound, 0, sound.size, AudioRecord.READ_NON_BLOCKING) * 1000L / (Microphone.SAMPLE_RATE * 2)
                assertTrue("Android kept $kept ms of 2000 ms.", kept > 1_700)
            } finally {
                record.stop()
                record.release()
            }
        }
    }

    @Test fun keyboardTypesAndDeletesThroughTheInputConnection() {
        enableKeyboard()
        openEditor().use { scenario ->
            click("h")
            click("i")
            click("Space")
            click("Shift")
            click("A")
            expectText(scenario, "hi A")
            click("Backspace")
            click("Symbols")
            click("1")
            click("Return")
            expectText(scenario, "hi 1\n")
            click("Backspace")
            click("Space")
            expectText(scenario, "hi 1 ")
            assertTrue("A space after a number brings the letters back.", reveal("g").isVisibleToUser)
            click("Backspace")
            expectText(scenario, "hi 1")
            scenario.onActivity { it.editor.setText("abcdefghij"); it.editor.setSelection(10) }
            hold("Backspace", 850)
            scenario.onActivity { assertTrue("Holding Backspace must repeat.", it.editor.text.length < 9) }
        }
    }

    /** The field refuses the emoji, so the letter before it is what one delete takes. */
    @Test fun aFullFieldLosesOneLetterWithOneBackspace() {
        enableKeyboard()
        openEditor().use { scenario ->
            scenario.onActivity { it.editor.filters = arrayOf(InputFilter.LengthFilter(4)) }
            "abcd".forEach { click("$it") }
            click("Emoji")
            click("grinning face")
            click("Backspace")
            expectText(scenario, "abc")
        }
    }

    @Test fun aSelectedPasswordIsNotReadAloud() {
        enableKeyboard()
        openEditor().use { scenario ->
            fun select(password: Boolean) {
                scenario.onActivity { activity ->
                    activity.editor.inputType = InputType.TYPE_CLASS_TEXT or if (password) InputType.TYPE_TEXT_VARIATION_PASSWORD else 0
                    activity.editor.setText("secret")
                    activity.editor.selectAll()
                    activity.getSystemService(InputMethodManager::class.java).restartInput(activity.editor)
                }
            }
            select(password = false)
            click("Keyboard settings")
            waitFor("a tool that reads other text aloud") { find("Read Aloud")?.isEnabled == true }
            select(password = true)
            waitFor("a password field") { pill("Off in password fields") }
            assertEquals("A password stays with its app.", false, find("Read Aloud")?.isEnabled)
        }
    }

    @Test fun keyboardHonorsEditorActionAndDeletesWholeCodePoints() {
        enableKeyboard()
        openEditor().use { scenario ->
            scenario.onActivity { activity ->
                activity.editor.setSingleLine(true)
                activity.editor.setText("hello 🌍")
                activity.editor.setSelection(activity.editor.text.length)
                activity.editor.imeOptions = EditorInfo.IME_ACTION_DONE
                activity.getSystemService(InputMethodManager::class.java).restartInput(activity.editor)
            }
            click("Backspace")
            expectText(scenario, "hello ")
            click("Done")
            waitFor("Done editor action") {
                var action: Int? = null
                scenario.onActivity { action = it.editorAction }
                action == EditorInfo.IME_ACTION_DONE
            }
            expectText(scenario, "hello ")
            scenario.onActivity { activity ->
                activity.editor.setImeActionLabel("Send", 42)
                activity.getSystemService(InputMethodManager::class.java).restartInput(activity.editor)
            }
            instrumentation.waitForIdleSync()
            click("Send")
            waitFor("custom Send editor action") {
                var action: Int? = null
                scenario.onActivity { action = it.editorAction }
                action == 42
            }
            expectText(scenario, "hello ")
        }
    }

    @Test fun recentEmojiSurviveSavingAndIgnoreBadData() {
        val recent = listOf("❤️", "🐻‍❄️", ":)")
        assertEquals(recent, RecentEmoji.decode(RecentEmoji.encode(recent)))
        assertEquals(emptyList<String>(), RecentEmoji.decode(null))
        assertEquals(emptyList<String>(), RecentEmoji.decode("not json"))
        assertEquals(listOf("a"), RecentEmoji.decode("""["a", 3, null, " ", "a"]"""))
    }

    /** Opens the test page and waits for a keyboard that stands still. */
    private fun openEditor(): ActivityScenario<ImeTestActivity> = ActivityScenario.launch(ImeTestActivity::class.java).also { scenario ->
        waitFor("a keyboard that stands still") {
            var up = false
            scenario.onActivity { up = it.keyboardUp }
            up
        }
    }

    /** Whether the voice pill tells TalkBack this state. Android 10 has no function of its own for it. */
    private fun pill(says: String) = nodes("Voice").any { AccessibilityNodeInfoCompat.wrap(it).stateDescription?.toString() == says }

    private fun withPrefs(change: (KeyboardPrefs) -> KeyboardPrefs, test: () -> Unit) {
        val saved = app.repository.keyboardPrefs.value
        try {
            runBlocking { app.repository.updateKeyboard(change) }
            test()
        } finally {
            runBlocking { app.repository.updateKeyboard { saved } }
        }
    }

    private fun withRecentEmoji(recent: List<String>, test: () -> Unit) {
        fun replace(next: List<String>) = runBlocking {
            app.repository.clearRecentEmoji()
            next.reversed().forEach { app.repository.useEmoji(it) }
        }
        val saved = app.repository.recentEmoji.value
        try {
            replace(recent)
            test()
        } finally {
            replace(saved)
        }
    }

    @Test fun aPasswordFieldNeitherShowsNorSavesRecentEmoji() = withRecentEmoji(listOf("🎉")) {
        enableKeyboard()
        openEditor().use { scenario ->
            scenario.onActivity { activity ->
                activity.editor.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
                activity.getSystemService(InputMethodManager::class.java).restartInput(activity.editor)
            }
            waitFor("a password field") { pill("Off in password fields") }
            click("Emoji")
            click("grinning face")
            expectText(scenario, "😀")
            assertTrue("Recent emoji must stay hidden.", nodes("Recently Used").isEmpty())
            assertEquals(listOf("🎉"), app.repository.recentEmoji.value)
            assertEquals(listOf("🎉"), PhoneRepository(app).recentEmoji.value)
        }
    }

    @Test fun spaceKeepsFiveLettersBesideTheVoiceKey() {
        enableKeyboard()
        openEditor().use { scenario ->
            reveal("Voice key")
            fun bounds(label: String) = Rect().also { nodes(label).first().getBoundsInScreen(it) }
            // Android reports a narrow key 48 dp wide, less what the next key covers. That moves the middle of a letter,
            // but of each one alike, and not that of the wider keys below.
            val letter = (bounds("n").exactCenterX() - bounds("z").exactCenterX()) / 5
            fun letters(from: String, to: String) = (bounds(to).exactCenterX() - bounds(from).exactCenterX()) / letter
            assertEquals("Space is five letters wide, and the voice key one and a quarter.", 3.125f, letters("Space", "Voice key"), .03f)
            assertEquals("Return is as wide as the voice key.", 1.25f, letters("Voice key", "Return"), .03f)
            assertEquals("Emoji is as wide as 123.", 1.25f, letters("Symbols", "Emoji"), .03f)
            val grown = 12 * app.resources.displayMetrics.density / 2
            assertEquals("Space starts under the x.", bounds("x").left.toFloat(), bounds("Space").left.toFloat(), grown)
            assertEquals("Space ends under the n.", bounds("n").right.toFloat(), bounds("Space").right.toFloat(), grown)
            assertEquals("Return ends under delete.", bounds("Backspace").right, bounds("Return").right)
            val row = listOf("Symbols", "Emoji", "Space", "Voice key", "Return").map { center(nodes(it).first()).x }
            assertEquals("123, emoji, space, voice, return from left to right.", row.sorted(), row)
            scenario.onActivity { activity ->
                val screen = activity.window.decorView
                val bar = checkNotNull(ViewCompat.getRootWindowInsets(screen)).getInsets(WindowInsetsCompat.Type.navigationBars()).bottom
                assertTrue("The keys end above Android's own row.", bounds("Space").bottom <= screen.height - bar)
            }
        }
    }

    /** Android's own list says what became of each pulse, so one that it dropped shows up here. */
    @Test fun aKeyVibratesWhileAndroidsTouchVibrationIsOff() = withPrefs({ it.copy(haptics = true) }) {
        assumeTrue("This device has no vibration motor.", KeyFeedback.motor(app) != null)
        assumeTrue("Before Android 13 an app cannot say what a pulse is for.", Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU)
        fun pulses() = shell("dumpsys vibrator_manager").lines().filter { app.packageName in it && "played:" in it }.toSet()
        enableKeyboard()
        val touch = Settings.System.getInt(app.contentResolver, Settings.System.HAPTIC_FEEDBACK_ENABLED, 1)
        shell("settings put system haptic_feedback_enabled 0")
        try {
            openEditor().use {
                val key = reveal("h")
                val before = pulses()
                touch(key, 0)
                var mine = emptySet<String>()
                waitFor("Android to list the pulse") { mine = pulses() - before; mine.isNotEmpty() }
                assertTrue("Android dropped the pulse:\n${mine.joinToString("\n")}", mine.none { "ignored" in it })
            }
        } finally {
            shell("settings put system haptic_feedback_enabled $touch")
        }
    }

    /** With a hardware keyboard Android gives every window that comes up a focus, and one tool then looks pressed. */
    @Test fun nothingInTheKeyboardTakesTheFocus() {
        enableKeyboard()
        instrumentation.setInTouchMode(false)
        try {
            repeat(3) {
                openEditor().use {
                    // Android's own buttons are in the same window. Only our part of it counts.
                    val board = generateSequence(reveal("Keyboard settings")) { it.parent }.first { it.className == ComposeView::class.java.name }
                    SystemClock.sleep(500)
                    val focused = board.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
                    assertEquals("Nothing may have the focus.", null, focused?.let { "${it.contentDescription}" })
                }
            }
        } finally {
            instrumentation.setInTouchMode(true)
        }
    }

    @Test fun theGearChangesTheKeyboardWhileItStaysOpen() = withPrefs({ it.copy(numberRow = false) }) {
        enableKeyboard()
        openEditor().use { scenario ->
            var height = 0
            scenario.onActivity {
                height = it.keyboardHeights.max()
                it.keyboardHeights.clear()
            }
            click("Keyboard settings")
            reveal("Number Row")
            scenario.onActivity { assertEquals("The app behind stays where it is.", emptySet<Int>(), it.keyboardHeights - height) }
            click("Number Row")
            waitFor("the saved setting") { app.repository.keyboardPrefs.value.numberRow }
            click("Keyboard settings")
            click("7")
            click("h")
            expectText(scenario, "7h")
        }
    }

    @Test fun aClosedKeyboardOpensWithItsLettersInTheSameField() {
        enableKeyboard()
        openEditor().use { scenario ->
            val manager = app.getSystemService(InputMethodManager::class.java)
            fun closeAndOpen() {
                scenario.onActivity { manager.hideSoftInputFromWindow(it.editor.windowToken, 0) }
                waitFor("a hidden keyboard") { instrumentation.uiAutomation.windows.none { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD } }
                scenario.onActivity { manager.showSoftInput(it.editor, 0) }
                waitFor("the letters") { nodes("Voice key").isNotEmpty() }
            }
            click("Keyboard settings")
            reveal("Number Row")
            closeAndOpen()
            assertEquals(null, find("Number Row"))
            click("Emoji")
            click("Search Emoji")
            click("p")
            closeAndOpen()
            click("Emoji")
            reveal("Search Emoji")
        }
    }

    @Test fun allSettingsOpenTheAppColdAndWarmAndHideTheKeyboard() {
        enableKeyboard()
        openEditor().use { scenario ->
            fun openSettings() {
                click("Keyboard settings")
                click("All Keyboard Settings")
                waitFor("the keyboard settings screen") { find("Size and Layout", AccessibilityWindowInfo.TYPE_APPLICATION)?.isVisibleToUser == true }
                waitFor("a hidden keyboard") { instrumentation.uiAutomation.windows.none { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD } }
            }
            openSettings()
            scenario.onActivity { it.startActivity(Intent(it, ImeTestActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)) }
            openSettings()
        }
    }

    @Test fun rotationKeepsTheTextThePinsAndTyping() = withPrefs({ it.copy(pins = listOf(ToolbarItem.Clipboard)) }) {
        enableKeyboard()
        openEditor().use { scenario ->
            fun orientation(): Int {
                var value = 0
                scenario.onActivity { value = it.resources.configuration.orientation }
                return value
            }
            val before = orientation()
            try {
                click("h")
                expectText(scenario, "h")
                assertTrue(instrumentation.uiAutomation.setRotation(UiAutomation.ROTATION_FREEZE_90))
                waitFor("a rotated screen") { orientation() != before }
                click("i")
                expectText(scenario, "hi")
                assertTrue("The pin must survive rotation.", reveal("Clipboard").isVisibleToUser)
            } finally {
                straighten()
            }
        }
    }

    private fun straighten() {
        instrumentation.uiAutomation.setRotation(UiAutomation.ROTATION_FREEZE_0)
        instrumentation.uiAutomation.setRotation(UiAutomation.ROTATION_UNFREEZE)
        // Right after a turn the keyboard takes the field of the next test for this one.
        SystemClock.sleep(10_500)
    }

    @Test fun aTurnKeepsTheDictationAndTheOpenPage() = withPrefs({ it.copy(micMode = MicMode.TapOnly, autoStart = false, cue = false) }) {
        enableKeyboard()
        useSpeechModel()
        openEditor().use { scenario ->
            fun page(): ImeTestActivity {
                lateinit var page: ImeTestActivity
                scenario.onActivity { page = it }
                return page
            }
            fun turn(rotation: Int, late: Boolean) {
                val before = page()
                ImeTestActivity.late = late
                assertTrue(instrumentation.uiAutomation.setRotation(rotation))
                waitFor("the page built again") { page().let { it !== before && it.keyboardUp } }
                // Longer than a field gets to come back.
                SystemClock.sleep(5_500)
            }
            try {
                click("Voice")
                reveal("Dictation: listening")
                turn(UiAutomation.ROTATION_FREEZE_90, late = true)
                assertEquals("listening", phase())
                click("Voice")
                waitFor("the words", 450_000) { page().editor.text.isNotEmpty() }
                click("Emoji")
                reveal("Search Emoji")
                turn(UiAutomation.ROTATION_FREEZE_0, late = false)
                assertTrue("The emoji are still open.", find("Search Emoji") != null)
            } finally {
                ImeTestActivity.late = false
                straighten()
            }
        }
    }

    /** Downloads the cleanup model when it is missing. */
    @Test fun aTurnKeepsTheCleanupOfSelectedText() = withPrefs({ it.copy(pins = listOf(ToolbarItem.Presets, ToolbarItem.Undo)) }) {
        enableKeyboard()
        // Multi-part rotation needs a generative model that rewrites grammar and stays in flight across the turn.
        withCleanupModel("s1-mini") {
            val written = List(4) { "i has went to the store yesterday and buyed three apple" }.joinToString("\n\n")
            openEditor().use { scenario ->
                fun page(): ImeTestActivity {
                    lateinit var page: ImeTestActivity
                    scenario.onActivity { page = it }
                    return page
                }
                try {
                    scenario.onActivity { it.editor.setText(written); it.editor.selectAll() }
                    click("Keyboard settings")
                    click("Clean Up Selected Text")
                    waitFor("the first part") { pill("Cleaning up, 1 of 4") }
                    assertTrue("Quick Settings closed.", find("All Keyboard Settings") == null)
                    assertFalse("No dictation can start.", reveal("Voice key", enabled = false).isEnabled)
                    val before = page()
                    assertTrue(instrumentation.uiAutomation.setRotation(UiAutomation.ROTATION_FREEZE_90))
                    waitFor("the page built again", 60_000) { page().let { it !== before && it.keyboardUp } }
                    waitFor("the end", 180_000) { !pill("Cleaning up") && (1..4).none { pill("Cleaning up, $it of 4") } }
                    val cleaned = page().editor.text.toString()
                    assertFalse("All parts are cleaned: $cleaned", cleaned.contains("buyed"))
                    assertEquals(written.count { it == '\n' }, cleaned.count { it == '\n' })
                    click("Undo")
                    expectText(scenario, written)
                } finally {
                    straighten()
                }
            }
        }
    }

    /** Downloads the cleanup model when it is missing. */
    @Test fun aCleanupLeavesTheSameWordsInAnotherPlaceAlone() = withPrefs({ it.copy(pins = listOf(ToolbarItem.Presets)) }) {
        enableKeyboard()
        // Moving the selection mid-cleanup requires the model to stay in flight longer than a single-pass tagger.
        withCleanupModel("s1-mini") {
            val words = "i has went to the store yesterday and buyed three apple"
            val written = "$words\n\n$words"
            openEditor().use { scenario ->
                scenario.onActivity { it.editor.setText(written); it.editor.setSelection(0, words.length) }
                click("Clean Up Selected Text")
                waitFor("the cleanup") { pill("Cleaning up") }
                scenario.onActivity { it.editor.setSelection(words.length + 2, written.length) }
                waitFor("the end", 120_000) { !pill("Cleaning up") }
                expectText(scenario, written)
            }
        }
    }

    /** Downloads the cleanup model when it is missing. */
    @Test fun aCancelAtAnyMomentEndsTheWorkOfTheModel() {
        useCleanupModel()
        val repository = app.repository
        val written = List(12) { "i has went to the store yesterday and buyed three apple" }.joinToString("\n\n")
        val before = repository.cleanupEnabled.value
        fun ends(name: String, waitMs: Long, work: suspend () -> Unit) = runBlocking {
            val job = launch(Dispatchers.Default) { work() }
            delay(waitMs)
            job.cancel()
            val asked = SystemClock.elapsedRealtime()
            job.join()
            val took = SystemClock.elapsedRealtime() - asked
            assertTrue("$name, cancelled after $waitMs ms, worked on for $took ms.", took < 10_000)
        }
        try {
            runBlocking { repository.setCleanup(true) }
            for (waitMs in listOf(0L, 5L, 50L, 3_000L)) {
                ends("Selected text", waitMs) { repository.cleanSelection(written).collect {} }
                ends("A dictation", waitMs) { repository.cleanup(written) }
            }
        } finally {
            runBlocking { repository.setCleanup(before) }
        }
    }

    /** A turn gives the field a moment to come back. The microphone must not wait for it any longer. */
    @Test fun aFieldThatDoesNotComeBackClosesTheKeyboardForGood() {
        lateinit var keyboard: KeyboardViewModel
        val store = ViewModelStore()
        instrumentation.runOnMainSync {
            keyboard = KeyboardViewModel(app, app.repository)
            store.put("keyboard", keyboard)
            keyboard.openInput(canDictate = true) { false }
            keyboard.closeInput(grace = 600)
            keyboard.refreshInput(canDictate = true)
        }
        try {
            SystemClock.sleep(1_000)
            assertTrue("This field was back in time.", keyboard.inputOpen)
            instrumentation.runOnMainSync { keyboard.closeInput(grace = 600) }
            assertTrue("This one still has time.", keyboard.inputOpen)
            waitFor("a closed keyboard", 3_000) { !keyboard.inputOpen }
        } finally {
            instrumentation.runOnMainSync { store.clear() }
        }
    }

    @Test fun pinnedTextAndImagesSurviveClearingAndReopening() {
        val folder = File(app.cacheDir, "clipboard-test-${System.nanoTime()}")
        try {
            ClipboardStore(app, folder).use { store ->
                listOf("img-pinned.png", "img-loose.png").forEach { name ->
                    store.image(name).writeText("image")
                    store.thumb(name).writeText("thumb")
                    store.put(name, null, name, "image/png", 1)
                }
                store.put("a", "pinned text", null, null, 2)
                store.put("b", "loose text", null, null, 3)
                store.page(0, 10).filter { it.preview == "pinned text" || it.file == "img-pinned.png" }.forEach { store.setPinned(it.id, true) }
                store.clear(keepPinned = true)
            }
            ClipboardStore(app, folder).use { store ->
                val left = store.page(0, 10)
                assertEquals(setOf("pinned text", ""), left.map { it.preview }.toSet())
                assertTrue(left.all { it.pinned })
                assertTrue(store.image("img-pinned.png").isFile && store.thumb("img-pinned.png").isFile)
                assertFalse(store.image("img-loose.png").exists() || store.thumb("img-loose.png").exists())
            }
        } finally {
            folder.deleteRecursively()
        }
    }

    @Test fun aCopyCanBePinnedFromThePanelAndASensitiveCopyIsNeverSaved() = withPrefs({ it.copy(clipboard = true, pins = listOf(ToolbarItem.Clipboard)) }) {
        enableKeyboard()
        val plain = "plain copy ${System.nanoTime()}"
        val secret = "secret copy ${System.nanoTime()}"
        val manager = app.getSystemService(ClipboardManager::class.java)
        fun saved() = ClipboardStore(app).use { store -> store.page(0, 1_000).filter { it.preview == plain || it.preview == secret } }
        try {
            openEditor().use { scenario ->
                reveal("Clipboard")
                scenario.onActivity {
                    manager.setPrimaryClip(ClipData.newPlainText("test", secret).apply {
                        description.extras = PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
                    })
                }
                SystemClock.sleep(1_000)
                scenario.onActivity { manager.setPrimaryClip(ClipData.newPlainText("test", plain)) }
                click("Clipboard")
                assertTrue(reveal(plain).performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK))
                click("Pin")
                waitFor("one pinned copy") { saved().map { it.preview to it.pinned } == listOf(plain to true) }
                assertEquals("A sensitive copy must stay out of the panel.", null, find(secret))
            }
        } finally {
            ClipboardStore(app).use { store -> store.delete(store.page(0, 1_000).filter { it.preview == plain || it.preview == secret }.map { it.id }) }
            instrumentation.runOnMainSync { manager.clearPrimaryClip() }
        }
    }

    @Test fun everyCopyMadeWhileTheKeyboardIsClosedIsKept() = withPrefs({ it.copy(clipboard = true, pins = listOf(ToolbarItem.Clipboard)) }) {
        enableKeyboard()
        val copies = (1..3).map { "closed copy $it ${System.nanoTime()}" }
        val manager = app.getSystemService(ClipboardManager::class.java)
        fun mine() = ClipboardStore(app).use { store -> store.page(0, 1_000).filter { it.preview in copies } }
        try {
            openEditor().use { scenario ->
                reveal("Clipboard")
                scenario.onActivity { it.getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(it.editor.windowToken, 0) }
                waitFor("a hidden keyboard") { instrumentation.uiAutomation.windows.none { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD } }
                copies.forEach { copy ->
                    scenario.onActivity { manager.setPrimaryClip(ClipData.newPlainText("test", copy)) }
                    SystemClock.sleep(1_000)
                }
                assertEquals("Every copy is saved before the keyboard opens again.", copies.toSet(), mine().map { it.preview }.toSet())
                scenario.onActivity { it.getSystemService(InputMethodManager::class.java).showSoftInput(it.editor, 0) }
                click("Clipboard")
                copies.forEach { reveal(it) }
            }
        } finally {
            ClipboardStore(app).use { store -> store.delete(store.page(0, 1_000).filter { it.preview in copies }.map { it.id }) }
            instrumentation.runOnMainSync { manager.clearPrimaryClip() }
        }
    }

    @Test fun aStickerGoesIntoAFieldThatTakesPicturesAndElsewhereToTheClipboard() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return
        enableKeyboard()
        val bitmap = Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888).apply { eraseColor(android.graphics.Color.RED) }
        val file = File(Stickers.folder(app).apply { mkdirs() }, "stk-${"0".repeat(31)}1.png")
        file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
        file.setLastModified(System.currentTimeMillis() + 60_000)
        val manager = app.getSystemService(ClipboardManager::class.java)
        try {
            openEditor().use { scenario ->
                click("Emoji")
                click("Stickers")
                click("Sticker")
                waitFor("the picture in the field") {
                    var sent: ByteArray? = null
                    scenario.onActivity { sent = it.picture }
                    sent?.contentEquals(file.readBytes()) == true
                }
                scenario.onActivity { it.otherEditor.requestFocus() }
                waitFor("the letters of the other field") { nodes("Voice key").isNotEmpty() }
                click("Emoji")
                click("Stickers")
                click("Sticker")
                waitFor("a notice about the clipboard") { find("Image copied. Paste it in the app") != null }
                scenario.onActivity { assertTrue(manager.primaryClip?.getItemAt(0)?.uri?.lastPathSegment == file.name) }
            }
        } finally {
            file.delete()
            instrumentation.runOnMainSync { manager.clearPrimaryClip() }
        }
    }

    @Test fun theStickersAreOpenAgainAfterThePicturePicker() {
        enableKeyboard()
        openEditor().use {
            click("Emoji")
            click("Stickers")
            click("Add stickers")
            waitFor("the picker over the keyboard") { find("Add stickers") == null }
            // The picker's window has to be there before Back can close it.
            SystemClock.sleep(3_000)
            instrumentation.uiAutomation.performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK)
            waitFor("the stickers") { find("Add stickers") != null }
        }
    }

    /** Answers in the place of KLIPY and writes down what it was asked. */
    private class FakeGifs(private val asked: MutableList<String>) : GifSearchInterface, AutoCloseable {
        override fun page(query: String, page: UInt): GifPage {
            asked += query
            val file = GifFile("film", Film.size.toUInt())
            return GifPage(List(24) { Gif("$query$it", "${query.ifEmpty { "Popular" }} $it", 8u, 6u, null, file, file, null) }, more = false)
        }

        override fun preview(url: String) = Film
        override fun file(url: String) = Film

        override fun close() {
            asked += "closed"
        }

        companion object {
            /** Two pictures of 8 x 6 points, red and blue. */
            val Film: ByteArray = Base64.getDecoder().decode(
                "R0lGODlhCAAGAIEAAP8AAAAAAAAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQACgAAACwAAAAACAAGAAAIDgABCBxIsKDBgwgTDgwIACH5BAEKAAIALAAAAAAIAAYAgQAA/wAAAAAAAAAAAAgOAAEIHEiwoMGDCBMODAgAOw==",
            )
        }
    }

    @Test fun theGifSearchWaitsForAYesThenFindsSendsAndKeepsNothing() = withPrefs({ it.copy(gifs = false, clipboard = true) }) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return@withPrefs
        enableKeyboard()
        val asked = CopyOnWriteArrayList<String>()
        val source = GifSource.open
        val manager = app.getSystemService(ClipboardManager::class.java)
        fun history() = ClipboardStore(app).use { it.page(0, 1_000).size }
        GifSource.open = { FakeGifs(asked) }
        try {
            openEditor().use { scenario ->
                click("Emoji")
                click("GIFs")
                reveal("GIF Search. $GIF_NOTICE")
                assertTrue("Nothing is asked before the switch is on.", asked.isEmpty())
                click("GIF Search. $GIF_NOTICE")
                reveal("Popular 0")
                click("Search KLIPY")
                "cat".forEach { click("$it") }
                reveal("cat 0")
                click("Search")
                waitFor("the page of the found GIFs") { nodes("c").isEmpty() && nodes("cat 0").isNotEmpty() }
                assertEquals("The page shows what the row over the letters had.", 1, asked.count { it == "cat" })
                click("cat 0")
                waitFor("the GIF in the field") {
                    var sent: ByteArray? = null
                    scenario.onActivity { sent = it.picture }
                    sent?.contentEquals(FakeGifs.Film) == true
                }
                val before = history()
                scenario.onActivity { it.otherEditor.requestFocus() }
                waitFor("the letters of the other field") { nodes("Voice key").isNotEmpty() }
                click("Emoji")
                click("GIFs")
                click("Popular 0")
                waitFor("a notice about the clipboard") { find("Image copied. Paste it in the app") != null }
                scenario.onActivity { assertTrue(ClipboardProvider.passing(manager.primaryClip?.getItemAt(0)?.uri?.lastPathSegment.orEmpty())) }
                SystemClock.sleep(1_000)
                assertEquals("The clipboard history must not keep it.", before, history())
            }
            waitFor("a closed search") { asked.last() == "closed" }
        } finally {
            GifSource.open = source
            instrumentation.runOnMainSync { manager.clearPrimaryClip() }
        }
    }

    private fun useCleanupModel(modelId: String? = null) = runBlocking {
        app.repository.initialize()
        val chosen = modelId ?: app.repository.selectedCleanupModel.value
        if (app.repository.models.value.none { it.id == chosen && it.status == ModelStatus.READY }) app.repository.download(chosen)
        if (modelId != null && app.repository.selectedCleanupModel.value != chosen) app.repository.selectModel(chosen)
    }

    private fun withCleanupModel(modelId: String, body: () -> Unit) {
        val before = runBlocking {
            app.repository.initialize()
            app.repository.selectedCleanupModel.value
        }
        useCleanupModel(modelId)
        try {
            body()
        } finally {
            runBlocking {
                if (app.repository.selectedCleanupModel.value != before && app.repository.models.value.any { it.id == before && it.status == ModelStatus.READY }) {
                    app.repository.selectModel(before)
                }
            }
        }
    }

    private fun useSpeechModel() = runBlocking {
        app.repository.initialize()
        assertTrue("Missing pinned Whisper Base Q5 model in ${app.filesDir}/hushpen/models/whisper", app.repository.verify("base-q5_1"))
        app.repository.selectModel("base-q5_1")
    }

    @Test fun everyMicModeStartsAndStopsAsItSays() {
        enableKeyboard()
        useSpeechModel()
        fun quiet(prefs: KeyboardPrefs) = prefs.copy(autoStart = false, livePreview = false, cue = false)
        fun mode(mode: MicMode, test: () -> Unit) = withPrefs({ quiet(it).copy(micMode = mode) }) {
            openEditor().use { scenario ->
                waitFor("a focused editor") {
                    var focused = false
                    scenario.onActivity { focused = it.editor.hasWindowFocus() && it.getSystemService(InputMethodManager::class.java).isActive(it.editor) }
                    focused
                }
                click("h")
                expectText(scenario, "h")
                test()
            }
        }
        fun cancel() {
            click("Cancel")
            waitFor("an idle mic") { phase() !in setOf("listening", "cancelled") }
        }
        // The pill in the bar and the key beside the space bar do the same.
        for (voice in listOf("Voice", "Voice key")) {
            mode(MicMode.TapOnly) {
                hold(voice, 850)
                reveal("Dictation: listening")
                cancel()
            }
            mode(MicMode.HoldOnly) {
                touch(reveal(voice), 0)
                SystemClock.sleep(500)
                assertFalse("A tap must not start hold to talk.", phase() == "listening")
                press(reveal(voice)) { reveal("Dictation: listening") }
                waitFor("a stopped hold") { phase() != "listening" }
            }
            mode(MicMode.TapAndHold) {
                touch(reveal(voice), 0)
                reveal("Dictation: listening")
                cancel()
                press(reveal(voice)) { reveal("Dictation: listening") }
                waitFor("a stopped hold") { phase() != "listening" }
            }
        }
        mode(MicMode.TapAndHold) {
            press(reveal("Voice")) {
                reveal("Dictation: listening")
                click("Voice key")
                waitFor("Finish to stop the hold") { phase() != "listening" }
            }
            SystemClock.sleep(500)
            assertFalse("Releasing after Finish must not leave the mic on.", phase() == "listening")
        }
    }

    @Test fun wordsSpokenBeforeTheModelIsReadyStillArrive() = withPrefs({ it.copy(micMode = MicMode.TapOnly, autoStart = false, cue = false) }) {
        enableKeyboard()
        useSpeechModel()
        val repository = app.repository
        fun letters(text: String) = text.filter(Char::isLetter).lowercase()
        val spoken = runBlocking { repository.transcribe(File(app.filesDir, "ime-test.wav")) }
        runBlocking { repository.releaseSpeech(); repository.speech.lock(this@KeyboardSmokeTest) }
        try {
            openEditor().use { scenario ->
                waitFor("a pill that waits for its model") { pill("Loading the speech model") }
                click("Voice")
                reveal("Dictation: listening")
                click("Voice")
                waitFor("a dictation that waits for the model") { phase() == "transcribing" }
                repository.speech.unlock(this@KeyboardSmokeTest)
                var text = ""
                waitFor("the words", 450_000) { scenario.onActivity { text = it.editor.text.toString() }; text.isNotEmpty() }
                assertEquals("No word may get lost.", letters(spoken), letters(text))
                waitFor("a ready pill") { pill("Ready") }
            }
        } finally {
            if (repository.speech.holdsLock(this@KeyboardSmokeTest)) repository.speech.unlock(this@KeyboardSmokeTest)
        }
    }

    private fun phase(): String {
        fun search(node: AccessibilityNodeInfo): String? {
            if (!node.refresh()) return null
            node.text?.toString()?.takeIf { it.startsWith("Dictation: ") }?.let { return it.removePrefix("Dictation: ") }
            return (0 until node.childCount).firstNotNullOfOrNull { index -> node.getChild(index)?.let(::search) }
        }
        return instrumentation.uiAutomation.windows.filter { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD }
            .firstNotNullOfOrNull { window -> window.root?.let(::search) } ?: "idle"
    }

    private fun press(node: AccessibilityNodeInfo, whileHeld: () -> Unit) {
        val at = center(node)
        val started = SystemClock.uptimeMillis()
        send(started, MotionEvent.ACTION_DOWN, at)
        try {
            whileHeld()
        } finally {
            send(started, MotionEvent.ACTION_UP, at)
        }
        instrumentation.waitForIdleSync()
    }

    @Test fun theEmojiKeyTypesFindsAndRemembersEmoji() = withRecentEmoji(emptyList()) {
        enableKeyboard()
        openEditor().use { scenario ->
            click("Emoji")
            touch(reveal("grinning face"), 0)
            touch(reveal("grinning face"), 0)
            expectText(scenario, "😀😀")
            waitFor("one saved recent emoji") { app.repository.recentEmoji.value == listOf("😀") }
            assertEquals("A new repository must read it back.", listOf("😀"), PhoneRepository(app).recentEmoji.value)
            click("Backspace")
            expectText(scenario, "😀")
            click("Search Emoji")
            "pizza".forEach { click("$it") }
            touch(reveal("pizza"), 0)
            expectText(scenario, "😀🍕")
            click("Clear the search")
            reveal("Search Emoji")
            assertEquals("An empty search has nothing to clear.", null, find("Clear the search"))
            click("Emoji")
            click("Letters")
            click("h")
            expectText(scenario, "😀🍕h")
        }
    }

    @Test fun holdingTheEmojiKeyOffersSettingsAndOtherKeyboards() = withPrefs({ it.copy(oneHanded = OneHanded.Off) }) {
        enableKeyboard()
        openEditor().use {
            hold("Emoji", 850)
            reveal("Keyboard at the left")
            click("Keyboard Settings")
            assertTrue("The live settings open inside the keyboard.", reveal("Number Row").isVisibleToUser)
            click("Keyboard settings")
            hold("Emoji", 850)
            click("Keyboard at the left")
            waitFor("the one-handed layout") { app.repository.keyboardPrefs.value.oneHanded == OneHanded.Left }
            // The menu has a "Full width keyboard" too. The one meant here is the arrow beside the keys.
            waitFor("the closed menu") { nodes("Keyboard at the left").isEmpty() }
            click("Full width keyboard")
            waitFor("the full width") { app.repository.keyboardPrefs.value.oneHanded == OneHanded.Off }
        }
    }

    /** Android keeps the keyboard's window from one opening to the next. */
    @Test fun aToolWorksByFingerInEveryOpening() {
        enableKeyboard()
        repeat(2) {
            openEditor().use {
                touch(reveal("Clipboard"), 0)
                reveal("Show the Keyboard")
            }
        }
    }

    @Test fun toolsMoveBetweenTheBarAndTheSettingsByFinger() =withPrefs({ it.copy(pins = emptyList()) }) {
        enableKeyboard()
        fun pins() = app.repository.keyboardPrefs.value.pins
        openEditor().use {
            click("Keyboard settings")
            val bar = center(reveal("Keyboard settings")).let { PointF(it.x + 300, it.y) }
            drag(center(reveal("Clipboard")), bar, MotionEvent.ACTION_CANCEL)
            SystemClock.sleep(500)
            assertTrue("A cancelled drag must not pin.", pins().isEmpty())
            drag(center(reveal("Clipboard")), bar)
            waitFor("Clipboard on the bar") { pins() == listOf(ToolbarItem.Clipboard) }
            // A tool whose name no row of the quick settings has.
            val clipboard = Rect().also(reveal("Clipboard")::getBoundsInScreen)
            drag(center(reveal("Paste Last Dictation")), PointF(clipboard.left + 4f, bar.y), hold = 0)
            waitFor("Paste Last in front, without a hold") { pins() == listOf(ToolbarItem.PasteLast, ToolbarItem.Clipboard) }
            click("Keyboard settings")
            drag(center(reveal("Paste Last Dictation")), center(reveal("g")), MotionEvent.ACTION_CANCEL)
            SystemClock.sleep(500)
            assertEquals("A cancelled drag must not unpin.", listOf(ToolbarItem.PasteLast, ToolbarItem.Clipboard), pins())
            // The hold has opened the settings.
            drag(center(reveal("Paste Last Dictation")), center(reveal("Sound")), hold = 0)
            waitFor("a bar without Paste Last") { pins() == listOf(ToolbarItem.Clipboard) }
        }
    }

    @Test fun microphoneUsesTheRealRustPipelineAndUndoChecksTheEditor() {
        enableKeyboard()
        val wav = File(app.filesDir, "ime-test.wav")
        assertTrue("Missing debug WAV: ${wav.absolutePath}", wav.isFile)
        useSpeechModel()
        openEditor().use { scenario ->
            scenario.onActivity { it.editor.setText("Previous text"); it.editor.setSelection(it.editor.text.length) }
            click("Voice")
            val speechState = reveal("Dictation: listening")
            assertTrue("The listening state must be visible.", speechState.isVisibleToUser)
            click("Voice")
            var transcript = ""
            // Rust allows 120 seconds to load and 300 seconds to transcribe a cold job.
            waitFor("real speech insertion", 450_000) {
                failIfSpeechStopped(speechState)
                scenario.onActivity { transcript = it.editor.text.toString() }
                transcript != "Previous text"
            }
            assertTrue("Speech must follow the text before the cursor.", transcript.startsWith("Previous text "))
            assertTrue("The real model must return a transcript.", transcript.removePrefix("Previous text").any(Char::isLetter))
            click("Undo")
            expectText(scenario, "Previous text")
            scenario.onActivity { it.editor.setText("") }
            hold("Voice key", 850)
            val holdState = if (speechState.refresh()) speechState else {
                instrumentation.uiAutomation.windows.firstOrNull { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD }
                    ?.root?.findAccessibilityNodeInfosByText("Dictation:")?.firstOrNull()
                    ?: throw AssertionError("The dictation state is unavailable.\n${failureSnapshot()}")
            }
            waitFor("hold-to-talk insertion", 450_000) {
                failIfSpeechStopped(holdState)
                var value = ""
                scenario.onActivity { value = it.editor.text.toString() }
                value.isNotBlank()
            }
            click("Undo")
            expectText(scenario, "")
            click("Voice key")
            assertTrue("The second listening state must be visible.", reveal("Dictation: listening").isVisibleToUser)
            // The result can be there after a few tenths of a second, so nothing waits between the tap and the new field.
            lateinit var other: EditText
            scenario.onActivity { other = it.otherEditor }
            assertTrue(reveal("Voice key").performAction(AccessibilityNodeInfo.ACTION_CLICK))
            instrumentation.runOnMainSync { other.requestFocus() }
            waitFor("new editor") {
                var focused = false
                scenario.onActivity { focused = it.otherEditor.hasFocus() }
                focused
            }
            instrumentation.waitForIdleSync()
            runBlocking { app.repository.loadSelectedModel() }
            instrumentation.waitForIdleSync()
            scenario.onActivity {
                assertEquals("A result must not enter the old editor.", "", it.editor.text.toString())
                assertEquals("A result must not enter a new editor.", "", it.otherEditor.text.toString())
            }
        }
    }

    /** Downloads the cleanup model when it is missing. */
    @Test fun theCleanupToolCleansSelectedTextWithoutTheMicrophone() = withPrefs({ it.copy(pins = listOf(ToolbarItem.Presets, ToolbarItem.Undo)) }) {
        enableKeyboard()
        val spoken = "um so I think we should uh meet on tuesday no wait wednesday at like three pm to go over the the budget you know"
        val written = "i has went to the store yesterday and buyed three apple"
        val before = app.repository.cleanupEnabled.value
        fun text(scenario: ActivityScenario<ImeTestActivity>): String {
            var value = ""
            scenario.onActivity { value = it.editor.text.toString() }
            return value
        }
        useCleanupModel()
        runBlocking { app.repository.setCleanup(false) }
        try {
            openEditor().use { scenario ->
                scenario.onActivity { it.editor.setText("Hello. $spoken"); it.editor.setSelection(7, 7 + spoken.length) }
                click("Clean Up Selected Text")
                waitFor("cleaned text", 180_000) {
                    assertFalse("The microphone must stay off.", pill("Listening"))
                    text(scenario) != "Hello. $spoken"
                }
                assertTrue("Only the selected text changes: ${text(scenario)}", text(scenario).startsWith("Hello. ") && text(scenario).length > 30)
                click("Undo")
                expectText(scenario, "Hello. $spoken")

                withCleanupModel("s1-mini") {
                    val first = "she have two brother and they lives in pune"
                    val rest = List(5) { written }.joinToString("\n\n")
                    val all = "Hello. $first\n\n$rest"
                    scenario.onActivity { it.editor.setText(all); it.editor.setSelection(7, all.length) }
                    click("Clean Up Selected Text")
                    waitFor("the second part", 180_000) { pill("Cleaning up, 2 of 6") }
                    assertTrue("The first part is in its place already: ${text(scenario)}", text(scenario).let { !it.contains(first) && it.endsWith("\n\n$written") })
                    click("Cancel")
                    waitFor("how many parts stayed") { (1..5).any { find(barNotice(cleanedNotice(it, 6))!!) != null } }
                    assertTrue("Finished parts stay, and the others keep their words: ${text(scenario)}", text(scenario).let { !it.contains(first) && it.endsWith("\n\n$written") })
                    click("Undo")
                    expectText(scenario, all)
                    click("Cleanup Preset")
                    reveal("Show the Keyboard")
                    assertEquals("Without a selection the tool only shows the presets.", all, text(scenario))
                }
            }
        } finally {
            runBlocking { app.repository.setCleanup(before) }
        }
    }

    @Test fun microphoneRefusesMissingPermissionAndPasswordFields() {
        val denied = object : ContextWrapper(app) {
            override fun checkSelfPermission(permission: String): Int = PackageManager.PERMISSION_DENIED
        }
        lateinit var keyboard: KeyboardViewModel
        val store = ViewModelStore()
        instrumentation.runOnMainSync {
            keyboard = KeyboardViewModel(denied, app.repository)
            store.put("keyboard", keyboard)
            keyboard.openInput(canDictate = true) { error("Permission refusal must not insert text.") }
            keyboard.toggle()
        }
        assertEquals("idle", keyboard.state.value.phase)
        assertEquals("The bar offers the app, where the microphone is allowed.", NO_MICROPHONE, keyboard.state.value.notice)
        instrumentation.runOnMainSync {
            keyboard.openInput(canDictate = false) { error("A password field must not receive dictation.") }
            keyboard.toggle()
        }
        assertEquals("idle", keyboard.state.value.phase)
        assertEquals("Dictation is off in password fields.", keyboard.state.value.notice)
        instrumentation.runOnMainSync { keyboard.closeInput(); store.clear() }
    }

    @Test fun hiddenKeyboardDoesNotStartOrResumeDictation() {
        val denied = object : ContextWrapper(app) {
            override fun checkSelfPermission(permission: String): Int = PackageManager.PERMISSION_DENIED
        }
        lateinit var keyboard: KeyboardViewModel
        val store = ViewModelStore()
        instrumentation.runOnMainSync {
            keyboard = KeyboardViewModel(denied, app.repository)
            store.put("keyboard", keyboard)
            keyboard.toggle()
            keyboard.holdDown()
            keyboard.recover()
        }
        try {
            instrumentation.waitForIdleSync()
            assertEquals("idle", keyboard.state.value.phase)
            assertEquals("", keyboard.state.value.notice)
            instrumentation.runOnMainSync {
                keyboard.openInput(canDictate = false) { error("A hidden keyboard must not insert text.") }
                keyboard.closeInput()
                keyboard.toggle()
                keyboard.holdUp()
                keyboard.cancel()
            }
            instrumentation.waitForIdleSync()
            assertFalse(keyboard.inputOpen)
            assertEquals("idle", keyboard.state.value.phase)
            assertEquals("", keyboard.state.value.notice)
        } finally {
            instrumentation.runOnMainSync { store.clear() }
        }
    }

    private fun enableKeyboard() {
        val component = "${app.packageName}/.ime.HushpenInputMethod"
        shell("ime enable $component")
        shell("ime set $component")
        shell("pm grant ${app.packageName} android.permission.RECORD_AUDIO")
        val info = instrumentation.uiAutomation.serviceInfo
        info.flags = info.flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
        instrumentation.uiAutomation.serviceInfo = info
    }

    private fun shell(command: String): String = instrumentation.uiAutomation.executeShellCommand(command).use { descriptor ->
        android.os.ParcelFileDescriptor.AutoCloseInputStream(descriptor).use { it.readBytes().decodeToString() }
    }

    private fun click(label: String) {
        val node = reveal(label)
        assertTrue("The $label action must be clickable.\n${failureSnapshot()}", node.performAction(AccessibilityNodeInfo.ACTION_CLICK))
        instrumentation.waitForIdleSync()
        instrumentation.uiAutomation.windows.forEach { it.root }
    }

    private fun hold(label: String, milliseconds: Long) = touch(reveal(label), milliseconds)

    private fun touch(node: AccessibilityNodeInfo, milliseconds: Long) {
        val at = center(node)
        val started = SystemClock.uptimeMillis()
        send(started, MotionEvent.ACTION_DOWN, at)
        if (milliseconds > 0) SystemClock.sleep(ViewConfiguration.getLongPressTimeout() + milliseconds)
        send(started, MotionEvent.ACTION_UP, at)
        instrumentation.waitForIdleSync()
    }

    private fun drag(from: PointF, to: PointF, end: Int = MotionEvent.ACTION_UP, hold: Long = ViewConfiguration.getLongPressTimeout() + 850L) {
        val started = SystemClock.uptimeMillis()
        send(started, MotionEvent.ACTION_DOWN, from)
        SystemClock.sleep(hold)
        for (step in 1..10) {
            send(started, MotionEvent.ACTION_MOVE, PointF(from.x + (to.x - from.x) * step / 10, from.y + (to.y - from.y) * step / 10))
            SystemClock.sleep(16)
        }
        send(started, end, to)
        instrumentation.waitForIdleSync()
    }

    private fun center(node: AccessibilityNodeInfo): PointF {
        var bounds = Rect()
        var still = 0
        waitFor("a key that stopped moving") {
            node.refresh()
            val next = Rect().also(node::getBoundsInScreen)
            still = if (next == bounds) still + 1 else 0
            bounds = next
            // A slow test device needs longer for one picture than the 100 ms between two looks.
            still == 3
        }
        return PointF(bounds.exactCenterX(), bounds.exactCenterY())
    }

    private fun send(started: Long, action: Int, at: PointF) {
        val event = MotionEvent.obtain(started, SystemClock.uptimeMillis(), action, at.x, at.y, 0)
        event.source = InputDevice.SOURCE_TOUCHSCREEN
        try {
            assertTrue("The emulator must accept touch.", instrumentation.uiAutomation.injectInputEvent(event, true))
        } finally { event.recycle() }
    }

    private fun nodes(label: String): List<AccessibilityNodeInfo> {
        val found = mutableListOf<AccessibilityNodeInfo>()
        fun search(node: AccessibilityNodeInfo) {
            // Android's own copy can be older than what the keyboard shows.
            if (!node.refresh()) return
            if (node.contentDescription?.toString() == label && node.isVisibleToUser) found.add(node)
            for (index in 0 until node.childCount) node.getChild(index)?.let(::search)
        }
        instrumentation.uiAutomation.windows.filter { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD }
            .forEach { window -> window.root?.let(::search) }
        return found
    }

    private fun reveal(label: String, enabled: Boolean = true): AccessibilityNodeInfo {
        var result: AccessibilityNodeInfo? = null
        var attempts = 0
        waitFor("visible keyboard action $label") {
            val node = find(label)
            if (node != null && node.isVisibleToUser && node.isEnabled == enabled) {
                result = node
                true
            } else {
                if (node?.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SHOW_ON_SCREEN.id) != true) {
                    val direction = if ((attempts++ / 8) % 2 == 0) AccessibilityNodeInfo.ACTION_SCROLL_FORWARD else AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD
                    fun scroll(parent: AccessibilityNodeInfo): Boolean {
                        // The cached copy can date from before the panel had its height, when nothing could scroll.
                        parent.refresh()
                        if (parent.isScrollable && parent.performAction(direction)) return true
                        for (index in 0 until parent.childCount) {
                            if (parent.getChild(index)?.let(::scroll) == true) return true
                        }
                        return false
                    }
                    val scrolled = instrumentation.uiAutomation.windows.filter { it.type == AccessibilityWindowInfo.TYPE_INPUT_METHOD }
                        .any { window -> window.root?.let(::scroll) == true }
                    // A scroll takes a moment, and the next one would stop it.
                    if (scrolled) SystemClock.sleep(400)
                }
                false
            }
        }
        return checkNotNull(result)
    }

    /** The gear "Keyboard settings" and the menu's "Keyboard Settings" differ in one letter, so an exact label comes first. */
    private fun find(label: String, type: Int = AccessibilityWindowInfo.TYPE_INPUT_METHOD): AccessibilityNodeInfo? = search(label, type, false) ?: search(label, type, true)

    private fun search(label: String, type: Int, ignoreCase: Boolean): AccessibilityNodeInfo? {
        var remaining = 500
        fun search(node: AccessibilityNodeInfo, depth: Int): AccessibilityNodeInfo? {
            if (remaining-- <= 0 || depth > 40 || !node.refresh()) return null
            if (node.text?.toString().equals(label, ignoreCase) || node.contentDescription?.toString().equals(label, ignoreCase)) return node
            for (index in 0 until node.childCount) {
                node.getChild(index)?.let { child -> search(child, depth + 1)?.let { return it } }
                if (remaining <= 0) break
            }
            return null
        }
        return instrumentation.uiAutomation.windows.filter { it.type == type }
            .firstNotNullOfOrNull { window -> window.root?.let { search(it, 0) } }
    }

    private fun expectText(scenario: ActivityScenario<ImeTestActivity>, expected: String) {
        waitFor("editor text $expected") {
            var actual = ""
            scenario.onActivity { actual = it.editor.text.toString() }
            actual == expected
        }
    }

    private fun failIfSpeechStopped(node: AccessibilityNodeInfo) {
        if (!node.refresh()) return
        val state = node.text?.toString()
        if (state == "Dictation: failed" || state == "Dictation: cancelled") {
            throw AssertionError("Speech stopped: $state\n${failureSnapshot()}")
        }
    }

    private fun waitFor(description: String, timeoutMs: Long = 15_000, condition: () -> Boolean) {
        val deadline = SystemClock.elapsedRealtime() + timeoutMs
        while (SystemClock.elapsedRealtime() < deadline) {
            if (condition()) return
            SystemClock.sleep(100)
        }
        throw AssertionError("Timed out waiting for $description.\n${failureSnapshot()}")
    }

    private fun failureSnapshot(): String {
        val labels = linkedSetOf<String>()
        var remaining = 500
        fun collect(node: AccessibilityNodeInfo, depth: Int) {
            if (remaining-- <= 0 || depth > 40 || labels.size >= 100 || !node.refresh()) return
            if (node.isVisibleToUser) {
                listOfNotNull(node.text, node.contentDescription).forEach { text ->
                    if (labels.size < 100) labels.add(text.toString().take(160))
                }
            }
            for (index in 0 until minOf(node.childCount, 100)) {
                node.getChild(index)?.let { collect(it, depth + 1) }
                if (remaining <= 0 || labels.size >= 100) break
            }
        }
        runCatching {
            instrumentation.uiAutomation.windows.take(10).forEach { window ->
                window.root?.let { collect(it, 0) }
            }
        }.onFailure { labels.add("Accessibility snapshot failed: ${it.javaClass.simpleName}") }
        runCatching {
            val file = File(app.filesDir, "ime-failure.png")
            check(!file.exists() || file.delete()) { "Previous screenshot could not be removed." }
            val bitmap = checkNotNull(instrumentation.uiAutomation.takeScreenshot()) { "Screenshot is unavailable." }
            try {
                file.outputStream().use { output ->
                    check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, output)) { "Screenshot could not be saved." }
                }
            } finally { bitmap.recycle() }
        }.onFailure { labels.add("Screenshot failed: ${it.javaClass.simpleName}") }
        return labels.joinToString("\n").take(4_000)
    }
}
