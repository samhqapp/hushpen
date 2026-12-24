package com.mandalsuraj.hushpen.screens

import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.ui.Room
import com.mandalsuraj.hushpen.ui.axisSteps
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

    @Test fun chartAxesUseRoundNumbersUpToThePeak() {
        assertEquals(listOf(0, 50, 100, 150), axisSteps(150))
        assertEquals(listOf(0, 500, 1000, 1500), axisSteps(1234))
        assertEquals(listOf(0, 1), axisSteps(1))
        assertEquals(listOf(0, 1), axisSteps(0))
        assertEquals(listOf(0, 2, 4, 6, 8), axisSteps(7))
        for (peak in 1..5000) {
            val steps = axisSteps(peak)
            check(steps.last() >= peak && steps.size <= 5) { "$peak gives $steps" }
        }
    }
}
