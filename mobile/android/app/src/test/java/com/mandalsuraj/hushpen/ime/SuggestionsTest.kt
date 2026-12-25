package com.mandalsuraj.hushpen.ime

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SuggestionsTest {
    @Test fun theWordAtTheCursorIsTheOneAskedAbout() {
        assertEquals("teh", wordAtEnd("I saw teh"))
        assertEquals("don't", wordAtEnd("I don't"))
        assertEquals("quoted", wordAtEnd("a 'quoted"))
        assertEquals("", wordAtEnd("done. "))
        assertEquals("", wordAtEnd("room 12"))
        assertEquals("", wordAtEnd(""))
    }

    @Test fun passwordsAddressesAndPrivateFieldsOfferNothing() {
        val text = InputType.TYPE_CLASS_TEXT
        assertTrue(suggestable(text, 0))
        assertFalse(suggestable(text or InputType.TYPE_TEXT_VARIATION_PASSWORD, 0))
        assertFalse(suggestable(text or InputType.TYPE_TEXT_VARIATION_URI, 0))
        assertFalse(suggestable(text or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, 0))
        assertFalse(suggestable(text or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 0))
        assertFalse(suggestable(text, EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING))
        assertFalse(suggestable(InputType.TYPE_CLASS_NUMBER, 0))
    }

    @Test fun suggestionsTakeTheToolsPlaceOnlyWhileNothingElseIsUpThere() {
        val typing = KeyboardState(words = listOf("the"))
        assertEquals(Strip.Words, strip(typing, passing = false, search = false))
        assertEquals(Strip.Tools, strip(typing.copy(hasSelection = true), passing = false, search = false))
        assertEquals(Strip.Search, strip(typing, passing = false, search = true))
        assertEquals(Strip.Listening, strip(typing.copy(phase = "listening"), passing = false, search = false))
    }
}
