package com.mandalsuraj.hushpen.screens

import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.ui.Room
import com.mandalsuraj.hushpen.ui.sections
import org.junit.Assert.assertEquals
import org.junit.Test

class LayoutTest {
    @Test fun phonesGetTheTabBarAndTabletsTheSplitView() {
        assertEquals(Room.Phone, Room.of(411.dp, 923.dp))
        assertEquals(Room.Phone, Room.of(923.dp, 411.dp))
        assertEquals(Room.Tablet, Room.of(640.dp, 1000.dp))
        assertEquals(Room.Split, Room.of(823.dp, 1316.dp))
        assertEquals(Room.Split, Room.of(1316.dp, 823.dp))
    }

    @Test fun everyPageLeadsBackToItsTab() {
        assertEquals(Screen.Settings, Screen.Dictionary.parent)
        assertEquals(Screen.Settings, Screen.Storage.parent)
        assertEquals(2, Screen.Language.depth)
        assertEquals(Tab.entries.map { it.root }, Screen.entries.filter { it.depth == 0 })
        assertEquals(listOf(Screen.Entry, Screen.Models), Screen.entries.filter { it.hidesTabs })
    }

    @Test fun thereAreFourTabsAndNoNotes() {
        assertEquals(listOf("Home", "History", "Stats", "Settings"), Tab.entries.map { it.root.title })
        assertEquals(emptyList<Screen>(), Screen.entries.filter { "note" in it.name.lowercase() || "note" in it.title.lowercase() })
    }

    @Test fun theListMarksTheRowThatWasTapped() {
        assertEquals(Screen.Language, Screen.Language.row(below = Screen.Settings))
        assertEquals(Screen.Dictation, Screen.Language.row(below = Screen.Dictation))
        assertEquals(Screen.Keyboard, Screen.Language.row(below = Screen.Keyboard))
        assertEquals(Screen.Models, Screen.Models.row(below = Screen.Settings))
    }

    @Test fun aSettingsSearchFindsRowsByTitleHeaderAndHiddenWords() {
        val page = sections {
            section("Sound", "How loud keys are.") {
                button("Key Sounds", words = "click volume") { }
                button("Vibration", words = "haptic") { }
            }
        }
        fun found(query: String) = page.mapNotNull { it.matching(query) }.flatMap { section -> section.rows.map { it.title } }
        assertEquals(listOf("Vibration"), found(" HAPTIC "))
        assertEquals(listOf("Key Sounds"), found("volume key"))
        assertEquals(listOf("Key Sounds", "Vibration"), found("sound"))
        assertEquals(emptyList<String>(), found("printer"))
    }
}
