package com.mandalsuraj.hushpen.ime

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.ComponentCallbacks2
import android.content.Intent
import android.os.SystemClock
import android.inputmethodservice.InputMethodService
import android.text.InputType
import android.util.Log
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputContentInfo
import android.view.inputmethod.InputMethodManager
import android.graphics.Color
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.unit.dp
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.compose.ui.platform.ComposeView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeViewModelStoreOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.ime.clipboard.ClipPolicy
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardHub
import java.io.File
import kotlin.math.roundToInt

internal const val WORD_LOOKBACK = 64

internal fun lastWordPoints(before: String): Int {
    val word = before.trimEnd().dropLastWhile { !it.isWhitespace() }
    return before.codePointCount(word.length, before.length)
}

class HushpenInputMethod : InputMethodService(), LifecycleOwner, ViewModelStoreOwner, SavedStateRegistryOwner, KeyboardEditor {
    private val life = LifecycleRegistry(this)
    private val saved = SavedStateRegistryController.create(this)
    override val lifecycle: Lifecycle get() = life
    override val viewModelStore = ViewModelStore()
    override val savedStateRegistry: SavedStateRegistry get() = saved.savedStateRegistry
    private lateinit var model: KeyboardViewModel
    private var receipt: InsertReceipt? = null
    private var selectionStart = -1
    private var selectionEnd = -1
    private val enterKey = mutableStateOf(EnterKey.Return)
    private val traits = mutableStateOf(EditorTraits())
    private val systemBars = mutableStateOf(PaddingValues(0.dp))
    private var lastSpace = 0L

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
    }

    /** As on iOS, the app stays in view on a phone held sideways. */
    override fun onEvaluateFullscreenMode() = false

    /** The clear space over the board is only for popups. The app keeps its room and its touches there. */
    override fun onComputeInsets(outInsets: Insets) {
        super.onComputeInsets(outInsets)
        if (!isInputViewShown) return
        val clear = (KeyMetrics.Headroom.value * resources.displayMetrics.density).roundToInt()
        outInsets.contentTopInsets += clear
        outInsets.visibleTopInsets += clear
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
            ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets -> readInsets(insets); insets }
            val actions = KeyboardActions(
                type = ::type, space = ::space, backspace = ::backspace, deleteWord = ::deleteWord, enter = ::enter,
                moveCursor = ::moveCursor, otherKeyboards = ::otherKeyboards, switchTo = ::switchTo, showKeyboardPicker = ::showKeyboardPicker,
                undo = ::undo, openSettings = { open(MainActivity.OPEN_KEYBOARD_SETTINGS) }, openApp = { open(Intent.ACTION_MAIN) },
            )
            setContent { HushpenKeyboard(model, enterKey.value, actions, traits.value, systemBars.value, ::tintBars) }
        }
    }

    private fun readInsets(insets: WindowInsetsCompat) {
        val bars = insets.getInsets(WindowInsetsCompat.Type.navigationBars() or WindowInsetsCompat.Type.tappableElement())
        val gap = insets.getInsets(WindowInsetsCompat.Type.displayCutout())
        val d = resources.displayMetrics.density
        systemBars.value = PaddingValues(
            start = (maxOf(bars.left, gap.left) / d).dp, end = (maxOf(bars.right, gap.right) / d).dp, bottom = (bars.bottom / d).dp,
        )
    }

    private fun tintBars(dark: Boolean) {
        val win = window.window ?: return
        WindowInsetsControllerCompat(win, win.decorView).isAppearanceLightNavigationBars = !dark
    }

    override fun onStartInput(attribute: EditorInfo, restarting: Boolean) {
        super.onStartInput(attribute, restarting)
        receipt = null
        selectionStart = attribute.initialSelStart
        selectionEnd = attribute.initialSelEnd
        lastSpace = 0L
        traits.value = EditorTraits.of(attribute, traits.value.session + if (restarting) 0 else 1)
        // A restart is the same editor reconnecting. Keep a running dictation alive through it.
        if (restarting && model.inputOpen) model.refreshInput(allowsDictation(attribute))
        else model.openInput(allowsDictation(attribute), ::insertDictation)
    }

    private fun allowsDictation(attribute: EditorInfo): Boolean = !EditorTraits.password(attribute.inputType)

    override fun onStartInputView(info: EditorInfo, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        enterKey.value = EnterKey.of(info)
        traits.value = EditorTraits.of(info, traits.value.session)
        window.window?.decorView?.rootWindowInsets?.let { readInsets(WindowInsetsCompat.toWindowInsetsCompat(it)) }
        if (!model.inputOpen) {
            model.openInput(allowsDictation(info), ::insertDictation)
        }
        life.handleLifecycleEvent(Lifecycle.Event.ON_START)
        life.handleLifecycleEvent(Lifecycle.Event.ON_RESUME)
        updateShift()
        model.setSelection(selectionStart != selectionEnd)
        model.clipboard.start()
        model.warm()
        if (!restarting && model.prefs.value.autoStart && model.state.value.canDictate && model.state.value.phase == "idle") model.toggle()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        @Suppress("DEPRECATION")
        if (level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) model.releaseNow()
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        if (life.currentState.isAtLeast(Lifecycle.State.RESUMED)) life.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE)
        if (life.currentState.isAtLeast(Lifecycle.State.STARTED)) life.handleLifecycleEvent(Lifecycle.Event.ON_STOP)
        model.clipboard.trim()
        model.closeInput()
        receipt = null
        super.onFinishInputView(finishingInput)
    }

    override fun onFinishInput() {
        model.closeInput()
        receipt = null
        super.onFinishInput()
    }

    override fun onUpdateSelection(oldSelStart: Int, oldSelEnd: Int, newSelStart: Int, newSelEnd: Int, candidatesStart: Int, candidatesEnd: Int) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd)
        selectionStart = newSelStart
        selectionEnd = newSelEnd
        if (receipt?.let { newSelStart != it.end || newSelEnd != it.end } == true) receipt = null
        model.setUndo(receipt != null)
        model.setSelection(newSelStart != newSelEnd)
        if (newSelStart == newSelEnd) updateShift()
    }

    private fun updateShift() {
        val info = currentInputEditorInfo ?: return
        val connection = currentInputConnection ?: return
        model.autoShift(info.inputType != InputType.TYPE_NULL && connection.getCursorCapsMode(info.inputType) != 0)
    }

    private fun type(text: String): Boolean {
        receipt = null
        lastSpace = 0L
        val sent = currentInputConnection?.commitText(text, 1) == true
        model.typed(text)
        return sent
    }

    /** Space, or a period and space when space is tapped twice quickly after a word, as on iOS. */
    private fun space() {
        receipt = null
        val connection = currentInputConnection ?: return
        val now = SystemClock.uptimeMillis()
        val before = connection.getTextBeforeCursor(2, 0)
        val period = model.prefs.value.doubleSpace && now - lastSpace < DOUBLE_SPACE_MS &&
            before != null && before.length == 2 && before[1] == ' ' && before[0].isLetterOrDigit()
        if (period) {
            connection.beginBatchEdit()
            connection.deleteSurroundingText(1, 0)
            connection.commitText(". ", 1)
            connection.endBatchEdit()
            lastSpace = 0L
        } else {
            connection.commitText(" ", 1)
            lastSpace = now
        }
        model.typed(" ")
    }

    private fun backspace() {
        receipt = null
        lastSpace = 0L
        val connection = currentInputConnection ?: return
        when {
            currentInputEditorInfo?.inputType == InputType.TYPE_NULL -> sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
            !connection.getSelectedText(0).isNullOrEmpty() -> connection.commitText("", 1)
            else -> connection.deleteSurroundingTextInCodePoints(1, 0)
        }
        model.setUndo(false)
    }

    /** Deletes back to the start of the previous word, with the spaces after it. */
    private fun deleteWord() {
        receipt = null
        lastSpace = 0L
        val connection = currentInputConnection ?: return
        val before = connection.getTextBeforeCursor(WORD_LOOKBACK, 0)?.toString()
        if (before.isNullOrEmpty() || !connection.getSelectedText(0).isNullOrEmpty()) return backspace()
        connection.deleteSurroundingTextInCodePoints(lastWordPoints(before), 0)
        model.setUndo(false)
    }

    /** Moves the cursor by characters for the space bar trackpad. Falls back to arrow keys. */
    private fun moveCursor(offset: Int) {
        if (offset == 0) return
        receipt = null
        lastSpace = 0L
        val connection = currentInputConnection ?: return
        if (selectionEnd < 0 || currentInputEditorInfo?.inputType == InputType.TYPE_NULL) {
            repeat(kotlin.math.abs(offset)) { sendDownUpKeyEvents(if (offset < 0) KeyEvent.KEYCODE_DPAD_LEFT else KeyEvent.KEYCODE_DPAD_RIGHT) }
            return
        }
        val from = if (offset < 0) minOf(selectionStart, selectionEnd) else maxOf(selectionStart, selectionEnd)
        val target = if (offset < 0) {
            (from + offset).coerceAtLeast(0)
        } else {
            from + (connection.getTextAfterCursor(offset, 0)?.length ?: 0)
        }
        if (connection.setSelection(target, target)) {
            selectionStart = target
            selectionEnd = target
        }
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
            else -> currentInputConnection?.commitText("\n", 1)
        }
        model.setUndo(false)
    }

    override fun selectedText(): String = currentInputConnection?.getSelectedText(0)?.toString().orEmpty()

    override fun replaceSelection(original: String, text: String): Boolean =
        selectedText() == original && insert(text, joined = false)

    override fun paste(text: String): Boolean = insert(text, joined = false)

    override fun pasteImage(file: File, mime: String): Boolean {
        val uri = ClipboardHub.uri(this, file) ?: return false
        val connection = currentInputConnection
        if (connection != null && ClipPolicy.accepts(currentInputEditorInfo?.contentMimeTypes, mime)) {
            val content = InputContentInfo(uri, ClipDescription(file.name, arrayOf(mime)), null)
            if (connection.commitContent(content, InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION, null)) return true
        }
        val manager = getSystemService(ClipboardManager::class.java) ?: return false
        manager.setPrimaryClip(ClipData.newUri(contentResolver, file.name, uri))
        model.notice("Image copied. Paste it in the app.")
        return true
    }

    private fun insertDictation(spoken: String): Boolean = insert(spoken, joined = true)

    private fun insert(spoken: String, joined: Boolean): Boolean {
        val connection = currentInputConnection ?: return false
        val before = connection.getTextBeforeCursor(32, 0)?.toString() ?: ""
        val replaced = connection.getSelectedText(0)?.toString()
        val text = if (joined) spaced(spoken, before, replaced) else spoken
        val start = minOf(selectionStart, selectionEnd)
        receipt = null
        if (!connection.commitText(text, 1)) return false
        if (start >= 0 && text.isNotEmpty() && (selectionStart == selectionEnd || replaced != null)) {
            receipt = InsertReceipt(text, start + text.length, before, replaced.orEmpty())
            selectionStart = start + text.length
            selectionEnd = selectionStart
        }
        model.setUndo(receipt != null)
        return true
    }

    /** Joins dictated text to the words around it: a space before when needed, and one after if chosen. */
    private fun spaced(text: String, before: String, replaced: String?): String {
        if (text.isEmpty()) return text
        val lead = replaced.isNullOrEmpty() && before.isNotEmpty() && !before.last().isWhitespace() &&
            !text.first().isWhitespace() && text.first() !in ",.;:!?)"
        val trail = model.prefs.value.trailingSpace && !text.last().isWhitespace()
        return (if (lead) " " else "") + text + (if (trail) " " else "")
    }

    private fun undo() {
        val inserted = receipt ?: return
        val connection = currentInputConnection ?: return
        val actual = connection.getTextBeforeCursor(inserted.before.length + inserted.text.length, 0)?.toString() ?: ""
        receipt = null
        if (inserted.matches(selectionStart, selectionEnd, actual)) {
            connection.beginBatchEdit()
            try {
                if (connection.setSelection(inserted.end - inserted.text.length, inserted.end)) {
                    connection.commitText(inserted.replaced, 1)
                }
            } finally {
                connection.endBatchEdit()
            }
        } else {
            model.notice("The text changed. Undo is unavailable.")
        }
        model.setUndo(false)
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
    }

    override fun onDestroy() {
        model.editor = null
        viewModelStore.clear()
        life.handleLifecycleEvent(Lifecycle.Event.ON_DESTROY)
        super.onDestroy()
    }
}
