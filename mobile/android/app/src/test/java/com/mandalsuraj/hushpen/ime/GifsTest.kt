package com.mandalsuraj.hushpen.ime

import com.mandalsuraj.hushpen.core.Gif
import com.mandalsuraj.hushpen.core.GifException
import com.mandalsuraj.hushpen.core.GifFile
import com.mandalsuraj.hushpen.core.GifPage
import com.mandalsuraj.hushpen.core.GifSearchInterface
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import kotlin.coroutines.CoroutineContext

@OptIn(ExperimentalCoroutinesApi::class)
class GifsTest {
    @get:Rule val temporary = TemporaryFolder()
    private val asked = mutableListOf<String>()
    private val loaded = mutableListOf<String>()
    private var problem: Exception? = null
    private var busy: Exception? = null
    private var allowed = true
    private var clock = 0L
    private var pace = 0L
    private var closed = 0

    /** Work on the network runs only when the test says so. */
    private val network = object : CoroutineDispatcher() {
        private val waiting = ArrayDeque<Runnable>()
        override fun dispatch(context: CoroutineContext, block: Runnable) = waiting.addLast(block)
        fun run() { while (waiting.isNotEmpty()) waiting.removeFirst().run() }
    }

    private fun gif(id: String, sharp: Int = 0) =
        Gif(id, "", 200u, 100u, null, GifFile("$id/preview", 1000u), GifFile("$id/small", 2000u), GifFile("$id/sharp", sharp.toUInt()))

    private val klipy = object : GifSearchInterface, AutoCloseable {
        override fun page(query: String, page: UInt): GifPage {
            asked += "$query $page"
            problem?.let { throw it }
            return GifPage(List(24) { gif("$query-$page-$it") }, more = true)
        }

        override fun preview(url: String) = file(url)

        override fun file(url: String): ByteArray {
            loaded += url
            busy?.let { throw it }
            clock += pace
            return ByteArray(1000)
        }

        override fun close() {
            closed++
        }
    }

    private fun TestScope.gifs(folder: File = temporary.newFolder()) = Gifs(backgroundScope, folder, { klipy }, { allowed }, network) { clock }

    /** Lets the search and the network finish. */
    private fun TestScope.settle() = repeat(6) {
        runCurrent()
        network.run()
    }

    private fun TestScope.look(gifs: Gifs, last: Int) {
        launch { gifs.ahead(last) }
        settle()
    }

    @Test fun theOldGifsStayForAMomentAndASlowAnswerLeavesEmptyTiles() = runTest {
        val gifs = gifs()
        gifs.show("cat")
        settle()
        gifs.show("dog")
        advanceTimeBy(399)
        assertEquals("cat-1-0", gifs.list.value.tiles.first().gif.id)
        advanceTimeBy(2)
        assertTrue(gifs.list.value.run { tiles.isEmpty() && loading })
        settle()
        assertEquals("dog-1-0", gifs.list.value.tiles.first().gif.id)
        assertFalse(gifs.list.value.loading)
    }

    @Test fun typingWaitsForTheWordAndGoingBackToAnEarlierOneDoesNot() = runTest {
        val gifs = gifs()
        val halfway = launch { gifs.typed("ca") }
        advanceTimeBy(100)
        halfway.cancel()
        launch { gifs.typed("cat ") }
        advanceTimeBy(201)
        settle()
        assertEquals(listOf("cat 1"), asked)
        gifs.show("dog")
        settle()
        val before = testScheduler.currentTime
        gifs.typed("cat")
        assertEquals("What is here shows at once.", before, testScheduler.currentTime)
        assertEquals("cat-1-0", gifs.list.value.tiles.first().gif.id)
        assertEquals(listOf("cat 1", "dog 1"), asked)
    }

    @Test fun onlyTheNewestWordsAreAskedAndTheSameOnesOnce() = runTest {
        val gifs = gifs()
        gifs.show("ca")
        runCurrent()
        gifs.show("cat")
        gifs.show("cat")
        settle()
        gifs.show("dog")
        settle()
        gifs.show("cat")
        settle()
        assertEquals(listOf("cat 1", "dog 1"), asked)
        assertEquals("cat-1-0", gifs.list.value.tiles.first().gif.id)
    }

    @Test fun morePagesComeNearTheEndAndStopAtTheFifth() = runTest {
        val gifs = gifs()
        gifs.show("cat")
        settle()
        look(gifs, 3)
        assertEquals("Far from the end nothing more is asked.", listOf("cat 1"), asked)
        repeat(9) { look(gifs, gifs.list.value.tiles.lastIndex) }
        assertEquals((1..5).map { "cat $it" }, asked)
        assertEquals(120, gifs.list.value.tiles.size)
        assertFalse(gifs.list.value.more)
    }

    @Test fun aTileAndTheLookAheadLoadAFileOnce() = runTest {
        val gifs = gifs()
        gifs.show("cat")
        settle()
        val next = gifs.list.value.tiles[4].gif
        launch { gifs.movie(next) }
        look(gifs, 3)
        assertEquals((4..9).map { "cat-1-$it/preview" }, loaded.sorted())
        val gone = launch { gifs.movie(gif("late")) }
        runCurrent()
        gone.cancel()
        settle()
        assertFalse("A tile that is gone loads nothing.", "late/preview" in loaded)
    }

    @Test fun aBusyServiceIsLeftAloneUntilItsTimeIsOver() = runTest {
        val gifs = gifs()
        problem = GifException.Busy(30u)
        gifs.show("cat")
        settle()
        assertEquals("Too many searches. Try again in 30 seconds.", gifs.list.value.problem)
        problem = null
        clock = 29_000
        gifs.again()
        settle()
        assertEquals(1, asked.size)
        clock = 60_000
        gifs.again()
        settle()
        assertEquals(24, gifs.list.value.tiles.size)
        assertNull(gifs.list.value.problem)
    }

    @Test fun tryingAgainTooEarlyDoesNotMakeTheWaitLonger() = runTest {
        val gifs = gifs()
        problem = GifException.Busy(30u)
        gifs.show("cat")
        settle()
        problem = null
        for ((time, left) in listOf(500L to "30 seconds", 10_000L to "20 seconds", 28_500L to "2 seconds", 29_000L to "1 second", 29_999L to "1 second")) {
            clock = time
            gifs.again()
            settle()
            assertEquals("Too many searches. Try again in $left.", gifs.list.value.problem)
        }
        assertEquals(1, asked.size)
        clock = 30_000
        gifs.again()
        settle()
        assertEquals(listOf("cat 1", "cat 1"), asked)
        assertNull(gifs.list.value.problem)
    }

    @Test fun aBusyPictureServerGetsNoMorePreviewsUntilItsTimeIsOver() = runTest {
        val gifs = gifs()
        gifs.show("cat")
        settle()
        busy = GifException.Busy(30u)
        launch { gifs.movie(gif("first")) }
        settle()
        busy = null
        clock = 29_999
        launch { gifs.movie(gif("second")) }
        settle()
        assertEquals(listOf("first/preview"), loaded)
        gifs.show("dog")
        settle()
        assertEquals("The search is another server.", "dog-1-0", gifs.list.value.tiles.first().gif.id)
        clock = 30_000
        launch { gifs.movie(gif("second")) }
        settle()
        assertEquals(listOf("first/preview", "second/preview"), loaded)
    }

    @Test fun aFailedPageKeepsTheOnesBeforeIt() = runTest {
        val gifs = gifs()
        gifs.show("cat")
        settle()
        problem = GifException.Unreachable()
        look(gifs, 23)
        assertEquals(24, gifs.list.value.tiles.size)
        assertEquals("KLIPY did not answer. Check your connection.", gifs.list.value.problem)
        problem = null
        gifs.again()
        settle()
        assertEquals(48, gifs.list.value.tiles.size)
    }

    @Test fun theSharpGifIsSentWhenItLoadsFast() = runTest {
        val gifs = gifs()
        fun sent(sharp: Int): String {
            launch { gifs.file(gif("x$sharp", sharp)) }
            settle()
            return loaded.last()
        }
        assertEquals("Nothing says yet how fast it is.", "x1/small", sent(1))
        pace = 100
        launch { gifs.movie(gif("speed")) }
        settle()
        assertEquals("2 files of 1000 bytes took 100 ms.", "x20000/sharp", sent(20_000))
        assertEquals("x40000/small", sent(40_000))
        assertEquals("KLIPY did not say how large it is.", "x0/small", sent(0))
    }

    @Test fun aSentGifTakesNoRoomFromThePreviews() = runTest {
        val gifs = gifs()
        val plain = gif("plain").copy(preview = null)
        launch { gifs.movie(plain) }
        settle()
        launch { gifs.file(plain) }
        settle()
        assertEquals("Its preview is the GIF to send.", listOf("plain/small"), loaded)
        repeat(2) { launch { gifs.file(gif("cat")) } }
        settle()
        assertEquals(listOf("plain/small", "cat/small", "cat/small"), loaded)
    }

    @Test fun nothingIsAskedOnceTheKeyboardClosedOrTheSearchIsOff() = runTest {
        val gifs = gifs()
        gifs.show("cat")
        settle()
        val seen = gifs.list.value.tiles.first().gif
        launch { gifs.ahead(3) }
        runCurrent()
        gifs.show("dog")
        runCurrent()
        // The previews and the search wait for the network here.
        allowed = false
        gifs.clear()
        settle()
        gifs.show("a late timer")
        launch { gifs.movie(seen) }
        settle()
        assertEquals(listOf("cat 1"), asked)
        assertEquals(emptyList<String>(), loaded)
        assertEquals(GifList(), gifs.list.value)
        allowed = true
        gifs.show("dog")
        settle()
        assertEquals("dog-1-0", gifs.list.value.tiles.first().gif.id)
    }

    @Test fun aSentGifIsDeletedAndTheClosedKeyboardForgetsAll() = runTest {
        val folder = temporary.newFolder().apply { resolve("left over").writeText("") }
        val gifs = gifs(folder)
        settle()
        assertFalse(folder.exists())
        gifs.show("cat")
        settle()
        launch { gifs.file(gifs.list.value.tiles.first().gif) }
        settle()
        assertEquals(1, folder.list()?.size)
        gifs.clear()
        settle()
        assertEquals(GifList(), gifs.list.value)
        assertEquals(1, closed)
        assertEquals("The other app may still read it.", 1, folder.list()?.size)
        advanceTimeBy(Gifs.HANDOVER)
        settle()
        assertEquals(0, folder.list()?.size)
    }
}
