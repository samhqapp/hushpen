package com.mandalsuraj.hushpen.notes

import androidx.compose.runtime.Immutable
import com.mandalsuraj.hushpen.data.HistoryItem

enum class FoundKind(val label: String) { Reminder("Reminder"), Idea("Idea"), List("List"), Meeting("Meeting notes"), Note("Note") }

/** A dictation that reads like something to keep. [id] is the dictation's. */
@Immutable
data class FoundNote(val id: String, val kind: FoundKind, val title: String, val text: String, val createdMs: Long)

/**
 * Finds the notes among the dictations by the words people use for them, such as "remind me to". It runs on the device,
 * reads English only, and would rather miss a note than call a chat message one.
 */
object NoteFinder {
    private class Rule(val kind: FoundKind, pattern: String) {
        val regex = Regex(pattern, setOf(RegexOption.IGNORE_CASE, RegexOption.DOT_MATCHES_ALL))
    }

    /** A sentence starts at the start of the text or behind the end of another one, with a filler word or two at most. */
    private const val START = "(?:^|[.!?\\n]\\s*)(?:(?:ok|okay|so|and|also|oh|hey|please|um|uh|right|well)[, ]+){0,3}"

    // The first rule that fits names the kind. What the last group holds is what the note is about.
    private val rules = listOf(
        Rule(FoundKind.Meeting, "$START(?:the )?(?:meeting (?:notes|minutes|summary)|notes from (?:the|today's|our) (?:meeting|call|standup|stand-up|sync))\\b[:,.]?\\s*(.*)"),
        Rule(FoundKind.Meeting, "$START(action items?(?: are| is| from[^.:]*)?\\s*[:,].*)"),
        Rule(FoundKind.Meeting, "$START(?:the )?action items?\\s+(?:is|are)\\s+(?:to\\s+)?(.+)"),
        Rule(FoundKind.List, "$START((?:shopping|grocery|packing|to-do|to do|todo|check) ?list\\b.*)"),
        Rule(FoundKind.Reminder, "$START(?:can you |could you )?remind me (?:to|about|that)\\s+(.+)"),
        Rule(FoundKind.Reminder, "$START(?:i |we )?(?:must not|mustn't|can't|cannot|don't|do not) forget (?:to|about|that)\\s+(.+)"),
        Rule(FoundKind.Reminder, "$START(?:i |we )?(?:have to |need to |must )?remember to\\s+(.+)"),
        Rule(FoundKind.Reminder, "$START(?:to-do|to do|todo)\\s*[:,]\\s*(.+)"),
        Rule(FoundKind.Idea, "$START(?:(?:new |quick |random )?idea\\s*[:,.]|(?:i (?:just )?(?:have|had|got)|i've got|here's) an? (?:\\w+ )?idea\\b[:,.]?(?: for| about)?)\\s*(.+)"),
        Rule(FoundKind.Note, "$START(?:note to (?:self|myself)|(?:take|make) a note(?: that| of| to self)?|quick note|voice note)\\b\\s*[:,.]?\\s*(.+)"),
    )

    /** "First ... second ...", or "one, ... two, ...". A single "first" is only a way to start a sentence. */
    private val steps = listOf(
        Regex("\\bfirst(?:ly)?\\b.+\\bsecond(?:ly)?\\b.+\\bthird(?:ly)?\\b", setOf(RegexOption.IGNORE_CASE, RegexOption.DOT_MATCHES_ALL)),
        Regex("(?:^|\\n)\\s*(?:1[.)]|[-*\u2022])\\s+.+\\n\\s*(?:2[.)]|[-*\u2022])\\s+.+", RegexOption.DOT_MATCHES_ALL),
    )

    fun find(item: HistoryItem): FoundNote? {
        val text = item.text.trim()
        if (text.count { it == ' ' } < LEAST_SPACES) return null
        for (rule in rules) {
            val match = rule.regex.find(text) ?: continue
            val about = match.groupValues.last().trim().ifEmpty { text }
            return FoundNote(item.id, rule.kind, title(about), text, item.createdMs)
        }
        if (steps.any { it.containsMatchIn(text) }) return FoundNote(item.id, FoundKind.List, title(text), text, item.createdMs)
        return null
    }

    /** The newest first, without those the person already kept or put away. */
    fun findAll(items: List<HistoryItem>, handled: Set<String>): List<FoundNote> = items.filter { it.id !in handled }.mapNotNull(::find)

    private fun title(about: String) = titleFrom(about).replaceFirstChar { it.uppercase() }

    private const val LEAST_SPACES = 2
}
