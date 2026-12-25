package com.mandalsuraj.hushpen.screens

import android.graphics.Bitmap
import android.graphics.Rect
import android.os.SystemClock
import android.view.KeyEvent
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.skipTheFirstLaunch
import org.junit.Assert.assertNotEquals
import org.junit.Test
import org.junit.runner.RunWith

/** Looks at the app from outside. Compose's own test rule runs waiting work at once, and that hid a row that stayed white. */
@RunWith(AndroidJUnit4::class)
class RowFillTest {
    @Test fun aRowTurnsGrayTheFirstTimeTheTabKeyReachesIt() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        fun picture(): Bitmap {
            SystemClock.sleep(1_000)
            return instrumentation.uiAutomation.takeScreenshot().copy(Bitmap.Config.ARGB_8888, false)
        }
        try {
            // The first key after a touch, and a key when the keyboard was used before.
            for (touched in listOf(true, false)) {
                instrumentation.setInTouchMode(touched)
                skipTheFirstLaunch()
                ActivityScenario.launch(MainActivity::class.java).use {
                    val before = picture()
                    instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_TAB)
                    val after = picture()
                    // Android calls the whole page focused too, and it comes before its rows.
                    val row = Rect().also { bounds -> all(instrumentation.uiAutomation.rootInActiveWindow).last { it.isFocused }.getBoundsInScreen(bounds) }
                    val x = row.left + 12
                    assertNotEquals("The row at $row looks the same with the focus, touched before: $touched.", before.getPixel(x, row.centerY()), after.getPixel(x, row.centerY()))
                }
            }
        } finally {
            instrumentation.setInTouchMode(true)
        }
    }

    private fun all(node: AccessibilityNodeInfo): List<AccessibilityNodeInfo> = listOf(node) + (0 until node.childCount).mapNotNull(node::getChild).flatMap(::all)
}
