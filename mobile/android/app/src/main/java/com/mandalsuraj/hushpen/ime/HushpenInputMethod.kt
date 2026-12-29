package com.mandalsuraj.hushpen.ime

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.ComponentCallbacks2
import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.os.SystemClock
import android.inputmethodservice.InputMethodService
import android.text.InputType
import android.text.TextUtils
import android.util.Log
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputContentInfo
import android.view.inputmethod.InputMethodManager
import android.graphics.Color
import androidx.compose.runtime.mutableStateOf
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.compose.ui.platform.ComposeView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeViewModelStoreOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.download.DownloadService
import com.mandalsuraj.hushpen.ime.clipboard.ClipPolicy
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.abs
import kotlin.math.roundToInt

internal const val WORD_LOOKBACK = 64

/** The last word before the cursor, with the spaces after it. A very long one is cut at [WORD_LOOKBACK], but never inside an emoji. */
internal fun lastWord(before: String): String {
    val near = before.takeLast(WORD_LOOKBACK).dropWhile { it.isLowSurrogate() }
    return near.substring(near.trimEnd().dropLastWhile { !it.isWhitespace() }.length)
}

/** Android also calls this each time the keyboard closes (UI_HIDDEN, 20), and that says nothing about the memory. */
@Suppress("DEPRECATION")
internal fun lowMemory(level: Int): Boolean =
    level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW && level != ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN

class HushpenInputMethod : InputMethodService(), LifecycleOwner, ViewModelStoreOwner, SavedStateRegistryOwner, KeyboardEditor {
    private val life = LifecycleRegistry(this)
    private val saved = SavedStateRegistryController.create(this)
    override val lifecycle: Lifecycle get() = life
    override val viewModelStore = ViewModelStore()
    override val savedStateRegistry: SavedStateRegistry get() = saved.savedStateRegistry
    private lateinit var model: KeyboardViewModel
    private var receipt: InsertReceipt? = null
    private var parts: PartsInPlace? = null

    /** A selection that [endParts] took back. The app can still report it afterwards. */
    private var passing: Pair<Int, Int>? = null
    private val around = TextAround()
    private val asking = Dispatchers.IO.limitedParallelism(1)
    private var question: Job? = null
    private val enterKey = mutableStateOf(EnterKey.Return)
    private val traits = mutableStateOf(EditorTraits())
    private var lastSpace = 0L
    private var cover = 0

    /** The app and the kind of text of the field the keyboard was last open in, and until when it may come back. */
    private var field: Pair<String?, Int>? = null
    private var rebuiltBy = 0L

    override fun onCreate() {
        super.onCreate()
        saved.performAttach()
        saved.performRestore(null)
        life.handleLifecycleEvent(Lifecycle.Event.ON_CREATE)
        val repository = (application as PhoneApplication).repository
        model = ViewModelProvider(this, object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T = KeyboardViewModel(applicationContext, repository) as T
        })[KeyboardViewModel::class.java]
        model.editor = this
        model.clipboard.start()
        offers = WordOffers(this) { word, words -> if (word == offeredFor) model.setWords(words) }
    }

    private lateinit var offers: WordOffers
    private var offeredFor = ""

    /** Asks the spell checker about the word that [before] ends with, where the field and the settings allow it. */
    private fun suggest(before: String?) {
        val info = currentInputEditorInfo
        val allowed = model.prefs.value.suggestions && info != null && !around.selected && suggestable(info.inputType, info.imeOptions)
        offeredFor = if (allowed) wordAtEnd(before.orEmpty()) else ""
        offers.ask(offeredFor)
    }

    private fun pickWord(word: String) {
        val connection = currentInputConnection ?: return
        val typed = wordAtEnd(textBefore(WORD_LOOKBACK).orEmpty())
        // The cursor can have moved since the words were offered.
        if (typed.isEmpty() || typed != offeredFor || selecting()) return
        receipt = null
        lastSpace = 0L
        connection.beginBatchEdit()
        // With the cursor inside a word, the rest of that word goes too.
        val rest = textAfter(WORD_LOOKBACK).orEmpty().takeWhile { it.isLetter() || it == '\'' || it == '\u2019' }
        delete(typed.length)
        if (rest.isNotEmpty()) {
            around.forget()
            connection.deleteSurroundingText(0, rest.length)
        }
        commit("$word ")
        connection.endBatchEdit()
        model.typed(" ")
        model.setUndo(false)
        follow()
    }

    /** As on iOS, the app stays in view on a phone held sideways. */
    override fun onEvaluateFullscreenMode() = false

    /**
     * The clear space over the board is only for popups. The app keeps its room and its touches there. The open quick
     * settings stand higher than the keys: they cover the app and take the touches, but the app does not move for them.
     */
    override fun onComputeInsets(outInsets: Insets) {
        super.onComputeInsets(outInsets)
        if (!isInputViewShown) return
        val decor = window.window?.decorView ?: return
        val board = outInsets.contentTopInsets + (KeyMetrics.Headroom.value * resources.displayMetrics.density).roundToInt()
        outInsets.contentTopInsets = board + cover
        outInsets.visibleTopInsets = board + cover
        outInsets.touchableInsets = Insets.TOUCHABLE_INSETS_REGION
        outInsets.touchableRegion.set(0, board, decor.width, decor.height)
    }

    override fun onCreateInputView(): View {
        val win = checkNotNull(window.window)
        WindowCompat.setDecorFitsSystemWindows(win, false)
        @Suppress("DEPRECATION")
        win.navigationBarColor = Color.TRANSPARENT
        win.isNavigationBarContrastEnforced = false
        win.decorView.apply {
            setViewTreeLifecycleOwner(this@HushpenInputMethod)
            setViewTreeViewModelStoreOwner(this@HushpenInputMethod)
            setViewTreeSavedStateRegistryOwner(this@HushpenInputMethod)
        }
        return ComposeView(this).apply {
            // Keys are touched, never focused. With a hardware keyboard Android would give one of them the focus.
            descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
            val actions = KeyboardActions(
                type = ::type, space = ::space, backspace = ::backspace, deleteWord = ::deleteWord, enter = ::enter,
                moveCursor = ::moveCursor, moveLines = { moveCursor(it, vertical = true) },
                otherKeyboards = ::otherKeyboards, switchTo = ::switchTo, showKeyboardPicker = ::showKeyboardPicker,
                undo = { editHistory(redo = false) }, redo = { editHistory(redo = true) },
                openSettings = { open(MainActivity.OPEN_KEYBOARD_SETTINGS) },
                openApp = { open(pageFor(model.state.value.notice) ?: Intent.ACTION_MAIN) },
                hide = { requestHideSelf(0) }, openModels = { open(DownloadService.OPEN_MODELS) }, pickWord = ::pickWord,
            )
            setContent { HushpenKeyboard(model, enterKey.value, actions, traits.value, ::tintBars) { cover = it } }
        }
    }

    private fun tintBars(dark: Boolean) {
        val win = window.window ?: return
        WindowInsetsControllerCompat(win, win.decorView).isAppearanceLightNavigationBars = !dark
    }

    override fun onStartInput(attribute: EditorInfo, restarting: Boolean) {
        super.onStartInput(attribute, restarting)
        receipt = null
        // After a turn of the screen the same text goes on.
        if (!restarting && !returns(attribute)) parts = null
        suggest(null)
        // Up to Android 12 a field that starts again can describe itself as it was before the app changed its text.
        val old = restarting && Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU
        around.open(attribute.initialSelStart, attribute.initialSelEnd, old)
        // Many apps send the text around the cursor along, so there is nothing to ask for.
        if (!old && readable(attribute)) {
            val given = EditorInfoCompat.getInitialTextBeforeCursor(attribute, TextAround.ASK, 0)
            if (given?.length == minOf(around.start, around.end, TextAround.ASK)) around.learnBefore(given, around.change)
            around.learnAfter(EditorInfoCompat.getInitialTextAfterCursor(attribute, TextAround.ASK, 0), around.change)
        }
        lastSpace = 0L
        when {
            // Nothing is decided yet: the field comes in a moment, or the time for it runs out.
            returns(attribute) && attribute.inputType == InputType.TYPE_NULL -> Unit
            // The same editor connects again. Keep a running dictation alive through it.
            model.inputOpen && (restarting || returns(attribute)) -> {
                // The page is back. Its keyboard may still go down and up once.
                if (!restarting) rebuiltBy = minOf(rebuiltBy, SystemClock.uptimeMillis() + RETURN_MS)
                model.refreshInput(allowsDictation(attribute))
            }
            else -> model.openInput(allowsDictation(attribute), ::insertDictation)
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        if (isInputViewShown) rebuiltBy = SystemClock.uptimeMillis() + REBUILD_MS
        super.onConfigurationChanged(newConfig)
    }

    /**
     * When the screen turns, or changes between Light and Dark, the app builds its page again: its field closes and
     * opens, and Android takes it for a new one. The keyboard goes on as if nothing had closed. Some apps choose the
     * field only a moment after the page is back, and the page has none until then.
     */
    private fun returns(info: EditorInfo): Boolean =
        rebuilding() && field?.first == info.packageName && (info.inputType == InputType.TYPE_NULL || info.inputType == field?.second)

    private fun rebuilding() = SystemClock.uptimeMillis() < rebuiltBy

    private fun closeInput() = model.closeInput(if (rebuilding()) RETURN_MS else 0)

    private fun allowsDictation(attribute: EditorInfo): Boolean = !EditorTraits.password(attribute.inputType)

    /** A password stays with its app, and a field with no text type has no text to read. */
    private fun readable(info: EditorInfo?): Boolean = info != null && info.inputType != InputType.TYPE_NULL && !EditorTraits.password(info.inputType)

    override fun onStartInputView(info: EditorInfo, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        enterKey.value = EnterKey.of(info)
        val back = returns(info)
        if (!back) field = info.packageName to info.inputType
        val same = restarting || back
        val stickers = Stickers.back()
        traits.value = EditorTraits.of(info, if (same) traits.value.opening else Opening(stickers))
        if (model.inputOpen) model.refreshInput(allowsDictation(info))
        else model.openInput(allowsDictation(info), ::insertDictation)
        if (!same && traits.value.field == KeyField.Numeric && !model.state.value.symbols) model.symbols()
        life.handleLifecycleEvent(Lifecycle.Event.ON_START)
        life.handleLifecycleEvent(Lifecycle.Event.ON_RESUME)
        model.autoShift(info.isText && info.initialCapsMode != 0)
        follow()
        model.setSelection(around.selected)
        model.clipboard.start()
        model.warm()
        if (!same && !stickers && model.prefs.value.autoStart && model.state.value.canDictate && model.state.value.phase == "idle") model.toggle()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (lowMemory(level)) model.releaseNow()
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        if (life.currentState.isAtLeast(Lifecycle.State.RESUMED)) life.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE)
        if (life.currentState.isAtLeast(Lifecycle.State.STARTED)) life.handleLifecycleEvent(Lifecycle.Event.ON_STOP)
        model.clipboard.trim()
        Stickers.trim()
        closeInput()
        receipt = null
        super.onFinishInputView(finishingInput)
    }

    override fun onFinishInput() {
        closeInput()
        receipt = null
        suggest(null)
        super.onFinishInput()
    }

    override fun onUpdateSelection(oldSelStart: Int, oldSelEnd: Int, newSelStart: Int, newSelEnd: Int, candidatesStart: Int, candidatesEnd: Int) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)
        val passed = passing
        passing = null
        if (passed == minOf(newSelStart, newSelEnd) to maxOf(newSelStart, newSelEnd)) return
        val known = around.change
        around.reported(newSelStart, newSelEnd)
        if (receipt?.let { around.start != it.end || around.selected } == true) receipt = null
        model.setUndo(receipt?.redo == false)
        model.setSelection(around.selected)
        if (around.selected) suggest(null)
        if (around.change != known && !around.selected) follow()
    }

    /** Capitals follow the text before the cursor. The app is asked only when that text is not known, and no key waits for its answer. */
    private fun follow() {
        question?.cancel()
        val info = currentInputEditorInfo ?: return
        val known = around.before(WORD_LOOKBACK)
        if (known != null || !readable(info)) {
            suggest(known)
            return model.autoShift(known != null && info.capitalAfter(known))
        }
        val connection = currentInputConnection ?: return
        val since = around.change
        val checkSelection = around.needsSelectionCheck
        question = lifecycleScope.launch {
            val (before, selectionLength) = withContext(asking) {
                val left = connection.getTextBeforeCursor(TextAround.ASK, 0)
                val length = if (checkSelection && left != null && left.length < TextAround.ASK)
                    connection.getSelectedText(0)?.length else null
                left to length
            }
            if (since != around.change) return@launch
            around.learnBefore(before, since, selectionLength ?: 0)
            if (checkSelection) model.setSelection(around.selected)
            if (since == around.change) suggest(before?.toString())
            model.autoShift(before != null && info.capitalAfter(before))
        }
    }

    /** The flags for capitals mean something else in a field for numbers. */
    private val EditorInfo.isText get() = EditorTraits.text(inputType)

    private fun EditorInfo.capitalAfter(text: CharSequence) = isText && TextUtils.getCapsMode(text, text.length, inputType) != 0

    /** At least [reach] characters before the cursor, or all there are. This waits for the app when the keyboard does not know them. */
    private fun textBefore(reach: Int): String? = around.before(reach) ?: if (!readable(currentInputEditorInfo)) null else {
        currentInputConnection?.getTextBeforeCursor(TextAround.ASK, 0)?.toString()?.also { around.learnBefore(it, around.change) }
    }

    private fun textAfter(reach: Int): String? = around.after(reach) ?: if (!readable(currentInputEditorInfo)) null else {
        currentInputConnection?.getTextAfterCursor(TextAround.ASK, 0)?.toString()?.also { around.learnAfter(it, around.change) }
    }

    /** The same for a deletion. An app that has not confirmed the last keys can have refused them, so it is asked, or too much would go. */
    private fun sureBefore(reach: Int): String? {
        if (!around.settled) around.doubt()
        return textBefore(reach)
    }

    /** Only an app that does not say where its cursor is gets asked. */
    private fun selecting(): Boolean = if (around.start < 0) !currentInputConnection?.getSelectedText(0).isNullOrEmpty() else around.selected

    /**
     * Every change is noted before it is sent. Up to Android 13 a text field of Hushpen itself says where its cursor is
     * while the call still runs, and a change noted after that would count twice.
     */
    private fun commit(text: String): Boolean {
        around.typed(text)
        model.changed()
        return currentInputConnection?.commitText(text, 1) == true
    }

    private fun delete(units: Int) {
        around.deleted(units)
        model.changed()
        currentInputConnection?.deleteSurroundingText(units, 0)
    }

    private fun type(text: String): Boolean {
        receipt = null
        lastSpace = 0L
        val sent = commit(text)
        model.typed(text)
        follow()
        return sent
    }

    /** Replace only the word Android checked, in an editor that allows automatic corrections.
     * The cursor may have moved since the answer arrived. Keep the original for Undo. */
    private fun correctOnSpace(connection: InputConnection): Boolean {
        val correction = offers.correction ?: return false
        val prefs = model.prefs.value
        val info = currentInputEditorInfo ?: return false
        if (!prefs.autoCorrect || !prefs.suggestions || !suggestable(info.inputType, info.imeOptions) ||
            info.inputType and InputType.TYPE_TEXT_FLAG_AUTO_CORRECT == 0 || around.selected || !around.settled
        ) return false
        val word = offeredFor
        val end = around.end
        val start = end - word.length
        if (start < 0 || word.isEmpty()) return false
        val before = connection.getTextBeforeCursor(WORD_LOOKBACK, 0)?.toString() ?: return false
        val after = connection.getTextAfterCursor(1, 0) ?: return false
        if (!atWordEnd(before, after, word) || !connection.getSelectedText(0).isNullOrEmpty()) return false
        val replacement = "$correction "
        connection.beginBatchEdit()
        try {
            if (!connection.setSelection(start, end)) return false
            if (connection.getSelectedText(0)?.toString() != word || !connection.commitText(replacement, 1)) {
                connection.setSelection(end, end)
                return false
            }
            val cursor = start + replacement.length
            around.open(cursor, cursor)
            receipt = InsertReceipt(replacement, cursor, before.dropLast(word.length).takeLast(RECEIPT), word)
            model.changed()
            return true
        } finally {
            connection.endBatchEdit()
        }
    }

    /** Space, or a period and space when space is tapped twice quickly after a word, as on iOS. */
    private fun space() {
        receipt = null
        val connection = currentInputConnection ?: return
        val now = SystemClock.uptimeMillis()
        val quick = model.prefs.value.doubleSpace && now - lastSpace < DOUBLE_SPACE_MS
        val before = if (quick) sureBefore(2)?.takeLast(2) else null
        if (before != null && before.length == 2 && before[1] == ' ' && before[0].isLetterOrDigit()) {
            connection.beginBatchEdit()
            delete(1)
            commit(". ")
            connection.endBatchEdit()
            lastSpace = 0L
        } else {
            if (!correctOnSpace(connection)) commit(" ")
            lastSpace = now
        }
        model.typed(" ")
        model.setUndo(receipt != null)
        follow()
    }

    private fun backspace() {
        receipt = null
        lastSpace = 0L
        val connection = currentInputConnection ?: return
        when {
            currentInputEditorInfo?.inputType == InputType.TYPE_NULL -> sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
            selecting() -> commit("")
            else -> {
                val known = textBefore(TextAround.CHARACTER)?.takeLast(TextAround.CHARACTER)
                val before = if (known != null && hasLongCharacters(known)) sureBefore(TextAround.CHARACTER) else known
                // Some fields wait for this call also when nothing is before the cursor, such as the boxes of a code.
                val units = before?.let { lastCharacter(it).length.coerceAtLeast(1) }
                if (units != null) delete(units) else {
                    around.forget()
                    model.changed()
                    connection.deleteSurroundingTextInCodePoints(1, 0)
                }
            }
        }
        model.setUndo(false)
        follow()
    }

    /** Deletes back to the start of the previous word, with the spaces after it. */
    private fun deleteWord() {
        val word = if (selecting()) "" else lastWord(sureBefore(WORD_LOOKBACK).orEmpty())
        if (word.isEmpty()) return backspace()
        receipt = null
        lastSpace = 0L
        delete(word.length)
        model.setUndo(false)
        follow()
    }

    /** One selection update per sample. Never block a drag on an editor text query. */
    private fun moveCursor(steps: Int, vertical: Boolean = false) {
        if (steps == 0) return
        receipt = null
        model.setUndo(false)
        lastSpace = 0L
        val connection = currentInputConnection ?: return
        val reach = (abs(steps) * TextAround.CHARACTER).coerceAtMost(TextAround.ASK)
        val text = if (steps < 0) around.before(reach) else around.after(reach)
        if (!vertical && text != null && readable(currentInputEditorInfo)) {
            val units = cursorMove(text, steps)
            if (units == 0 && !around.selected) return
            around.moved(units)
            if (connection.setSelection(around.start, around.end)) return follow()
        }
        // Only the editor knows its wrapped lines. Wait for its selection report before using the cache again.
        around.forget()
        val arrow = when {
            vertical -> if (steps < 0) KeyEvent.KEYCODE_DPAD_UP else KeyEvent.KEYCODE_DPAD_DOWN
            steps < 0 -> KeyEvent.KEYCODE_DPAD_LEFT
            else -> KeyEvent.KEYCODE_DPAD_RIGHT
        }
        repeat(abs(steps)) { sendDownUpKeyEvents(arrow) }
    }

    /** Text fields, web pages and most editors undo with the shortcut of a hardware keyboard. In a terminal it means something else. */
    private fun shortcut(code: Int, meta: Int) {
        if (currentInputEditorInfo?.inputType == InputType.TYPE_NULL) return
        val connection = currentInputConnection ?: return
        val now = SystemClock.uptimeMillis()
        for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
            connection.sendKeyEvent(KeyEvent(now, now, action, code, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0, KeyEvent.FLAG_SOFT_KEYBOARD or KeyEvent.FLAG_KEEP_TOUCH_MODE))
        }
        around.forget()
    }

    /** The other keyboards the user turned on. Helpers without keys, such as voice typing, are not in the list. */
    private fun otherKeyboards(): List<OtherKeyboard> = getSystemService(InputMethodManager::class.java)?.enabledInputMethodList.orEmpty()
        .filter { other -> other.packageName != packageName && (other.subtypeCount == 0 || (0 until other.subtypeCount).any { !other.getSubtypeAt(it).isAuxiliary }) }
        .map { OtherKeyboard(it.id, it.loadLabel(packageManager).toString()) }

    private fun switchTo(other: OtherKeyboard) = try {
        switchInputMethod(other.id)
    } catch (error: IllegalArgumentException) {
        Log.w("Hushpen", "The other keyboard is gone.", error)
        showKeyboardPicker()
    }

    private fun showKeyboardPicker() {
        getSystemService(InputMethodManager::class.java)?.showInputMethodPicker()
    }

    private fun enter() {
        receipt = null
        lastSpace = 0L
        val info = currentInputEditorInfo ?: return
        val action = info.imeOptions and EditorInfo.IME_MASK_ACTION
        val allowAction = info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION == 0
        when {
            allowAction && !info.actionLabel.isNullOrEmpty() -> currentInputConnection?.performEditorAction(info.actionId)
            allowAction && action != EditorInfo.IME_ACTION_NONE && action != EditorInfo.IME_ACTION_UNSPECIFIED -> currentInputConnection?.performEditorAction(action)
            else -> if (commit("\n")) follow()
        }
        model.setUndo(false)
    }

    override fun selectedText(): String =
        if (readable(currentInputEditorInfo) && selecting()) currentInputConnection?.getSelectedText(0)?.toString().orEmpty() else ""

    override fun selectionStart() = minOf(around.start, around.end)

    override fun replaceSelection(original: String, start: Int, text: String): Boolean =
        start >= 0 && selectionStart() == start && selectedText() == original && insert(text, joined = false)

    override fun beginParts(original: String) {
        passing = null
        val start = selectionStart()
        parts = if (start < 0) null else PartsInPlace(start, original, textBefore(RECEIPT)?.takeLast(RECEIPT).orEmpty())
    }

    private fun field(connection: InputConnection) = object : PartsField {
        override fun selected() = connection.getSelectedText(0)?.toString()
        override fun select(start: Int, end: Int) = connection.setSelection(start, end)
        override fun commit(text: String) = connection.commitText(text, 1)
    }

    override fun placePart(part: String, text: String): PartPlace {
        val run = parts ?: return PartPlace.OnlyWhole
        val connection = currentInputConnection ?: return PartPlace.Changed
        val known = run.selection
        if (selectionStart() != known.first || maxOf(around.start, around.end) != known.second) return PartPlace.Changed
        receipt = null
        connection.beginBatchEdit()
        val place = try {
            run.place(part, text, field(connection)).also {
                val (from, to) = run.selection
                if (known != run.selection) around.open(from, to)
            }
        } finally {
            connection.endBatchEdit()
        }
        if (place == PartPlace.Done && part != text) {
            model.changed()
            model.setUndo(false)
        }
        return place
    }

    override fun endParts(): Boolean {
        val run = parts ?: return false
        parts = null
        if (!run.changed) return false
        val connection = currentInputConnection ?: return true
        val last = run.selection
        connection.beginBatchEdit()
        val there = try {
            run.finish(around.start to around.end, field(connection)).also { if (it) around.open(run.end, run.end) }
        } finally {
            connection.endBatchEdit()
        }
        if (there) {
            passing = last.takeIf { it != run.end to run.end }
            receipt = InsertReceipt(run.now, run.end, run.before, run.original)
        }
        model.setUndo(there)
        follow()
        return true
    }

    override fun paste(text: String): Boolean = insert(text, joined = false)

    /** An app can take up to two seconds to accept a picture. The keys do not wait for it. */
    override suspend fun pasteImage(file: File, mime: String): Boolean {
        val uri = ClipboardProvider.uri(this, file)
        val connection = currentInputConnection
        if (connection != null && ClipPolicy.accepts(currentInputEditorInfo?.contentMimeTypes, mime)) {
            val content = InputContentInfo(uri, ClipDescription(file.name, arrayOf(mime)), null)
            if (withContext(asking) { connection.commitContent(content, InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION, null) }) return true
        }
        val manager = getSystemService(ClipboardManager::class.java) ?: return false
        manager.setPrimaryClip(ClipData.newUri(contentResolver, file.name, uri))
        model.notice("Image copied. Paste it in the app.")
        return true
    }

    private fun insertDictation(spoken: String): Boolean = insert(spoken, joined = true)

    private fun insert(spoken: String, joined: Boolean): Boolean {
        val before = textBefore(RECEIPT)?.takeLast(RECEIPT).orEmpty()
        val replaced = selectedText()
        val text = if (joined) spaced(spoken, before, replaced) else spoken
        val start = minOf(around.start, around.end)
        val certain = start >= 0 && text.isNotEmpty() && (!around.selected || replaced.isNotEmpty())
        receipt = null
        if (!commit(text)) return false
        if (certain) receipt = InsertReceipt(text, start + text.length, before, replaced)
        model.setUndo(receipt != null)
        follow()
        return true
    }

    /** Joins dictated text to the words around it: a space before when needed, and one after if chosen. */
    private fun spaced(text: String, before: String, replaced: String): String {
        if (text.isEmpty()) return text
        val lead = replaced.isEmpty() && before.isNotEmpty() && !before.last().isWhitespace() &&
            !text.first().isWhitespace() && text.first() !in ",.;:!?)"
        val trail = model.prefs.value.trailingSpace && !text.last().isWhitespace()
        return (if (lead) " " else "") + text + (if (trail) " " else "")
    }

    private fun editHistory(redo: Boolean) {
        val connection = currentInputConnection ?: return
        val inserted = receipt
        if (inserted == null || inserted.redo != redo) {
            receipt = null
            shortcut(KeyEvent.KEYCODE_Z, KeyEvent.META_CTRL_ON or (if (redo) KeyEvent.META_SHIFT_ON else 0))
            model.changed(undone = !redo)
            model.setUndo(false)
            return
        }
        val actual = connection.getTextBeforeCursor(inserted.before.length + inserted.text.length, 0)?.toString()
        receipt = null
        if (actual != null && inserted.matches(around.start, around.end, actual)) {
            val start = inserted.end - inserted.text.length
            connection.beginBatchEdit()
            try {
                if (connection.setSelection(start, inserted.end)) {
                    if (connection.commitText(inserted.replaced, 1)) {
                        val inverse = inserted.reversed()
                        around.open(inverse.end, inverse.end)
                        receipt = inverse
                        model.changed(undone = !redo)
                    } else {
                        connection.setSelection(inserted.end, inserted.end)
                    }
                }
            } finally {
                connection.endBatchEdit()
            }
        }
        if (receipt == null) model.notice(if (redo) "Redo is unavailable." else "Undo is unavailable.")
        model.setUndo(receipt?.redo == false)
        follow()
    }

    private fun open(action: String) {
        val intent = Intent(this, MainActivity::class.java)
            .setAction(action)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        try {
            startActivity(intent)
        } catch (error: RuntimeException) {
            Log.w("Hushpen", "The app did not open.", error)
            return model.notice("Hushpen did not open.")
        }
        requestHideSelf(0)
    }

    private companion object {
        const val DOUBLE_SPACE_MS = 600L

        /** A slow phone needs seconds to build a page again: 6 s were measured. */
        const val REBUILD_MS = 10_000L

        /** How long a field that closed then has to come back. The microphone can stay on this long without a keyboard. */
        const val RETURN_MS = 5_000L

        /** How much of the text before a dictation Undo compares. */
        const val RECEIPT = 32
    }

    override fun onDestroy() {
        model.editor = null
        offers.close()
        viewModelStore.clear()
        life.handleLifecycleEvent(Lifecycle.Event.ON_DESTROY)
        super.onDestroy()
    }
}
