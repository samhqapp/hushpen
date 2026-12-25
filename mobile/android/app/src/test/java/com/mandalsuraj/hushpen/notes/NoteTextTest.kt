package com.mandalsuraj.hushpen.notes

import com.mandalsuraj.hushpen.data.HistoryItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The rules that need no Android: titles, notes among dictations, and who said what. */
class NoteTextTest {
    private fun said(text: String) = NoteFinder.find(HistoryItem("1", text, "", 5, 2_000, null))

    @Test fun aTitleIsTheFirstSentenceAndNeverCutsAWord() {
        assertEquals("Rent goes up in May", titleFrom("Rent goes up in May. Tell Ana."))
        assertEquals("Version 2.5 is out", titleFrom("Version 2.5 is out"))
        val long = titleFrom("The new contract with the supplier starts in the second week of the next month")
        assertEquals("The new contract with the supplier starts in the second week\u2026", long)
        assertEquals("", titleFrom("  "))
    }

    @Test fun dictationsThatReadLikeNotesAreFoundWithTheirKind() {
        val found = mapOf(
            "Remind me to call the dentist tomorrow." to (FoundKind.Reminder to "Call the dentist tomorrow"),
            "Okay so don't forget to water the plants" to (FoundKind.Reminder to "Water the plants"),
            "Note to self, the gate code changed." to (FoundKind.Note to "The gate code changed"),
            "I have an idea for a birthday cake with lemons" to (FoundKind.Idea to "A birthday cake with lemons"),
            "Shopping list: milk, eggs and bread" to (FoundKind.List to "Shopping list: milk, eggs and bread"),
            "Meeting notes: Ana sends the plan on Friday" to (FoundKind.Meeting to "Ana sends the plan on Friday"),
        )
        found.forEach { (text, expected) -> assertEquals(text, expected, said(text)?.let { it.kind to it.title }) }
    }

    @Test fun ordinaryMessagesAreNotNotes() {
        listOf(
            "Did you remind me to call her or was that Tom?",
            "She had no idea what he meant.",
            "I will send you the meeting notes later.",
            "First of all, thank you for the flowers.",
            "Take note of the exits before the lights go out.",
            "He told me not to forget about the party",
            "The shopping list is on the fridge",
            "Ok",
        ).forEach { assertNull(it, said(it)) }
    }

    @Test fun whatWasKeptOrPutAwayIsNotOfferedAgain() {
        val items = listOf("a", "b").map { HistoryItem(it, "Remind me to call $it now", "", 5, 2_000, null) }
        assertEquals(listOf("b"), NoteFinder.findAll(items, setOf("a")).map { it.id })
    }

    @Test fun turnsOfOnePersonBecomeOneStretchAndAShortYesDoesNotCutIt() {
        val turns = listOf(Stretch(4, 0, 3_000), Stretch(4, 3_500, 9_000), Stretch(2, 5_000, 5_400), Stretch(2, 9_500, 14_000))
        val joined = stretches(turns, 14_050)
        assertEquals(listOf(Stretch(0, 0, 9_120), Stretch(1, 9_380, 14_050)), joined)
    }

    @Test fun aCoughIsNobodyAndAMeetingOfShortWordsKeepsItsPeople() {
        assertEquals(listOf(0), stretches(listOf(Stretch(0, 0, 20_000), Stretch(1, 22_000, 22_500)), 30_000).map { it.speaker })
        assertEquals(2, stretches(listOf(Stretch(0, 0, 900), Stretch(1, 1_000, 1_900)), 30_000).size)
        assertTrue(stretches(emptyList(), 30_000).isEmpty())
    }

    @Test fun wordsThatTheSpeakerModelMissedAreStillTranscribed() {
        val parts = stretches(listOf(Stretch(0, 5_000, 9_000), Stretch(1, 20_000, 24_000), Stretch(0, 23_000, 26_000)), 40_000)
        val whole = covering(parts, 40_000)
        assertEquals(parts.map { it.speaker }, whole.map { it.speaker })
        assertEquals(0L to 40_000L, whole.first().startMs to whole.last().endMs)
        whole.zipWithNext { a, b -> assertTrue("$a to $b", a.endMs >= b.startMs) }
        assertTrue(covering(emptyList(), 40_000).isEmpty())
    }

    @Test fun linesOfOnePersonJoinWhenNothingWasSaidBetweenThem() {
        val lines = listOf(NoteLine(0, 0, 1_000, "Hello"), NoteLine(1, 1_100, 1_500, " "), NoteLine(0, 1_600, 3_000, "there."), NoteLine(1, 3_100, 4_000, "Hi."))
        assertEquals(listOf(NoteLine(0, 0, 3_000, "Hello there."), NoteLine(1, 3_100, 4_000, "Hi.")), joinLines(lines))
    }

    @Test fun aCopyOfAMeetingNamesThePeople() {
        val lines = listOf(NoteLine(0, 0, 1_000, "Hello."), NoteLine(1, 1_100, 1_500, "Hi."))
        val note = Note("1", NoteKind.Meeting, "", "Hello.\n\nHi.", 5, lines = lines, names = mapOf(1 to "Ana", 0 to " "))
        assertEquals("Speaker 1: Hello.\n\nAna: Hi.", note.plain())
        assertEquals("Hello.", note.copy(text = "Hello.", lines = lines.take(1)).plain())
    }
}
