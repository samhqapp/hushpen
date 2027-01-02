package com.mandalsuraj.hushpen.ime

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Density
import androidx.lifecycle.viewModelScope
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.ui.HushpenTheme
import java.io.File
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The settings in place of the keys. The pictures go to `outputs/screens` of the build folder. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class)
class KeyboardSettingsTest(private val device: String, private val dark: Boolean) {
    companion object {
        private val Screens = mapOf(
            "phone" to ("w411dp-h914dp-port-xxhdpi" to KeyScreen.Phone),
            "tablet" to ("w800dp-h1280dp-port-xhdpi" to KeyScreen.Tablet),
            "wide" to ("w1316dp-h823dp-land-xhdpi" to KeyScreen.Wide),
        )

        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}, dark {1}")
        fun looks() = Screens.keys.flatMap { listOf(arrayOf<Any>(it, false), arrayOf<Any>(it, true)) }
    }

    @get:Rule val compose = createComposeRule()

    @Test fun openAllSettingsIsTheLastRowAndScrollsWithTheList() {
        val (qualifiers, screen) = Screens.getValue(device)
        RuntimeEnvironment.setQualifiers(qualifiers)
        val app = RuntimeEnvironment.getApplication()
        val density = app.resources.displayMetrics.density
        lateinit var model: KeyboardViewModel
        // It reads files when it starts, which the main thread may not.
        Thread { model = KeyboardViewModel(app, PhoneRepository(app)).also { it.viewModelScope.cancel() } }.apply { start(); join() }
        val style = if (dark) KeyboardStyle.Dark else KeyboardStyle.Light
        val nothing = KeyboardActions(
            type = { false }, space = {}, backspace = {}, deleteWord = {}, enter = {}, moveCursor = {}, otherKeyboards = { emptyList() }, switchTo = {},
            showKeyboardPicker = {}, undo = {}, openSettings = {}, openApp = {},
        )
        val state = KeyboardState()
        val board = Board(style, KeyMetrics.of(KeyboardPrefs.HeightSteps / 2, screen, app.resources.configuration.screenWidthDp), KeyFeedback(View(app)), nothing, MainScope()) { state.shift }
        val wide = screen != KeyScreen.Phone
        val height = if (wide) KeyMetrics.ColumnsHeight else board.metrics.areaHeight(4) + KeyMetrics.PanelRoom
        val drag = ToolDrag(MainScope())
        compose.setContent {
            HushpenTheme(dark, style.controls) {
                CompositionLocalProvider(LocalDensity provides Density(density, fontScale = 1f)) {
                    Box(Modifier.background(style.board).testTag("panel")) {
                        PanelArea(Panel.Quick, board, model, KeyboardPrefs(), state, drag, wide, null, {}, {}, Modifier.height(height))
                    }
                }
            }
        }
        val all = compose.onNodeWithText("Open all settings", useUnmergedTree = true)
        if (!wide) all.assertIsNotDisplayed()
        all.performScrollTo().assertIsDisplayed()
        assertTrue("It stands under the row that was the last one.", all.getBoundsInRoot().top > compose.onNodeWithText("Key Preview", useUnmergedTree = true).getBoundsInRoot().bottom)
        compose.onNodeWithTag("panel").performTouchInput { swipeUp() }
        picture()
    }

    private fun picture() {
        val folder = File(System.getProperty("hushpen.screens") ?: return).apply { mkdirs() }
        compose.waitForIdle()
        val view = (compose.onRoot().fetchSemanticsNode().root as ViewRootForTest).view
        val whole = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        compose.runOnUiThread { view.draw(Canvas(whole)) }
        val high = compose.onNodeWithTag("panel").fetchSemanticsNode().size.height
        File(folder, "keyboard_settings_end_${device}_${if (dark) "dark" else "light"}.png").outputStream().use {
            Bitmap.createBitmap(whole, 0, 0, whole.width, high).compress(Bitmap.CompressFormat.PNG, 100, it)
        }
    }
}
