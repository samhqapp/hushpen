package com.mandalsuraj.hushpen.ime

import android.app.Application
import android.view.View
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.Dp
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
    private var allowed = true
    private lateinit var gifs: Gifs

    private val klipy = object : GifSearchInterface {
        override fun page(query: String, page: UInt): GifPage {
            asked += "$query $page"
            if (page > 1u || query == "offline") problem?.let { throw it }
            if (query == "nothing") return GifPage(emptyList(), more = false)
            val file = GifFile("file", 10u)
            return GifPage(List(12) { Gif("$query-$page-$it", "$query $page $it", 100u, 100u, null, file, file, null) }, more = page == 1u)
        }

        override fun preview(url: String) = ByteArray(10)
        override fun file(url: String) = ByteArray(10)
    }

    private var slow = false

    /** The network answers at once, or with [slow] when the test says so. */
    private val network = object : CoroutineDispatcher() {
        private val waiting = ArrayDeque<Runnable>()
        override fun dispatch(context: CoroutineContext, block: Runnable) = if (slow) waiting.addLast(block) else block.run()
        fun answer() {
            slow = false
            while (waiting.isNotEmpty()) waiting.removeFirst().run()
        }
    }

    /** What a screen reader says by itself when it shows. */
    private val announced = SemanticsMatcher.expectValue(SemanticsProperties.LiveRegion, LiveRegionMode.Polite)

    private fun show(query: String, height: Dp = 92.dp) {
        gifs = Gifs(CoroutineScope(network), temporary.newFolder(), { klipy }, { allowed }, network)
        val editor = KeyboardActions(
            type = { false }, space = {}, backspace = {}, deleteWord = {}, enter = {}, moveCursor = {}, otherKeyboards = { emptyList() }, switchTo = {},
            showKeyboardPicker = {}, undo = {}, openSettings = {}, openApp = {},
        )
        val board = Board(KeyboardStyle.Light, KeyMetrics.of(KeyboardPrefs.HeightSteps / 2), KeyFeedback(View(RuntimeEnvironment.getApplication())), editor, MainScope())
        compose.setContent { GifStrip(board, gifs, MutableStateFlow(null), { sent += it.id }, query, height) }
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

    /** 54 dp is the row of a phone of 360 x 800 dp held sideways. */
    @Config(qualifiers = "w800dp-h336dp-xhdpi")
    @Test fun aPhoneHeldSidewaysShowsTheWholeProblemAndItsButton() {
        problem = GifException.Unreachable()
        show("offline", 54.dp)
        val text = "KLIPY did not answer. Check your connection."
        val again = hasContentDescription("Try Again") and hasClickAction()
        compose.onNodeWithText(text).assertIsDisplayed().assertHeightIsAtLeast(18.dp)
        compose.onNode(again).assertIsDisplayed().assertHeightIsAtLeast(40.dp)
        problem = null
        compose.onNode(again).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitForIdle()
        compose.onNode(hasContentDescription("offline 1 0")).assertIsDisplayed()
    }

    @Config(qualifiers = "w800dp-h336dp-xhdpi")
    @Test fun aPhoneHeldSidewaysShowsAFailedNextPageBehindTheLastGif() {
        problem = GifException.Unreachable()
        show("cat", 54.dp)
        val row = compose.onNode(hasScrollToNodeAction())
        row.performScrollToNode(hasContentDescription("cat 1 11"))
        compose.waitForIdle()
        row.performScrollToNode(hasContentDescription("Try Again"))
        compose.onNodeWithText("KLIPY did not answer. Check your connection.").assertIsDisplayed().assertHeightIsAtLeast(18.dp)
        compose.onNode(hasContentDescription("Try Again") and hasClickAction()).assertIsDisplayed().assertHeightIsAtLeast(40.dp)
    }

    @Test fun theSameWordsAreAskedAgainWhenTheKeyboardComesBackToThem() {
        show("cat")
        assertEquals("cat 1", asked.first())
        asked.clear()
        allowed = false
        compose.runOnIdle { gifs.clear() }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertEquals("A closed keyboard asks for nothing.", emptyList<String>(), asked)
        allowed = true
        compose.runOnIdle { gifs.opened() }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertEquals("cat 1", asked.first())
        compose.onNode(hasContentDescription("cat 1 0")).assertIsDisplayed()
    }

    @Test fun aScreenReaderHearsThatTheGifsLoadUntilTheyAreHere() {
        slow = true
        show("cat")
        compose.onNode(hasContentDescription("Loading GIFs") and announced).assertIsDisplayed()
        compose.runOnIdle { network.answer() }
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertEquals("cat 1", asked.first())
        compose.onAllNodes(hasContentDescription("Loading GIFs")).assertCountEquals(0)
        compose.onNode(hasContentDescription("cat 1 0")).assertIsDisplayed()
    }

    @Test fun aScreenReaderHearsAProblem() {
        problem = GifException.Unreachable()
        show("offline")
        compose.onNode(hasText("KLIPY did not answer. Check your connection.") and announced).assertIsDisplayed()
        compose.onAllNodes(hasContentDescription("Loading GIFs")).assertCountEquals(0)
    }

    @Test fun aScreenReaderHearsThatNothingWasFoundAndThereIsNothingToTryAgain() {
        show("nothing")
        compose.onNode(hasText("No GIFs Found") and announced).assertIsDisplayed()
        compose.onAllNodes(hasContentDescription("Try Again")).assertCountEquals(0)
        compose.onAllNodes(hasContentDescription("Loading GIFs")).assertCountEquals(0)
        assertEquals("An empty answer is an answer.", listOf("nothing 1"), asked)
    }

    @Test fun aTapSendsTheGifUnderTheFinger() {
        show("dog")
        compose.onNode(hasContentDescription("dog 1 1")).performSemanticsAction(SemanticsActions.OnClick)
        assertEquals(listOf("dog-1-1"), sent)
    }
}
