package com.mandalsuraj.hushpen.screens

import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.ui.WidthClass
import com.mandalsuraj.hushpen.ui.widthClass
import org.junit.Assert.assertEquals
import org.junit.Test

class LayoutTest {
    @Test fun phonesGetOneColumnAndTabletsGetARailOrTwoPanes() {
        assertEquals(WidthClass.Compact, widthClass(320.dp))
        assertEquals(WidthClass.Compact, widthClass(411.dp))
        assertEquals(WidthClass.Medium, widthClass(600.dp))
        assertEquals(WidthClass.Medium, widthClass(800.dp))
        assertEquals(WidthClass.Expanded, widthClass(840.dp))
        assertEquals(WidthClass.Expanded, widthClass(1280.dp))
    }

    @Test fun innerScreensHighlightSettingsInTheRail() {
        assertEquals(Screen.Settings, Screen.Dictionary.parent)
        assertEquals(Screen.Settings, Screen.Storage.parent)
        assertEquals(Screen.History, Screen.History.parent)
        assertEquals(listOf(Screen.Home, Screen.Models, Screen.History, Screen.Settings), Screen.TopLevel)
    }
}
