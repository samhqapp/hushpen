package com.mandalsuraj.hushpen.ime

import android.content.SharedPreferences
import android.os.VibrationEffect
import android.text.InputType
import android.view.inputmethod.EditorInfo
import com.mandalsuraj.hushpen.core.DictationEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyboardPrefsTest {
    @Test fun defaultsAreBiggerAndSubtle() {
        val prefs = KeyboardPrefs()
        assertEquals(2, prefs.heightStep)
        assertEquals(HapticStrength.Light, prefs.hapticStrength)
        assertEquals(KeyboardPrefs.DefaultPins, prefs.pins)
        assertTrue(KeyMetrics.of(prefs.heightStep).rowHeight > KeyMetrics.of(1).rowHeight)
        assertEquals(KeyMetrics.of(4), KeyMetrics.of(99))
    }

    @Test fun pinsToggleMoveAndSurviveText() {
        val prefs = KeyboardPrefs(pins = listOf(ToolbarItem.Clipboard, ToolbarItem.Undo))
        assertEquals(listOf(ToolbarItem.Clipboard, ToolbarItem.Undo, ToolbarItem.Edit), prefs.togglePin(ToolbarItem.Edit).pins)
        assertEquals(listOf(ToolbarItem.Undo), prefs.togglePin(ToolbarItem.Clipboard).pins)
        assertEquals(listOf(ToolbarItem.Undo, ToolbarItem.Clipboard), prefs.movePin(ToolbarItem.Undo, -1).pins)
        assertEquals(prefs, prefs.movePin(ToolbarItem.Undo, 1))
        assertEquals(prefs, prefs.movePin(ToolbarItem.Language, 1))
        assertEquals(prefs.pins, KeyboardPrefs.decodePins(KeyboardPrefs.encodePins(prefs.pins)))
        assertEquals(KeyboardPrefs.DefaultPins, KeyboardPrefs.decodePins(null))
        assertEquals(emptyList<ToolbarItem>(), KeyboardPrefs.decodePins(""))
        assertEquals(listOf(ToolbarItem.Undo), KeyboardPrefs.decodePins("Gone,Undo,Undo"))
    }

    @Test fun heightStaysInRange() {
        assertEquals(0, KeyboardPrefs(heightStep = 0).resized(-1).heightStep)
        assertEquals(4, KeyboardPrefs(heightStep = 4).resized(1).heightStep)
        assertEquals(3, KeyboardPrefs().resized(1).heightStep)
    }

    @Test fun everyOptionSurvivesSavingAndLoading() {
        val prefs = KeyboardPrefs(
            sound = false, haptics = false, hapticStrength = HapticStrength.Strong, popups = false, autoCap = false,
            doubleSpace = false, capsLock = false, trackpad = false, numberHints = true, theme = KeyboardTheme.Dark,
            micMode = MicMode.HoldOnly, autoStart = true, warmMinutes = 15, trailingSpace = false, heightStep = 4,
            resizeHandle = false, oneHanded = OneHanded.Left, numberRow = true, longPressMs = 500, keyBorders = false,
            soundVolume = 80, symbolHints = true, layout = KeyLayout.Azerty, pins = listOf(ToolbarItem.Edit, ToolbarItem.ReadAloud),
            cue = true, maxMinutes = 15, muteOthers = true, livePreview = false, clipboard = false, clipImages = false,
            clipMaxItems = 500, clipMaxAgeDays = 0, noiseSuppressor = true, autoGain = true, echoCanceler = true, inputGain = 200,
        )
        val store = FakePreferences()
        prefs.write(store.edit()).commit()
        assertEquals(prefs, KeyboardPrefs.read(store))
        assertEquals(KeyboardPrefs(), KeyboardPrefs.read(FakePreferences()))
    }

    @Test fun badSavedValuesFallBackToDefaults() {
        val store = FakePreferences()
        store.edit().putInt("kb.heightStep", 40).putInt("kb.maxMinutes", 7).putString("kb.layout", "Dvorak").putInt("kb.clipMaxItems", 3).commit()
        val prefs = KeyboardPrefs.read(store)
        assertEquals(4, prefs.heightStep)
        assertEquals(6, prefs.maxMinutes)
        assertEquals(KeyLayout.Qwerty, prefs.layout)
        assertEquals(200, prefs.clipMaxItems)
    }

    @Test fun layoutsKeepTenKeyRowsAndHints() {
        for (layout in KeyLayout.entries) {
            val page = KeyboardLayout.letters(layout)
            assertEquals(10, page.rows[0].size)
            assertTrue(page.rows[1].size in 9..10)
            assertEquals(7, page.rows[2].size)
            assertEquals(page.rows.flatten().size, page.rows.flatten().distinct().size)
            assertEquals(page.rows[0][0].uppercase(), page.upper[0][0])
        }
        assertEquals("z", KeyboardLayout.letters(KeyLayout.Qwertz).rows[0][5])
        assertEquals("a", KeyboardLayout.letters(KeyLayout.Azerty).rows[0][0])
        assertEquals("1", KeyboardLayout.hint(0, 0, digits = true, symbols = false))
        assertNull(KeyboardLayout.hint(0, 0, digits = false, symbols = true))
        assertEquals("@", KeyboardLayout.hint(1, 0, digits = false, symbols = true))
        assertEquals("*", KeyboardLayout.hint(2, 0, digits = false, symbols = true))
        assertNull(KeyboardLayout.hint(2, 9, digits = true, symbols = true))
        assertEquals(listOf("@", "à"), KeyboardLayout.alternates("a", "@").take(2))
    }

    @Test fun soundVolumeAndReadAloudErrors() {
        assertEquals(0f, KeyFeedback.soundLevel(0), 0f)
        assertEquals(1f, KeyFeedback.soundLevel(150), 0f)
        assertEquals(0f, KeyFeedback.soundLevel(-5), 0f)
        assertEquals(.05f, KeyFeedback.soundLevel(1), 0f)
        assertEquals(.25f, KeyFeedback.soundLevel(50), .0001f)
        assertTrue(KeyFeedback.soundLevel(40) < .4f)
        assertTrue(KeyboardViewModel.unavailable("Read aloud is not available yet."))
        assertTrue(KeyboardViewModel.unavailable("Voice unavailable"))
        assertFalse(KeyboardViewModel.unavailable("The voice model failed to load."))
    }

    @Test fun deletingAWordKeepsEmojiWhole() {
        val long = "🌍" + "a".repeat(63)
        val seen = long.takeLast(WORD_LOOKBACK)
        assertTrue(seen.first().isLowSurrogate())
        assertEquals(long.codePointCount(0, long.length), lastWordPoints(seen))
        assertEquals(5, lastWordPoints("hello word "))
        assertEquals(2, lastWordPoints("hi 🌍🎉"))
        assertEquals(3, lastWordPoints("   "))
    }

    @Test fun finishOnlyStopsListeningAndBusyWorkRefusesANewStart() {
        val busy = listOf("transcribing", "cleaning", "inserting")
        val starts = listOf(DictationEvent.Toggle, DictationEvent.HoldDown)
        assertTrue(KeyboardViewModel.accepts(DictationEvent.HomeToggle, "listening"))
        (busy + listOf("idle", "done", "failed", "cancelled")).forEach { assertFalse(it, KeyboardViewModel.accepts(DictationEvent.HomeToggle, it)) }
        busy.forEach { phase -> starts.forEach { assertFalse(phase, KeyboardViewModel.accepts(it, phase)) } }
        listOf("idle", "listening", "done", "failed", "cancelled").forEach { assertTrue(it, KeyboardViewModel.accepts(DictationEvent.Toggle, it)) }
        busy.forEach { assertTrue(it, KeyboardViewModel.accepts(DictationEvent.HoldUp, it)) }
        busy.forEach { assertTrue(it, KeyboardViewModel.accepts(DictationEvent.Cancel, it)) }
    }

    @Test fun soundIsOnUntilSomeoneTurnsItOff() {
        val store = FakePreferences()
        assertTrue(KeyboardPrefs.read(store).sound)
        store.edit().putBoolean("kb.sound", false).commit()
        assertFalse(KeyboardPrefs.read(store).sound)
    }

    @Test fun vibrationFollowsTheChosenStrength() {
        val strengths = HapticStrength.entries.map(KeyFeedback::strength)
        assertEquals(listOf(.25f, .5f, 1f), strengths)
        assertEquals(listOf(Pulse(14, 93), Pulse(17, 147), Pulse(22, 255)), strengths.map { KeyFeedback.pulse(it, true) })
        assertEquals(listOf(12L, 18L, 30L), strengths.map { KeyFeedback.pulse(it, false).milliseconds })
        assertEquals(VibrationEffect.DEFAULT_AMPLITUDE, KeyFeedback.pulse(1f, false).amplitude)
        assertEquals(.4f, KeyFeedback.holdStrength(.25f), .0001f)
        assertEquals(1f, KeyFeedback.holdStrength(1f), 0f)
    }

    @Test fun newToolsPinAndAnEmptyBarStaysEmpty() {
        val added = listOf(ToolbarItem.Emoji, ToolbarItem.KeyboardSettings)
        assertEquals(added, KeyboardPrefs.decodePins("Emoji,KeyboardSettings"))
        assertTrue(KeyboardPrefs.DefaultPins.containsAll(added))
        val store = FakePreferences()
        KeyboardPrefs(pins = emptyList()).write(store.edit()).commit()
        assertEquals(emptyList<ToolbarItem>(), KeyboardPrefs.read(store).pins)
        KeyboardPrefs.read(store).copy(pins = KeyboardPrefs.DefaultPins).write(store.edit()).commit()
        assertEquals(KeyboardPrefs.DefaultPins, KeyboardPrefs.read(store).pins)
    }

    @Test fun onlyMessageFieldsGetTheEmojiKey() {
        val text = InputType.TYPE_CLASS_TEXT
        assertTrue(EditorTraits.chat(text or InputType.TYPE_TEXT_VARIATION_SHORT_MESSAGE, 0))
        assertTrue(EditorTraits.chat(text or InputType.TYPE_TEXT_VARIATION_LONG_MESSAGE or InputType.TYPE_TEXT_FLAG_MULTI_LINE, 0))
        assertTrue(EditorTraits.chat(text, EditorInfo.IME_ACTION_SEND))
        assertFalse(EditorTraits.chat(text, EditorInfo.IME_ACTION_SEND or EditorInfo.IME_FLAG_NO_ENTER_ACTION))
        assertFalse(EditorTraits.chat(text, EditorInfo.IME_ACTION_DONE))
        assertFalse(EditorTraits.chat(text or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, 0))
        assertFalse(EditorTraits.chat(InputType.TYPE_CLASS_NUMBER, EditorInfo.IME_ACTION_SEND))
        assertFalse(EditorTraits.chat(text or InputType.TYPE_TEXT_VARIATION_PASSWORD, EditorInfo.IME_ACTION_SEND))
    }

    @Test fun passwordAndPrivateFieldsAreNotLearned() {
        val text = InputType.TYPE_CLASS_TEXT
        val secret = listOf(
            text or InputType.TYPE_TEXT_VARIATION_PASSWORD, text or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            text or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD, InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD,
        )
        secret.forEach {
            assertTrue(EditorTraits.password(it))
            assertFalse(EditorTraits.learns(it, 0))
        }
        assertFalse(EditorTraits.password(InputType.TYPE_CLASS_PHONE))
        assertTrue(EditorTraits.learns(text, EditorInfo.IME_ACTION_SEND))
        assertFalse(EditorTraits.learns(text, EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING))
    }

    @Test fun tabletsStartAtSixHundred() {
        assertFalse(EditorTraits.tablet(599))
        assertTrue(EditorTraits.tablet(600))
    }

    @Test fun recentEmojiMoveToTheFrontAndStopAtTheLimit() {
        assertEquals(listOf("😀", "🎉"), RecentEmoji.add(listOf("🎉", "😀"), "😀"))
        assertEquals(listOf("❤️", "❤"), RecentEmoji.add(listOf("❤"), "❤️"))
        assertEquals(listOf("😀"), RecentEmoji.add(listOf("😀"), " "))
        val full = (0 until RecentEmoji.LIMIT).map { "e$it" }
        val next = RecentEmoji.add(full, "new")
        assertEquals(RecentEmoji.LIMIT, next.size)
        assertEquals("new", next.first())
        assertFalse("e31" in next)
    }

    @Test fun emojiStayWholeAndTextFacesAreNamed() {
        assertEquals(10, EmojiCategories.size)
        assertEquals("Text faces", EmojiCategories.single { it.wide }.title)
        assertTrue(EmojiCategories.all { category -> category.items.isNotEmpty() && category.items.none { it.isBlank() || ' ' in it } })
        assertTrue(EmojiCategories.any { "🐻‍❄️" in it.items })
    }
}

internal class FakePreferences : SharedPreferences {
    private val values = mutableMapOf<String, Any?>()

    override fun getAll(): MutableMap<String, *> = values
    override fun getString(key: String, default: String?): String? = values[key] as? String ?: default
    @Suppress("UNCHECKED_CAST")
    override fun getStringSet(key: String, default: MutableSet<String>?): MutableSet<String>? = values[key] as? MutableSet<String> ?: default
    override fun getInt(key: String, default: Int): Int = values[key] as? Int ?: default
    override fun getLong(key: String, default: Long): Long = values[key] as? Long ?: default
    override fun getFloat(key: String, default: Float): Float = values[key] as? Float ?: default
    override fun getBoolean(key: String, default: Boolean): Boolean = values[key] as? Boolean ?: default
    override fun contains(key: String): Boolean = key in values
    override fun registerOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
    override fun unregisterOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit

    override fun edit(): SharedPreferences.Editor = object : SharedPreferences.Editor {
        override fun putString(key: String, value: String?) = apply { values[key] = value }
        override fun putStringSet(key: String, value: MutableSet<String>?) = apply { values[key] = value }
        override fun putInt(key: String, value: Int) = apply { values[key] = value }
        override fun putLong(key: String, value: Long) = apply { values[key] = value }
        override fun putFloat(key: String, value: Float) = apply { values[key] = value }
        override fun putBoolean(key: String, value: Boolean) = apply { values[key] = value }
        override fun remove(key: String) = apply { values.remove(key) }
        override fun clear() = apply { values.clear() }
        override fun commit() = true
        override fun apply() = Unit
    }
}
