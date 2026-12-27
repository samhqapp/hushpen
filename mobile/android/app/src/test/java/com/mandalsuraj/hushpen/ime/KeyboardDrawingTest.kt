package com.mandalsuraj.hushpen.ime

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.Density
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.HushpenTheme
import java.io.File
import kotlin.math.abs
import kotlin.math.max
import kotlinx.coroutines.MainScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Keys that change nothing by themselves. */
internal object NoModel : KeyModel {
    override fun update(change: (KeyboardPrefs) -> KeyboardPrefs) = Unit
    override fun shiftTap() = Unit
    override fun symbols() = Unit
    override fun letters() = Unit
    override fun toggle() = Unit
    override fun finish() = Unit
    override fun holdDown() = Unit
    override fun holdUp() = Unit
}

/** Draws the keys and measures the ink on them: every letter, word and icon has to stand in the middle of its key. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class)
class KeyboardDrawingTest(private val device: String, private val dark: Boolean) {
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

    private class Key(val name: String, val face: Rect, val ink: Rect?)

    private val style get() = if (dark) KeyboardStyle.Dark else KeyboardStyle.Light
    private var state by mutableStateOf(KeyboardState())
    private var density = 1f

    private fun show() {
        val (qualifiers, screen) = Screens.getValue(device)
        RuntimeEnvironment.setQualifiers(qualifiers)
        val app = RuntimeEnvironment.getApplication()
        density = app.resources.displayMetrics.density
        val nothing = KeyboardActions(
            type = { false }, space = {}, backspace = {}, deleteWord = {}, enter = {}, moveCursor = {}, otherKeyboards = { emptyList() }, switchTo = {},
            showKeyboardPicker = {}, undo = {}, openSettings = {}, openApp = {},
        )
        val board = Board(style, KeyMetrics.of(KeyboardPrefs.HeightSteps / 2, screen, app.resources.configuration.screenWidthDp), KeyFeedback(View(app)), nothing, MainScope()) { state.shift }
        compose.setContent {
            HushpenTheme(dark, style.controls) {
                CompositionLocalProvider(LocalDensity provides Density(density, fontScale = 1f)) {
                    Box(Modifier.background(style.board)) { KeyArea(board, NoModel, state, KeyboardPrefs(), EnterKey("Return", R.drawable.f7_return), {}, {}) }
                }
            }
        }
    }

    private fun keys(snapshot: String? = null): List<Key> {
        compose.waitForIdle()
        val view = (compose.onRoot().fetchSemanticsNode().root as ViewRootForTest).view
        val picture = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        compose.runOnUiThread { view.draw(Canvas(picture)) }
        val nodes = compose.onAllNodes(SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button)).fetchSemanticsNodes()
        val keys = nodes.map { node ->
            measure(picture, node.config[SemanticsProperties.ContentDescription].single(), node.boundsInRoot)
        }
        val folder = System.getProperty("hushpen.screens")
        if (snapshot != null && folder != null) {
            val height = (nodes.maxOf { it.boundsInRoot.bottom } + KeyMetrics.BottomInset.value * density).toInt().coerceAtMost(picture.height)
            val board = Bitmap.createBitmap(picture, 0, 0, picture.width, height)
            val theme = if (dark) "dark" else "light"
            File(File(folder).apply { mkdirs() }, "keyboard_${device}_${theme}_$snapshot.png").outputStream().use {
                board.compress(Bitmap.CompressFormat.PNG, 100, it)
            }
        }
        return keys
    }

    /** The face is what has the color of a key, and the ink is what stands out from it, without the small sign in the corner. */
    private fun measure(picture: Bitmap, name: String, cell: Rect): Key {
        val fills = listOf(style.key, style.function).map(Color::toArgb)
        val middle = cell.center.y.toInt()
        val fill = (cell.left.toInt() until cell.right.toInt()).map { picture.getPixel(it, middle) }.first { it in fills }
        val face = bounds(cell) { x, y -> picture.getPixel(x, y) == fill }!!
        val inner = face.deflate(3 * density)
        val ink = bounds(inner) { x, y -> far(picture.getPixel(x, y), fill) }
        return Key(name, face, ink)
    }

    private fun bounds(area: Rect, hit: (Int, Int) -> Boolean): Rect? {
        var left = Int.MAX_VALUE; var top = Int.MAX_VALUE; var right = -1; var bottom = -1
        for (y in area.top.toInt() until area.bottom.toInt()) for (x in area.left.toInt() until area.right.toInt()) if (hit(x, y)) {
            left = minOf(left, x); top = minOf(top, y); right = max(right, x + 1); bottom = max(bottom, y + 1)
        }
        return if (right < 0) null else Rect(left.toFloat(), top.toFloat(), right.toFloat(), bottom.toFloat())
    }

    private fun far(one: Int, other: Int) = (0..16 step 8).maxOf { abs((one shr it and 255) - (other shr it and 255)) } > 60

    private fun checkCentered(keys: List<Key>) {
        val off = keys.filter { it.name != "Space" }.mapNotNull { key ->
            val ink = key.ink ?: return@mapNotNull "${key.name} is empty"
            val x = (ink.center.x - key.face.center.x) / density
            val y = (ink.center.y - key.face.center.y) / density
            // Signs and letters with a stem have their own height on the line. Icons, words, capitals, digits and round letters fill it.
            val level = key.name.length > 1 || key.name[0].isUpperCase() && key.name != "Q" || key.name[0].isDigit() || key.name in "acemnorsuvwxz"
            if (abs(x) > 1.5f || level && abs(y) > 1.5f) "${key.name} is off by %.1f, %.1f dp".format(x, y) else null
        }
        assertEquals("Not in the middle of their keys.", emptyList<String>(), off)
    }

    @Test fun everyLetterWordAndIconStandsInTheMiddleOfItsKey() {
        show()
        checkCentered(keys("letters"))
        state = KeyboardState(shift = true)
        checkCentered(keys())
        state = KeyboardState(symbols = true)
        checkCentered(keys("symbols"))
    }

    @Test fun theSpaceBarIsTheOnlyEmptyKeyAndTheWidestOne() {
        show()
        val keys = keys()
        assertEquals(listOf("Space"), keys.filter { it.ink == null }.map { it.name })
        assertEquals("Space", keys.maxBy { it.face.width }.name)
    }

    @Test fun theBottomRowIsEvenAndEndsWhereTheRowsOverItEnd() {
        show()
        val keys = keys()
        assertEquals("qwertyuiopasdfghjklzxcvbnm", keys.filter { it.name.length == 1 }.joinToString("") { it.name })
        assertEquals(listOf("Shift", "Backspace", "Symbols", "Emoji", "Space", "Voice key", "Return"),
            keys.filter { it.name.length > 1 }.map { it.name })
        val line = keys.maxOf { it.face.bottom }
        val bottom = keys.filter { abs(it.face.bottom - line) < 2 }.sortedBy { it.face.left }
        val heights = keys.map { it.face.height }
        assertTrue("Every key has the same height.", heights.max() - heights.min() <= 2)
        val widths = bottom.filter { it.name != "Space" }.map { it.face.width }
        assertTrue("The keys beside the space bar are equally wide: $widths", widths.max() - widths.min() <= 2 * density)
        val gaps = bottom.zipWithNext { one, next -> next.face.left - one.face.right }
        assertTrue("The gaps between them are equal: $gaps", gaps.max() - gaps.min() <= 2)
        assertEquals("The left ends line up.", keys.minOf { it.face.left }, bottom.first().face.left, 2f)
        assertEquals("The right ends line up.", keys.maxOf { it.face.right }, bottom.last().face.right, 2f)
        state = KeyboardState(symbols = true)
        assertEquals(listOf("More symbols", "Backspace", "Letters", "Emoji", "Space", "Voice key", "Return"),
            keys().filter { it.name.length > 1 }.map { it.name })
    }
}
