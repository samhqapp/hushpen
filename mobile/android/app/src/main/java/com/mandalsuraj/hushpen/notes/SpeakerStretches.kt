package com.mandalsuraj.hushpen.notes

/** A stretch of a recording in which one person speaks. */
data class Stretch(val speaker: Int, val startMs: Long, val endMs: Long)

/**
 * Turns the raw turns of the speaker model into stretches worth a line of text.
 *
 * The model cuts at every breath. The speech model needs whole sentences, so the turns of one person become one stretch
 * until somebody else speaks or a long silence comes. A "yes" in the middle of somebody's sentence is too short to
 * transcribe well, so it does not cut that sentence in two.
 */
internal fun stretches(turns: List<Stretch>, lengthMs: Long): List<Stretch> {
    val sorted = turns.filter { it.endMs > it.startMs }.sortedBy { it.startMs }
    // Somebody who only ever says a word or two is most often a cough or a chair, but a whole meeting of them is not.
    val spoken = sorted.groupBy { it.speaker }.mapValues { (_, own) -> own.sumOf { it.endMs - it.startMs } }
    val people = spoken.filterValues { it >= LEAST_PERSON_MS }.keys.ifEmpty { spoken.keys }
    val joined = mutableListOf<Stretch>()
    for (turn in sorted) {
        if (turn.speaker !in people) continue
        val last = joined.lastOrNull()
        val inside = last != null && turn.speaker != last.speaker && turn.endMs - turn.startMs < LEAST_TURN_MS && turn.endMs <= last.endMs
        if (inside) continue
        if (last != null && last.speaker == turn.speaker && turn.startMs - last.endMs <= LONG_PAUSE_MS && turn.endMs - last.startMs <= LONGEST_MS) {
            joined[joined.lastIndex] = last.copy(endMs = maxOf(last.endMs, turn.endMs))
        } else {
            joined += turn
        }
    }
    // A little air on both sides, or the first sound of a word is lost.
    val renumbered = joined.map { it.speaker }.distinct()
    return joined.map { Stretch(renumbered.indexOf(it.speaker), (it.startMs - AIR_MS).coerceAtLeast(0), (it.endMs + AIR_MS).coerceAtMost(lengthMs)) }.filter { it.endMs > it.startMs }
}

/**
 * The same stretches without a hole between them, for the speech model. The speaker model misses quiet and short speech,
 * and its words must not get lost: they go to the person who spoke before them.
 */
internal fun covering(stretches: List<Stretch>, lengthMs: Long): List<Stretch> = stretches.mapIndexed { index, it ->
    val next = stretches.getOrNull(index + 1)?.startMs ?: lengthMs
    it.copy(startMs = if (index == 0) 0 else it.startMs, endMs = maxOf(it.endMs, next))
}

/** Lines of the same person that follow each other become one, as when a stretch between them had no words. */
internal fun joinLines(lines: List<NoteLine>): List<NoteLine> {
    val joined = mutableListOf<NoteLine>()
    for (line in lines) {
        if (line.text.isBlank()) continue
        val last = joined.lastOrNull()
        if (last != null && last.speaker == line.speaker && line.startMs - last.endMs <= LONG_PAUSE_MS) joined[joined.lastIndex] = last.copy(endMs = line.endMs, text = "${last.text} ${line.text.trim()}")
        else joined += line.copy(text = line.text.trim())
    }
    return joined
}

private const val AIR_MS = 120L
private const val LONG_PAUSE_MS = 2_000L
private const val LEAST_TURN_MS = 700L
private const val LEAST_PERSON_MS = 1_500L
private const val LONGEST_MS = 90_000L
