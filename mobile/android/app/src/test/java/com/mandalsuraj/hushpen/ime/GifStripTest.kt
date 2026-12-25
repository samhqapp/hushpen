package com.mandalsuraj.hushpen.ime

import android.app.Application
import android.view.View
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.core.Gif
import com.mandalsuraj.hushpen.core.GifException
import com.mandalsuraj.hushpen.core.GifFile
import com.mandalsuraj.hushpen.core.GifPage
import com.mandalsuraj.hushpen.core.GifSearchInterface
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import kotlin.coroutines.CoroutineContext

/** The row of GIFs over the letters. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w411dp-h891dp-xhdpi")
class GifStripTest {
    @get:Rule val compose = createComposeRule()
    @get:Rule val temporary = TemporaryFolder()
    private val asked = mutableListOf<String>()
    private val sent = mutableListOf<String>()
    private var problem: Exception? = null

    private val klipy = object : GifSearchInterface {
        override fun page(query: String, page: UInt): GifPage {
            asked += "$query $page"
            if (page > 1u) problem?.let { throw it }
            val file = GifFile("file", 10u)
            return GifPage(List(12) { Gif("$query-$page-$it", "$query $page $it", 100u, 100u, null, file, file, null) }, more = page == 1u)
        }

        override fun preview(url: String) = ByteArray(10)
        override fun file(url: String) = ByteArray(10)
    }

    /** The network answers at once. */
    private val network = object : CoroutineDispatcher() {
        override fun dispatch(context: CoroutineContext, block: Runnable) = block.run()
    }

    private fun show(query: String) {
        val gifs = Gifs(CoroutineScope(network), temporary.newFolder(), { klipy }, { true }, network)
        val editor = KeyboardActions(
            type = { false }, space = {}, backspace = {}, deleteWord = {}, enter = {}, moveCursor = {}, otherKeyboards = { emptyList() }, switchTo = {},
            showKeyboardPicker = {}, undo = {}, openSettings = {}, openApp = {},
        )
        val board = Board(KeyboardStyle.Light, KeyMetrics.of(KeyboardPrefs.HeightSteps / 2), KeyFeedback(View(RuntimeEnvironment.getApplication())), editor, MainScope())
        compose.setContent { GifStrip(board, gifs, MutableStateFlow(null), { sent += it.id }, query, 92.dp) }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
    }

    @Test fun aFailedNextPageSaysSoBehindTheLastGifAndCanBeTriedAgain() {
        problem = GifException.Unreachable()
        show("cat")
        val row = compose.onNode(hasScrollToNodeAction())
        row.performScrollToNode(hasContentDescription("cat 1 11"))
        compose.waitForIdle()
        assertEquals(listOf("cat 1", "cat 2"), asked)
        row.performScrollToNode(hasContentDescription("Try Again"))
        compose.onNodeWithText("KLIPY did not answer. Check your connection.").assertIsDisplayed()
        problem = null
        compose.onNode(hasContentDescription("Try Again") and hasClickAction()).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        assertEquals(listOf("cat 1", "cat 2", "cat 2"), asked)
        compose.onAllNodes(hasContentDescription("Try Again")).assertCountEquals(0)
        row.performScrollToNode(hasContentDescription("cat 2 11"))
    }

    @Test fun aTapSendsTheGifUnderTheFinger() {
        show("dog")
        compose.onNode(hasContentDescription("dog 1 1")).performSemanticsAction(SemanticsActions.OnClick)
        assertEquals(listOf("dog-1-1"), sent)
    }
}
