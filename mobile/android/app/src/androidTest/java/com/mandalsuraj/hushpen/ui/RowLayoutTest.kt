package com.mandalsuraj.hushpen.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.R
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** A row's title and what stands at the right of it, from the width of a phone down to the list of a tablet. */
class RowLayoutTest {
    @get:Rule val compose = createComposeRule()

    private fun show(width: Int, textSize: Float = 1f, row: @Composable () -> Unit) = compose.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textSize)) {
            HushpenTheme { Column(Modifier.width(width.dp).testTag("row")) { row() } }
        }
    }

    private fun place(text: String) = compose.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot

    private fun lines(text: String): TextLayoutResult {
        val read = compose.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action
        val found = mutableListOf<TextLayoutResult>()
        compose.runOnIdle { read?.invoke(found) }
        return found.single()
    }

    private fun endsInDots(text: String) = lines(text).run { isLineEllipsized(lineCount - 1) }

    @Composable
    private fun Models() = ListRow("Models", icon = R.drawable.f7_cube_box, value = Name) { Chevron() }

    @Test fun aPhoneShowsTheModelsNameBesideTheTitle() {
        show(379) { Models() }
        assertEquals(1, lines(Name).lineCount)
        assertFalse(endsInDots(Name))
        assertTrue(place("Models").right < place(Name).left)
    }

    @Test fun aValueWithoutRoomGoesUnderTheTitleInFull() {
        show(281) { Models() }
        assertEquals(1, lines("Models").lineCount)
        assertFalse(endsInDots(Name))
        assertTrue(place("Models").bottom <= place(Name).top)
        assertEquals(place("Models").left, place(Name).left, 1f)
    }

    @Test fun aSwitchKeepsItsPlaceBesideALongTitle() {
        show(281) { ListRow("Spoken Punctuation", icon = R.drawable.f7_cube_box) { IosSwitch(true, Modifier.testTag("switch")) } }
        assertEquals(2, lines("Spoken Punctuation").lineCount)
        val switch = compose.onNodeWithTag("switch", useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        val row = compose.onNodeWithTag("row").fetchSemanticsNode().boundsInRoot
        assertEquals(with(compose.density) { row.right - 16.dp.toPx() }, switch.right, 1f)
    }

    @Test fun aLongVoiceNameStaysBesideItsTitle() {
        val name = "A long voice name that cannot fit beside its title"
        show(320, 2f) { ListRow("Voice", value = name, singleLineValue = true) { Chevron() } }
        assertEquals(1, lines(name).lineCount)
        assertTrue(place(name).left >= place("Voice").right)
        assertTrue(endsInDots(name))
    }

    @Test fun aNarrowPhoneKeepsAChoiceBesideItsTitle() {
        show(360) { ListGroup { segments("One-Handed", listOf("Left", "Off", "Right").map { it to it }, "Off") { } } }
        assertEquals(1, lines("One-Handed").lineCount)
        assertTrue(place("One-Handed").right <= compose.onNodeWithContentDescription("Left").fetchSemanticsNode().boundsInRoot.left)
    }

    @Test fun aTitleBreaksBehindItsHyphen() {
        show(281, textSize = 1.6f) { ListRow("Auto-Capitalization", icon = R.drawable.f7_cube_box) { IosSwitch(true) } }
        val title = lines("Auto-Capitalization")
        assertEquals("Capitalization", title.layoutInput.text.text.substring(title.getLineStart(title.lineCount - 1)))
    }

    @Test fun aWideButtonHasItsWordInTheMiddle() {
        show(300) { MainButton("Copy", Modifier.fillMaxWidth()) { } }
        assertEquals(compose.onNodeWithTag("row").fetchSemanticsNode().boundsInRoot.center.x, place("Copy").center.x, 1f)
    }

    private companion object {
        const val Name = "Cohere Transcribe 2 Nano"
    }
}
