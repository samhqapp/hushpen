package com.mandalsuraj.hushpen

import com.mandalsuraj.hushpen.core.CleanupTiming

/** What the cleanup of a selected text says while it works. */
sealed interface CleanStep {
    /** The text has [count] parts. */
    data class Parts(val count: Int) : CleanStep

    /** The next part is finished. The [original] parts joined are the whole text. A part that failed is [kept] as it was. */
    data class Part(val original: String, val text: String, val kept: Boolean) : CleanStep

    /** All parts are through. [problem] says why none of them has new words. */
    data class End(val problem: String?) : CleanStep
}

/** One line of the log for one piece. Only numbers: the text never goes into the log. */
internal fun timingLine(timing: CleanupTiming): String =
    "Cleanup piece: ${timing.ms} ms, ${timing.characters} characters, ${timing.read} tokens read, ${timing.written} written, " +
        "${timing.threads} threads, model load ${timing.loadMs} ms, ${timing.outcome}"
