package com.mandalsuraj.hushpen

import androidx.test.platform.app.InstrumentationRegistry
import com.mandalsuraj.hushpen.core.History
import com.mandalsuraj.hushpen.core.NewHistoryEntry
import java.io.File
import java.time.LocalDateTime
import java.time.ZoneId
import kotlin.random.Random
import org.junit.Assume.assumeTrue
import org.junit.Test

/** Not a test: it writes a year of made-up dictations for screenshots, only when asked with `-e demo true`, and only into an empty history. */
class DemoHistory {
    @Test fun seed() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("demo") == "true")
        val folder = File(InstrumentationRegistry.getInstrumentation().targetContext.filesDir, "hushpen").apply { mkdirs() }
        val history = History(folder.absolutePath)
        assumeTrue("The history is not empty.", history.list("", 1u, 0u).isEmpty())
        val random = Random(7)
        val now = LocalDateTime.now()
        var index = 0
        for (day in 0L..380L) {
            // The last 11 days in a row, then most days, and fewer the longer ago.
            if (day > 10 && random.nextInt(100) >= 78 - day / 12) continue
            val weekend = now.minusDays(day).dayOfWeek.value > 5
            repeat(random.nextInt(2, if (weekend) 4 else 9)) { slot ->
                val at = if (day == 0L) now.minusMinutes(12L + slot * 47) else now.minusDays(day).withHour(8 + (slot * 5 + random.nextInt(3)) % 14).withMinute(random.nextInt(60))
                if (at.toLocalDate() != now.minusDays(day).toLocalDate()) return@repeat
                val text = Texts[index++ % Texts.size]
                val words = text.split(' ').size
                history.save(
                    NewHistoryEntry(
                        at.atZone(ZoneId.systemDefault()).toInstant().toEpochMilli(), (words * 410L + random.nextInt(900, 2400)).toULong(), (700L + words * 31).toULong(),
                        text.lowercase().replace(Regex("[.,?]"), ""), text, "parakeet-v3-q4_k", "en", if (index % 3 == 0) "off" else "used",
                    ),
                )
            }
        }
    }
}

private val Texts = listOf(
    "Running about ten minutes late. Start without me and keep me a seat by the window.",
    "Hi Priya, thanks for the notes. I read them on the train, and the second section needs a clearer example before we send it to the team. Can you add the numbers from last week and a short line on what changed? I would also move the risks to the top, because that is what Ravi will read first.",
    "Pick up oat milk, lemons and the parcel from the locker.",
    "Remind me to call the dentist on Monday morning and ask about the invoice.",
    "Meeting notes. We agreed to ship the beta on the third of June. Ravi owns the release checklist, and Mina writes the short announcement.",
    "Sounds good, see you at six.",
    "The new layout works much better on the tablet. The only thing I would change is the space above the first group, it still looks a little empty there.",
)
