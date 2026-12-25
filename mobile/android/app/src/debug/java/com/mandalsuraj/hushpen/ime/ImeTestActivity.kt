package com.mandalsuraj.hushpen.ime

import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.Window
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.LinearLayout
import androidx.activity.ComponentActivity
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsAnimationCompat
import androidx.core.view.WindowInsetsCompat
import com.mandalsuraj.hushpen.PhoneApplication
import com.mandalsuraj.hushpen.R

class ImeTestActivity : ComponentActivity() {
    lateinit var editor: EditText
        private set
    lateinit var otherEditor: EditText
        private set
    var editorAction: Int? = null
        private set

    /** The last picture a keyboard sent to [editor], the only one of the two that takes pictures. */
    var picture: ByteArray? = null
        private set

    /** Every height of the keyboard this page had to make room for. */
    val keyboardHeights = mutableSetOf<Int>()

    private var sliding = false

    /** False while the keyboard slides in: it already reports its final place, but a touch lands on another key. */
    val keyboardUp get() = !sliding && ViewCompat.getRootWindowInsets(window.decorView)?.isVisible(WindowInsetsCompat.Type.ime()) == true

    override fun onCreate(savedInstanceState: Bundle?) {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        super.onCreate(savedInstanceState)
        ViewCompat.setWindowInsetsAnimationCallback(window.decorView, object : WindowInsetsAnimationCompat.Callback(DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
            override fun onPrepare(animation: WindowInsetsAnimationCompat) {
                sliding = true
            }

            override fun onProgress(insets: WindowInsetsCompat, running: List<WindowInsetsAnimationCompat>) = insets

            override fun onEnd(animation: WindowInsetsAnimationCompat) {
                sliding = false
            }
        })
        ViewCompat.setOnApplyWindowInsetsListener(window.decorView) { view, insets ->
            keyboardHeights += insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
            ViewCompat.onApplyWindowInsets(view, insets)
        }
        editor = EditText(this).apply {
            id = R.id.test_editor
            hint = "IME test editor"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            imeOptions = EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_ENTER_ACTION
            setOnEditorActionListener { _, action, _ -> editorAction = action; true }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setOnReceiveContentListener(arrayOf("image/*")) { _, sent ->
                    val uri = sent.clip.getItemAt(0).uri ?: return@setOnReceiveContentListener sent
                    picture = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    null
                }
            }
        }
        otherEditor = EditText(this).apply {
            id = R.id.other_test_editor
            hint = "Other test editor"
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            fitsSystemWindows = true
            addView(editor)
            addView(otherEditor)
        })
        editor.requestFocus()
        if (late && savedInstanceState != null) {
            editor.isEnabled = false
            editor.postDelayed({
                editor.isEnabled = true
                editor.requestFocus()
                showKeyboard()
            }, 700)
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && ::editor.isInitialized) editor.post(::showKeyboard)
    }

    private fun showKeyboard() {
        if (editor.hasWindowFocus() && editor.hasFocus()) {
            getSystemService(InputMethodManager::class.java).showSoftInput(editor, InputMethodManager.SHOW_IMPLICIT)
        }
    }

    override fun onResume() {
        super.onResume()
        (application as PhoneApplication).repository.setActivityVisible(true)
    }

    override fun onStop() {
        (application as PhoneApplication).repository.setActivityVisible(false)
        super.onStop()
    }

    companion object {
        /** Whether a page that is built again chooses its field only a moment later, as some apps do. */
        var late = false
    }
}
