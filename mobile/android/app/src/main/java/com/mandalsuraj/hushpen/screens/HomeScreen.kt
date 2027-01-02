package com.mandalsuraj.hushpen.screens

import android.content.res.Configuration
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.Model
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.data.Activity
import com.mandalsuraj.hushpen.data.HistoryItem
import com.mandalsuraj.hushpen.data.StatsRange
import com.mandalsuraj.hushpen.data.StatsSummary
import com.mandalsuraj.hushpen.data.StorageUsage
import com.mandalsuraj.hushpen.data.durationParts
import com.mandalsuraj.hushpen.data.wordCount
import com.mandalsuraj.hushpen.download.DownloadStatus
import com.mandalsuraj.hushpen.download.Attempt
import com.mandalsuraj.hushpen.ui.Card
import com.mandalsuraj.hushpen.ui.CardShape
import com.mandalsuraj.hushpen.ui.Chevron
import com.mandalsuraj.hushpen.ui.CopyButton
import com.mandalsuraj.hushpen.ui.EndListScreen
import com.mandalsuraj.hushpen.ui.FadedLine
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.IosSheet
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.LocalRoom
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.Room
import com.mandalsuraj.hushpen.ui.rememberFlash
import com.mandalsuraj.hushpen.ui.tap
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId

/** Between a card's edge and the rows in it. Their corners are [EntryShape]: the card's 24 less these 4. */
private val CardGap = 4.dp

/**
 * The opening page: one list of the latest dictations that starts at its end, so the newest one and its Copy button are at the thumb.
 * This week's numbers stay over it, closed until a tap. An upright tablet has room for them, so there they are always open. Setup shows only while something is missing. The settings of every day are behind the button at the top.
 */
@Composable
fun HomeScreen(
    onboarding: OnboardingViewModel, home: HomeViewModel, models: ModelsViewModel, settings: SettingsViewModel,
    actions: SetupActions, onOpen: (Screen) -> Unit, onTab: (Tab) -> Unit, onEntry: (HistoryItem) -> Unit,
) {
    val setup by onboarding.state.collectAsStateWithLifecycle()
    val catalog by models.models.collectAsStateWithLifecycle()
    val selected by models.selectedModel.collectAsStateWithLifecycle()
    val download = models.download.collectAsStateWithLifecycle()
    val status by models.status.collectAsStateWithLifecycle()
    val notice by models.notice.collectAsStateWithLifecycle()
    val moved by models.moved.collectAsStateWithLifecycle()
    val activity by home.activity.collectAsStateWithLifecycle()
    val recent by home.recent.collectAsStateWithLifecycle()
    val storage by home.storage.collectAsStateWithLifecycle()
    val loaded by home.loaded.collectAsStateWithLifecycle()
    val typingSpeed = settings.historyPrefs.collectAsStateWithLifecycle().value.typingSpeed
    val model = remember(catalog, selected) {
        val speech = catalog.filter { it.kind == ModelKind.SPEECH }
        speech.firstOrNull { it.id == selected } ?: speech.firstOrNull { it.recommended }
    }
    val missing = !setup.keyboardEnabled || !setup.keyboardSelected || !setup.microphoneGranted || model != null && model.status != ModelStatus.READY
    val ready = loaded && (catalog.isNotEmpty() || notice != null)
    val context = LocalContext.current
    val frame = LocalPageFrame.current
    val list = rememberLazyListState()
    val days = remember(recent) { lastDays(recent.orEmpty()) }
    val newest = recent?.firstOrNull()?.id
    var quick by remember { mutableStateOf(false) }

    // The list holds on to the row it shows, so a new dictation would land under the end. Someone who reads further up stays there.
    LaunchedEffect(newest) { if (list.firstVisibleItemIndex <= 1) list.requestScrollToItem(0) }

    EndListScreen(
        "Home", list,
        actions = { GlassButton(R.drawable.f7_slider_horizontal_3, "Quick Settings", Modifier.testTag("home.more")) { quick = true } },
        top = {
            // The groups lie between the cards with the cards' gaps.
            if (ready) CompositionLocalProvider(LocalPageFrame provides frame.copy(side = 0.dp, inset = 16.dp, after = 0.dp)) {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Notices(listOfNotNull(moved, notice))
                    if (missing) SetupCard(setup, model, download, status, actions) { onOpen(Screen.Models) }
                    activity?.let { Numbers(it, typingSpeed) { onTab(Tab.Stats) } }
                }
            }
        },
    ) {
        if (!ready || recent == null) return@EndListScreen
        if (days.isEmpty()) item(key = "none") {
            Card { Text("Dictations you make with the Hushpen keyboard appear here. They stay on this ${deviceKind()}.", style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary) }
        }
        // From the end of the page up.
        days.forEach { (day, entries) ->
            itemsIndexed(entries, key = { _, entry -> entry.id }) { index, entry ->
                Transcript(entry, latest = entry.id == newest, first = index == entries.lastIndex, last = index == 0, Modifier.animateItem()) { onEntry(entry) }
            }
            item(key = "day:$day") {
                Text(
                    dayLabel(context, entries.first().createdMs), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = LocalIos.current.secondary,
                    modifier = Modifier.animateItem().padding(start = 4.dp, end = 4.dp, top = 18.dp, bottom = 8.dp).semantics { heading() },
                )
            }
        }
        if (days.isNotEmpty()) item(key = "all") {
            Box(Modifier.fillMaxWidth().clip(CardShape).background(LocalIos.current.item).padding(CardGap)) { CardLink("All dictations in History", Modifier.testTag("home.all")) { onTab(Tab.History) } }
        }
    }

    if (quick) IosSheet("Quick Settings", { quick = false }) { close ->
        val open = { screen: Screen -> close(); onOpen(screen) }
        QuickSettings(settings, open)
        TryIt(setup.keyboardSelected, actions.pickKeyboard)
        storage?.takeIf { HomeViewModel.showsStorage(it) }?.let { StorageLink(it) { open(Screen.Storage) } }
    }
}

/** What is still missing before dictation works: the keyboard, the microphone, a speech model. */
@Composable
private fun SetupCard(setup: OnboardingState, model: Model?, download: State<Map<String, DownloadState>>, status: DownloadStatus, actions: SetupActions, onModels: () -> Unit) = Card(Modifier.testTag("home.setup")) {
    Text("Finish Setup", style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(bottom = 4.dp).semantics { heading() })
    if (!setup.keyboardEnabled) SetupRow("Keyboard", R.drawable.f7_keyboard, "Turn On", actions.turnOnKeyboard)
    else if (!setup.keyboardSelected) SetupRow("Keyboard", R.drawable.f7_keyboard, "Switch to Hushpen", actions.pickKeyboard)
    if (!setup.microphoneGranted) SetupRow("Microphone", R.drawable.f7_mic, "Allow", actions.allowMicrophone)
    if (model?.status != ModelStatus.READY) SetupRow("Speech model", R.drawable.f7_waveform, modelState(model, download.value[model?.id] ?: DownloadState(), status), onModels)
}

internal fun modelState(model: Model?, download: DownloadState, status: DownloadStatus): String = when {
    model == null -> "Loading"
    download.modelId == model.id && download.verifying -> "Checking"
    download.modelId == model.id && download.total > 0u -> "Downloading ${(download.done.toDouble() / download.total.toDouble() * 100).toInt()}%"
    download.queued -> "Queued"
    model.id in status.active -> if (status.active[model.id] == Attempt.Offline) "Waiting for Network" else "Starting"
    status.failureFor(model.id) != null -> "Try Again"
    model.status == ModelStatus.NEEDS_VERIFICATION -> "Not Verified"
    model.status == ModelStatus.DAMAGED -> "Damaged"
    else -> "Download"
}

@Composable
private fun SetupRow(title: String, icon: Int, action: String, onClick: () -> Unit) {
    val ios = LocalIos.current
    Row(Modifier.fillMaxWidth().tap(onClick = onClick).heightIn(min = 44.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Icon(painterResource(icon), contentDescription = null, tint = ios.tint, modifier = Modifier.size(24.dp))
        // With large text, an action that has no room beside its title goes under it.
        FlowRow(Modifier.weight(1f), Arrangement.SpaceBetween) {
            Text(title, modifier = Modifier.padding(end = 12.dp))
            Text(action, color = ios.tint)
        }
    }
}

/** This week in one row. A tap opens the three rings of Stats under it. On an upright tablet they are always there. */
@Composable
private fun Numbers(activity: List<Activity>, typingSpeed: Int, onStats: () -> Unit) {
    val today = LocalDate.now()
    val week = remember(activity, typingSpeed, today) { StatsSummary(activity, StatsRange.Week, typingSpeed = typingSpeed) }
    val rings = ringsOf(week)
    // It lives here, so a turn of the tablet and back keeps what was open.
    val open = rememberSaveable { mutableStateOf(false) }
    val upright = LocalRoom.current != Room.Phone && LocalConfiguration.current.orientation == Configuration.ORIENTATION_PORTRAIT
    Column(Modifier.fillMaxWidth().clip(CardShape).background(LocalIos.current.item).padding(CardGap)) {
        // Large text needs the room for the dictations.
        if (upright && LocalDensity.current.fontScale <= LARGE_TEXT) OpenNumbers(week, rings, onStats) else FoldedNumbers(week, rings, open, onStats)
    }
}

@Composable
private fun WeekWords(week: StatsSummary, modifier: Modifier) {
    val (saved, unit) = durationParts(week.savedSeconds)
    Column(modifier) {
        Text(wordCount(week.words), style = MaterialTheme.typography.titleMedium)
        Text(if (week.savedSeconds > 0) "this week \u00B7 $saved $unit saved" else "this week", style = MaterialTheme.typography.bodyMedium, color = LocalIos.current.secondary)
    }
}

/** The numbers with nothing to tap open. The three of them stand side by side and fill the width. */
@Composable
private fun OpenNumbers(week: StatsSummary, rings: List<Ring>, onStats: () -> Unit) {
    WeekWords(week, Modifier.fillMaxWidth().semantics(mergeDescendants = true) { }.testTag("home.numbers").padding(start = 12.dp, end = 12.dp, top = 10.dp, bottom = 6.dp))
    Row(Modifier.testTag("home.rings").fillMaxWidth().padding(12.dp), Arrangement.spacedBy(32.dp), Alignment.CenterVertically) {
        RingStack(rings, Modifier.size(144.dp), still = true)
        LegendRow(rings, Modifier.weight(1f))
    }
    CardLink("Open Stats", onClick = onStats)
}

@Composable
private fun FoldedNumbers(week: StatsSummary, rings: List<Ring>, opened: MutableState<Boolean>, onStats: () -> Unit) {
    var open by opened
    val turn by animateFloatAsState(if (open) -90f else 90f, tween(OPEN_MS), label = "numbers")
    Column {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(EntryShape)
                .clickable(role = Role.Button) { open = !open }
                .semantics { stateDescription = if (open) "Expanded" else "Collapsed" }
                .testTag("home.numbers")
                .heightIn(min = 52.dp)
                .padding(horizontal = 12.dp, vertical = 6.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            RingStack(rings, Modifier.size(38.dp), still = true)
            WeekWords(week, Modifier.weight(1f))
            Chevron(turn)
        }
        AnimatedVisibility(
            open, enter = expandVertically(tween(OPEN_MS), Alignment.Top) + fadeIn(tween(OPEN_MS)), exit = shrinkVertically(tween(OPEN_MS), Alignment.Top) + fadeOut(tween(OPEN_MS)),
        ) {
            Column(Modifier.testTag("home.rings")) {
                // Large text needs the whole width.
                if (LocalDensity.current.fontScale > LARGE_TEXT) Column(Modifier.fillMaxWidth().padding(12.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
                    RingStack(rings, Modifier.size(128.dp), still = true)
                    Legend(rings, Modifier.fillMaxWidth())
                } else Row(Modifier.fillMaxWidth().padding(12.dp), Arrangement.spacedBy(22.dp), Alignment.CenterVertically) {
                    RingStack(rings, Modifier.size(128.dp), still = true)
                    Legend(rings, Modifier.weight(1f))
                }
                CardLink("Open Stats", onClick = onStats)
            }
        }
    }
}

private const val OPEN_MS = 200
private const val LARGE_TEXT = 1.3f

/** A row of a card that leads to another tab. */
@Composable
private fun CardLink(text: String, modifier: Modifier = Modifier, onClick: () -> Unit) = Row(
    modifier.fillMaxWidth().clip(EntryShape).clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp).padding(horizontal = 12.dp), Arrangement.SpaceBetween, Alignment.CenterVertically,
) {
    Text(text, color = LocalIos.current.tint, modifier = Modifier.weight(1f))
    Chevron()
}

/** One dictation in the card of its day. A tap opens it. The [latest] one shows all of its text and has a larger Copy button. */
@Composable
private fun Transcript(entry: HistoryItem, latest: Boolean, first: Boolean, last: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val ios = LocalIos.current
    val context = LocalContext.current
    val radius = 24.dp
    val shape = RoundedCornerShape(if (first) radius else 0.dp, if (first) radius else 0.dp, if (last) radius else 0.dp, if (last) radius else 0.dp)
    Column(modifier.fillMaxWidth().clip(shape).background(ios.item)) {
        Box(
            Modifier
                .padding(start = CardGap, end = CardGap, top = if (first) CardGap else 2.dp, bottom = if (last) CardGap else 2.dp)
                .fillMaxWidth()
                .clip(EntryShape)
                .clickable(role = Role.Button, onClick = onClick)
                .testTag("home.entry.${entry.id}"),
        ) {
            if (latest) Column(Modifier.padding(start = 12.dp, end = 6.dp, top = 12.dp, bottom = 6.dp)) {
                Text(entry.text, fontSize = 20.sp, lineHeight = 25.sp, modifier = Modifier.padding(end = 6.dp))
                Row(Modifier.fillMaxWidth().padding(top = 4.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    EntryFacts(entry, Modifier.weight(1f), took = false)
                    CopyCapsule { copy(context, entry.text) }
                }
            } else Row(Modifier.padding(12.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(entry.text, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    EntryFacts(entry, Modifier.padding(top = 3.dp), took = false)
                }
                CopyButton { copy(context, entry.text) }
            }
        }
        if (!last) FadedLine()
    }
}

/** The last two days with a dictation, the newest first. */
internal fun lastDays(recent: List<HistoryItem>, zone: ZoneId = ZoneId.systemDefault()): List<Pair<LocalDate, List<HistoryItem>>> =
    recent.groupBy { Instant.ofEpochMilli(it.createdMs).atZone(zone).toLocalDate() }.toList().take(2)

/** Copies the newest dictation. The check comes in over the copy sign, and the capsule keeps its width. */
@Composable
private fun CopyCapsule(onCopy: () -> Unit) {
    val ios = LocalIos.current
    val copied = rememberFlash()
    val part = animateFloatAsState(if (copied.on) 1f else 0f, tween(180), label = "copied")
    Box(
        Modifier
            .testTag("home.copy")
            .tap(CircleShape) {
                onCopy()
                copied.show()
            }
            .clearAndSetSemantics { contentDescription = if (copied.on) "Copied" else "Copy" }
            .background(ios.tint.copy(alpha = .12f))
            .heightIn(min = 44.dp)
            .padding(start = 13.dp, end = 16.dp),
        Alignment.Center,
    ) {
        listOf(Triple(R.drawable.f7_doc_on_doc, "Copy", false), Triple(R.drawable.f7_checkmark, "Copied", true)).forEach { (icon, word, after) ->
            val soft = Modifier.graphicsLayer {
                val shown = if (after) part.value else 1f - part.value
                alpha = shown
                // Only while one turns into the other. At rest the word that is away would be blurred in every picture of a scroll.
                val blur = 4.dp.toPx() * (1f - shown)
                renderEffect = if (shown > 0f && blur > .1f) BlurEffect(blur, blur, TileMode.Decal) else null
            }
            Row(soft, Arrangement.spacedBy(7.dp), Alignment.CenterVertically) {
                Icon(painterResource(icon), contentDescription = null, tint = ios.tint, modifier = Modifier.size(18.dp))
                Text(word, color = ios.tint, fontSize = 16.sp, lineHeight = 21.sp, fontWeight = FontWeight.Medium, maxLines = 1)
            }
        }
    }
}

/** A field to try the keyboard in, right after setup or at any time. */
@Composable
private fun TryIt(selected: Boolean, onPicker: () -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    ListGroup("Try It") {
        field("Try it", text, { text = it }, "Tap here, then tap the mic and speak", lines = 3, showLabel = false, modifier = Modifier.testTag("home.try"))
        if (!selected) button("Switch Keyboard", onClick = onPicker)
        if (text.isNotEmpty()) button("Clear") { text = "" }
    }
}

@Composable
private fun StorageLink(usage: StorageUsage, onClick: () -> Unit) = ListGroup { link("Storage", sizeLabel(usage.total.toULong()), icon = R.drawable.f7_tray, onClick = onClick) }
