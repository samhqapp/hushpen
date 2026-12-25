package com.mandalsuraj.hushpen.ime

import androidx.compose.foundation.lazy.LazyListItemInfo
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class EmojiDataTest {
    private fun read(shown: (String) -> Boolean = { true }) = File("src/main/assets/emoji.txt").useLines { EmojiData.parse(it, shown) }
    private val sections = read()
    private val all = sections.flatMap { it.items }
    private fun found(query: String) = EmojiData.search(sections, query).map { it.text }

    @Test fun theFileHoldsEveryEmojiOnceInApplesOrder() {
        assertEquals(
            listOf("Smileys & People", "Animals & Nature", "Food & Drink", "Activity", "Travel & Places", "Objects", "Symbols", "Flags"),
            sections.map { it.title },
        )
        assertTrue(all.size > 1_900)
        assertEquals(all.size, all.map { it.text }.distinct().size)
        assertTrue(all.none { it.text.isBlank() || ' ' in it.text || it.name.isBlank() })
        assertEquals("😀", all.first().text)
        assertTrue("The keycap starts like a title line.", sections[6].items.any { it.text == "#️⃣" })
    }

    @Test fun emojiThePhoneCannotDrawAreLeftOut() {
        val some = read { it != "😀" }
        assertEquals(all.size - 1, some.sumOf { it.items.size })
        assertEquals("😃", some.first().items.first().text)
    }

    @Test fun skinTonesFollowThePlainEmoji() {
        assertEquals(listOf("👍", "👍🏻", "👍🏼", "👍🏽", "👍🏾", "👍🏿"), all.single { it.text == "👍" }.variants)
        assertEquals("✌🏽", all.single { it.text == "✌️" }.variants[3])
        assertTrue(all.single { it.text == "😀" }.variants.isEmpty())
    }

    @Test fun searchPutsTheBestNameFirst() {
        assertEquals("🍕", found("pizza").first())
        assertEquals("🇨🇦", found("flag can").first())
        assertEquals("🇨🇦", found("Canada ").first())
        assertTrue("😂" in found("joy"))
        assertTrue("A word may be cut short.", "🎂" in found("birthd"))
        assertTrue("Every word must fit.", found("pizza cat").isEmpty())
        assertTrue(found("zzzz").isEmpty() && found("  ").isEmpty())
        assertTrue(found("face").size <= 48)
    }

    @Test fun textFacesAreMarkedAndEmojiAreNot() {
        assertTrue(TextFaces.all { Emoji(it).face && ' ' !in it })
        assertEquals(TextFaces.size, TextFaces.distinct().size)
        assertFalse(all.any { it.face })
    }

    @Test fun savedSkinTonesIgnoreBadData() {
        assertEquals(emptyMap<String, String>(), RecentEmoji.decodeTones(null))
    }

    @Test fun aTitleStaysAtTheEdgeUntilItsSectionPushesItOut() {
        class Shown(override val index: Int, override val offset: Int) : LazyListItemInfo {
            override val key: Any = index
            override val size = 46
        }
        fun columns(first: Int, offset: Int) = (0..5).map { Shown(first + it, offset + it * 46) }
        fun title(first: Int, offset: Int, from: Int, to: Int) = titleAt(columns(first, offset), from, to, width = 100f, inset = 12f)
        assertEquals("At rest it sits over its first emoji.", 12f, title(0, 0, 0, 3)!!, 0f)
        assertEquals("Scrolled a little, it stays.", 12f, title(0, -30, 0, 9)!!, 0f)
        assertEquals("The next title moves with its section.", 4 * 46f + 12f, title(0, 0, 4, 9)!!, 0f)
        assertEquals("The end of the section pushes it out.", 26f - 100f - 12f, title(3, -20, 0, 3)!!, 0f)
        assertNull(title(4, 0, 0, 3))
        assertNull(title(0, 0, 6, 9))
        assertNull(titleAt(emptyList(), 0, 1, 100f, 12f))
    }

    @Test fun theEdgeCutsTheLastColumnOnEveryWidth() {
        for (width in 300..1400) for ((usual, cut) in listOf(45.5f to .67f, 62f to .26f)) {
            val step = columnStep(width.dp, usual.dp, cut)
            assertEquals("$width wide", cut, width.dp / step % 1, .001f)
            assertTrue("$width wide", step / usual.dp in .9f..1.1f)
        }
    }
}
