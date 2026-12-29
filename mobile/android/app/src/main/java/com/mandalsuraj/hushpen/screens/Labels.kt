package com.mandalsuraj.hushpen.screens

import android.content.Context
import android.text.format.DateUtils
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.Model
import java.time.LocalDate
import java.time.ZoneId
import kotlin.math.roundToLong

/** The iPhone app's tabs. [icon] is for the tab bar, [line] for the sidebar. */
enum class Tab(val icon: Int, val line: Int, val root: Screen) {
    Home(R.drawable.f7_house_fill, R.drawable.f7_house, Screen.Home),
    Notes(R.drawable.f7_doc_text_fill, R.drawable.f7_doc_text, Screen.Notes),
    History(R.drawable.f7_clock_fill, R.drawable.f7_clock, Screen.History),
    Stats(R.drawable.f7_chart_bar_fill, R.drawable.f7_chart_bar, Screen.Stats),
    Settings(R.drawable.f7_gear_alt_fill, R.drawable.f7_gear_alt, Screen.Settings),
}

/** Every page. [parent] is the page its back button leads to when it opens from a link. */
enum class Screen(val title: String, val parent: Screen? = null) {
    Home("Home"),
    Notes("Notes"),
    History("History"),
    Stats("Stats"),
    Settings("Settings"),
    Note("Note", Notes),
    Entry("Dictation", History),
    Models("Models", Settings),
    Keyboard("Keyboard", Settings),
    Dictation("Dictation", Settings),
    Language("Language", Dictation),
    ReadAloud("Read Aloud", Settings),
    Online("Online Models", Settings),
    Remote("Remote Devices", Settings),
    Presets("Cleanup Preset", Settings),
    Dictionary("Dictionary", Settings),
    Storage("Storage", Settings);

    /** 0 for a tab's own page, 1 for the pages it opens, and so on. */
    val depth: Int get() = parent?.let { it.depth + 1 } ?: 0

    /** The page whose row is marked in the list of a split view: this one when the list opened it, else the one [below], which did. */
    fun row(below: Screen) = if (depth > 1 && below.depth == 1) below else this

    /** The pages of one note and one dictation say which one in their route. */
    val hasId get() = this == Note || this == Entry

    /** The pages that take the whole height, as in the iPhone app. */
    val hidesTabs get() = this == Models || hasId
}

/**
 * What the setup rows on Home and in Settings do. [beforeDownload] asks for Android's notice permission once. [beforeRecording]
 * asks for that and for the microphone, and then does what it was given as soon as the microphone is allowed.
 */
class SetupActions(
    val allowMicrophone: () -> Unit, val turnOnKeyboard: () -> Unit, val pickKeyboard: () -> Unit, val beforeDownload: () -> Unit,
    val beforeRecording: (start: () -> Unit) -> Unit,
)

@Composable
internal fun deviceKind() = if (LocalConfiguration.current.smallestScreenWidthDp >= 600) "tablet" else "phone"

/** Everything has arrived. The check itself takes a moment. */
internal const val CHECKING_FILE = "Almost done. Checking the file"

/** Under the models while one downloads. Without it a slow download looks broken. */
internal const val DOWNLOAD_NOTE = "A large model can take a few minutes. The download goes on when you leave this page or open another app."

internal fun sizeLabel(bytes: ULong): String {
    val value = bytes.toDouble()
    return if (value >= 1e9) "%.1f GB".format(value / 1e9) else if (value >= 1e6) "${(value / 1e6).roundToLong()} MB" else "${(value / 1e3).roundToLong()} KB"
}

/** The shared catalog speaks of computers; here it says phone or tablet. */
internal fun String.onThis(device: String) = replace("computer", device)

/** "9:41", in the clock the phone is set to. */
internal fun timeLabel(context: Context, ms: Long): String = DateUtils.formatDateTime(context, ms, DateUtils.FORMAT_SHOW_TIME)

/** "Thursday, December 24", with the year when it is not this one. */
internal fun dateLabel(context: Context, ms: Long): String = DateUtils.formatDateTime(context, ms, DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_SHOW_DATE)

internal fun dayLabel(context: Context, ms: Long): String = when {
    DateUtils.isToday(ms) -> "Today"
    DateUtils.isToday(ms + DateUtils.DAY_IN_MILLIS) -> "Yesterday"
    else -> dateLabel(context, ms)
}

/** "Dec 24" or "24 Dec", in the order the phone's language has. */
internal fun shortDateLabel(context: Context, day: LocalDate): String =
    DateUtils.formatDateTime(context, day.atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli(), DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH or DateUtils.FORMAT_NO_YEAR)

/** "5 minutes ago". For the first minute Android itself would say "0 minutes ago". */
internal fun agoLabel(ms: Long): String {
    val now = System.currentTimeMillis()
    return if (now - ms < DateUtils.MINUTE_IN_MILLIS) "just now" else DateUtils.getRelativeTimeSpanString(ms, now, DateUtils.MINUTE_IN_MILLIS).toString()
}

internal fun speechPurpose(model: Model): String = when {
    model.name.startsWith("Parakeet", ignoreCase = true) -> "English and 24 European languages"
    model.name.startsWith("Whisper", ignoreCase = true) -> "Other languages and slower phones"
    else -> "Speech to text"
}
