package com.mandalsuraj.hushpen.ime

import com.mandalsuraj.hushpen.ime.clipboard.ClipMeta
import com.mandalsuraj.hushpen.ime.clipboard.ClipPolicy
import com.mandalsuraj.hushpen.ime.clipboard.ClipboardProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ClipPolicyTest {
    private val day = 86_400_000L
    private val now = 100 * day

    @Test fun oldClipsExpireButPinnedOnesStay() {
        val rows = listOf(
            ClipMeta(1, pinned = false, createdMs = now - 8 * day),
            ClipMeta(2, pinned = true, createdMs = now - 80 * day),
            ClipMeta(3, pinned = false, createdMs = now - day),
        )
        assertEquals(listOf(1L), ClipPolicy.expired(rows, now, maxAgeDays = 7, maxItems = 50))
        assertEquals(emptyList<Long>(), ClipPolicy.expired(rows, now, maxAgeDays = 0, maxItems = 50))
    }

    @Test fun onlyTheNewestClipsStayWithinTheCount() {
        val rows = (1L..6L).map { ClipMeta(it, pinned = it == 1L, createdMs = now - (10 - it) * 1000) }
        assertEquals(listOf(3L, 2L), ClipPolicy.expired(rows, now, maxAgeDays = 0, maxItems = 3))
        assertEquals(listOf(4L, 3L, 2L), ClipPolicy.expired(rows, now, maxAgeDays = 30, maxItems = 2))
        assertEquals(emptyList<Long>(), ClipPolicy.expired(emptyList(), now, 1, 1))
    }

    @Test fun hashesAreStableHex() {
        assertEquals("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", ClipPolicy.hash("hello"))
        assertNotEquals(ClipPolicy.hash("hello"), ClipPolicy.hash("hello "))
        assertEquals("00ff10", ClipPolicy.hex(byteArrayOf(0, -1, 16)))
    }

    @Test fun thumbnailsSampleDownToTheTarget() {
        assertEquals(1, ClipPolicy.sampleSize(200, 100, 256))
        assertEquals(1, ClipPolicy.sampleSize(500, 300, 256))
        assertEquals(2, ClipPolicy.sampleSize(512, 512, 256))
        assertEquals(8, ClipPolicy.sampleSize(4000, 3000, 256))
        assertEquals(1, ClipPolicy.sampleSize(0, 0, 256))
    }

    @Test fun imageTypesMapToFilesAndEditors() {
        assertEquals("png", ClipPolicy.extension("image/PNG"))
        assertEquals("jpg", ClipPolicy.extension("image/jpeg"))
        assertEquals("jpg", ClipPolicy.extension(null))
        assertTrue(ClipPolicy.accepts(arrayOf("image/*"), "image/png"))
        assertTrue(ClipPolicy.accepts(arrayOf("text/plain", "image/png"), "image/png"))
        assertTrue(ClipPolicy.accepts(arrayOf("*/*"), "image/gif"))
        assertFalse(ClipPolicy.accepts(arrayOf("image/gif"), "image/png"))
        assertFalse(ClipPolicy.accepts(null, "image/png"))
    }

    @Test fun theProviderServesOnlyClipImageNames() {
        val name = "img-${ClipPolicy.hash("x").take(32)}.png"
        assertTrue(ClipboardProvider.valid(name))
        assertEquals("image/png", ClipboardProvider.type(name))
        assertEquals("image/jpeg", ClipboardProvider.type(name.replace(".png", ".jpg")))
        assertFalse(ClipboardProvider.valid("clipboard.db"))
        assertFalse(ClipboardProvider.valid("../$name"))
        assertFalse(ClipboardProvider.valid("$name.thumb.jpg"))
        assertTrue("Stickers go out the same way.", ClipboardProvider.valid(name.replace("img-", "stk-")))
        assertFalse(ClipboardProvider.valid(name.replace("img-", "stk-").replace(".png", ".tmp")))
    }

    @Test fun onlyAGifOfTheSearchStaysOutOfTheClipboardHistory() {
        val name = "gif-${ClipPolicy.hash("x").take(32)}.gif"
        assertTrue(ClipboardProvider.valid(name) && ClipboardProvider.passing(name))
        assertFalse(ClipboardProvider.passing(name.replace("gif-", "img-")))
        assertFalse("A name that another app chose.", ClipboardProvider.passing("gif-of-a-cat"))
    }

    @Test fun eachCopyCountsOnce() {
        assertTrue(ClipPolicy.isNew(copiedMs = 5, seenMs = 0))
        assertFalse("A deleted clip must not come back on the next open.", ClipPolicy.isNew(copiedMs = 5, seenMs = 5))
        assertTrue(ClipPolicy.isNew(copiedMs = 9, seenMs = 5))
        assertTrue("A copy without a time is always read.", ClipPolicy.isNew(copiedMs = 0, seenMs = 0))
    }
}
