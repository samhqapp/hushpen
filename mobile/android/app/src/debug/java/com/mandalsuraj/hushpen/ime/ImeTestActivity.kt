package com.mandalsuraj.hushpen.ime

import android.os.Bundle
import android.text.InputType
import android.view.Window
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.LinearLayout
import androidx.activity.ComponentActivity
import com.mandalsuraj.hushpen.PhoneApplication

class ImeTestActivity : ComponentActivity() {
    lateinit var editor: EditText
        private set
    lateinit var otherEditor: EditText
        private set
    var editorAction: Int? = null
        private set

    override fun onCreate(savedInstanceState: Bundle?) {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        super.onCreate(savedInstanceState)
        editor = EditText(this).apply {
            id = 12341
            hint = "IME test editor"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            imeOptions = EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_ENTER_ACTION
            setOnEditorActionListener { _, action, _ -> editorAction = action; true }
        }
        otherEditor = EditText(this).apply {
            id = 12342
            hint = "Other test editor"
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            fitsSystemWindows = true
            addView(editor)
            addView(otherEditor)
        })
        editor.requestFocus()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && ::editor.isInitialized) {
            editor.post {
                if (editor.hasWindowFocus() && editor.hasFocus()) {
                    getSystemService(InputMethodManager::class.java).showSoftInput(editor, InputMethodManager.SHOW_IMPLICIT)
                }
            }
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
}
