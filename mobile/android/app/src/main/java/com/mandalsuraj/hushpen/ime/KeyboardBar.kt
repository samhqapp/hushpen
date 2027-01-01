package com.mandalsuraj.hushpen.ime

import android.content.Intent
import android.os.SystemClock
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.MainActivity
import com.mandalsuraj.hushpen.NO_CLEANUP_MODEL
import com.mandalsuraj.hushpen.NO_EDIT_MODEL
import com.mandalsuraj.hushpen.NO_SPEECH_MODEL
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.download.DownloadService
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.evenDigits
import com.mandalsuraj.hushpen.ui.readable
import kotlinx.coroutines.delay

private const val HOLD_ONLY_MS = 150L
private const val PASSING_MS = 4_000L
internal val FlowPhases = setOf("listening", "transcribing", "cleaning", "inserting", "cancelled")

internal enum class Strip { Tools, Words, Search, Listening, Working, Cancelled, Inserted, Notice }

/** What the bar shows left of the microphone.[passing] is true for a few seconds after a result or notice. */
internal fun strip(state: KeyboardState, passing: Boolean, search: Boolean): Strip = when {
    state.phase == "listening" -> Strip.Listening
    state.cleaning -> Strip.Working
    state.phase == "cancelled" -> Strip.Cancelled
    state.phase in FlowPhases -> Strip.Working
    state.retrySession != null && state.canDictate -> Strip.Notice
    passing && (state.phase == "failed" || barNotice(state.notice) != null) -> Strip.Notice
    passing && state.phase == "done" -> Strip.Inserted
    search -> Strip.Search
    state.words.isNotEmpty() && !state.hasSelection -> Strip.Words
    else -> Strip.Tools
}

/** The row over the keys. The microphone at its right end stays one node, so a hold keeps going while the rest swaps. */
@Composable
internal fun BoardBar(
    opening: Opening,
    state: KeyboardState,
    prefs: KeyboardPrefs,
    model: KeyboardViewModel,
    board: Board,
    drag: ToolDrag,
    panel: Panel,
    run: (ToolbarItem) -> Unit,
    quick: () -> Unit,
    search: (@Composable RowScope.() -> Unit)? = null,
) {
    val style = board.style
    val event = state.phase to state.noticed
    var passed by remember { mutableStateOf(event) }
    LaunchedEffect(event) {
        if (event == passed) return@LaunchedEffect
        delay(noticeMs(state.notice))
        passed = event
    }
    val metrics = board.metrics
    val strip = strip(state, event != passed, search != null)
    BoxWithConstraints(Modifier.fillMaxWidth().height(metrics.barRoom)) {
        val step = toolStep(maxWidth - metrics.edge * 2, (drag.order ?: prefs.pins).size)
        AnimatedVisibility(
            prefs.voicePicture.behind && state.phase == "listening", Modifier.matchParentSize(),
            enter = fadeIn(tween(220)), exit = fadeOut(tween(180)),
        ) {
            // The middle is where the cross and the check mark stand.
            val over = if (prefs.voicePicture == VoicePicture.Middle) metrics.barTop - metrics.barFoot else 0.dp
            VoiceCanvas(prefs.voicePicture, style.voice, Modifier.fillMaxSize().padding(top = over)) { heard(model.level.value) }
        }
        Pages(
            opening, strip, fadeIn(tween(180, 100)), fadeOut(tween(150)),
            Modifier.fillMaxSize().padding(start = metrics.edge, top = metrics.barTop, end = metrics.edge, bottom = metrics.barFoot),
        ) { shown ->
            val gear = @Composable {
                BarButton(
                    board, if (panel == Panel.Quick) R.drawable.f7_gear_alt_fill else R.drawable.f7_gear_alt, "Keyboard settings",
                    on = panel == Panel.Quick, onClick = quick,
                )
            }
            if (shown == Strip.Tools) Box(Modifier.fillMaxSize()) {
                ToolStrip(state, model, board, drag, prefs.pins, panel, step, run)
                gear()
            } else Row(Modifier.fillMaxSize().padding(end = VoiceRoom), verticalAlignment = Alignment.CenterVertically) {
                when (shown) {
                    Strip.Tools -> Unit
                    Strip.Search -> {
                        gear()
                        search?.invoke(this)
                    }
                    Strip.Words -> state.words.forEach { word ->
                        Box(
                            Modifier.weight(1f).fillMaxHeight()
                                .actionSemantics(word, true) { board.actions.pickWord(word) }
                                .clickable(role = Role.Button) {
                                    board.feedback.key()
                                    board.actions.pickWord(word)
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(word, color = style.label, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    Strip.Listening -> {
                        BarButton(board, R.drawable.f7_xmark, "Cancel", Modifier.rise(0), onClick = model::cancel)
                        Listening(model, style, prefs.voicePicture, metrics.barRoom * PictureHeight)
                    }
                    // The microphone is a spinner meanwhile.
                    Strip.Working -> Centered {
                        BarText(workingName(state), style.hint, Modifier.rise(0))
                        // A long text can take minutes.
                        if (state.cleaning) RoundAction(board, "Cancel", R.drawable.f7_xmark, Modifier.rise(1), model::cancelCleaning)
                    }
                    Strip.Cancelled -> Centered {
                        BarText("Cancelled", style.hint, Modifier.rise(0))
                        RoundAction(board, "Restore the Cancelled Dictation", R.drawable.f7_arrow_counterclockwise, Modifier.rise(1), model::recover)
                    }
                    Strip.Inserted -> Centered {
                        Icon(painterResource(R.drawable.f7_checkmark_circle_fill), contentDescription = null, tint = style.tint, modifier = Modifier.rise(0).size(19.dp))
                        BarText("Inserted", style.label, Modifier.rise(1))
                        if (state.canUndo) RoundAction(board, "Undo", R.drawable.f7_arrow_uturn_left, Modifier.rise(2), board.actions.undo)
                    }
                    Strip.Notice -> Centered(8.dp) {
                        BarText(barNotice(state.notice) ?: "Dictation failed", style.label, Modifier.rise(0).weight(1f, fill = false))
                        if (state.notice.startsWith(CLEANED)) {
                            if (state.canUndo) RoundAction(board, "Undo", R.drawable.f7_arrow_uturn_left, Modifier.rise(1), board.actions.undo)
                        } else if (pageFor(state.notice) != null) {
                            RoundAction(board, "Open Hushpen", R.drawable.f7_arrow_up_right, Modifier.rise(1), board.actions.openApp)
                        } else if (state.offersRetry && state.retrySession != null) {
                            RoundAction(board, "Retry transcription", R.drawable.f7_arrow_counterclockwise, Modifier.rise(1)) {
                                model.retry(state.retrySession)
                            }
                        }
                    }
                }
            }
        }
        VoiceButton(state, prefs.micMode, model, board, if (strip == Strip.Tools) step else maxWidth, Modifier.align(Alignment.BottomEnd))
    }
}

/** From the left end of the bar to the middle of the gear, and from its right end to the middle of the microphone. */
private val EndIcon = 22.dp

/** What the other strips leave free for the microphone. */
private val VoiceRoom = 56.dp

/** How far the icons of a bar [width] wide are apart: the gear at the left end, the microphone at the right end and the [tools] evenly between them. */
internal fun toolStep(width: Dp, tools: Int): Dp = (width - EndIcon * 2) / (tools + 1)

/** From the left end of the bar to the first tool's slot, which is a [step] wide. */
internal fun toolLead(step: Dp): Dp = EndIcon + step / 2

/** How far left of its middle the microphone takes a finger. It is as far as there is room, and never over the icon beside it. */
internal fun voiceReach(step: Dp): Dp = (step - 14.dp).coerceIn(12.dp, VoiceRoom - EndIcon)

/** Each part of a new strip rises a little, one after the other, as in our iPhone keyboard. */
@Composable
private fun Modifier.rise(order: Int): Modifier {
    val shown = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        delay(80L + order * 50L)
        shown.animateTo(1f, tween(180, easing = LinearOutSlowInEasing))
    }
    return graphicsLayer {
        alpha = shown.value
        translationY = (1f - shown.value) * 4.dp.toPx()
    }
}

/** In the middle of the whole bar, unless a long text needs the room at its [start]. */
@Composable
private fun RowScope.Centered(start: Dp = VoiceRoom, content: @Composable RowScope.() -> Unit) {
    Row(
        Modifier.weight(1f).padding(start = start),
        horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

@Composable
private fun BarText(text: String, color: Color, modifier: Modifier = Modifier) {
    Text(text, modifier, color = color, fontSize = 13.sp, lineHeight = 16.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
}

/** An icon of the bar: 44 wide to the finger, gray while pressed, blue while its panel is open. */
@Composable
internal fun BarButton(board: Board, icon: Int, description: String, modifier: Modifier = Modifier, on: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val style = board.style
    Box(
        modifier
            .size(44.dp, board.metrics.barHeight)
            .actionSemantics(description, enabled, onClick)
            .clip(RoundedCornerShape(KeyMetrics.Radius))
            .clickable(enabled = enabled, role = Role.Button) {
                board.feedback.key()
                onClick()
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(painterResource(icon), contentDescription = null, tint = (if (on) style.tint else style.icon).copy(alpha = if (enabled) 1f else .3f), modifier = Modifier.size(23.dp))
    }
}

/** A small gray circle with a glyph, 44 to the finger. */
@Composable
internal fun RoundAction(board: Board, description: String, icon: Int, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val style = board.style
    Box(
        modifier
            .size(44.dp, 40.dp)
            .actionSemantics(description, true, onClick)
            .clip(CircleShape)
            .clickable(role = Role.Button) {
                board.feedback.key()
                onClick()
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(28.dp).background(style.hint.copy(alpha = .18f), CircleShape), contentAlignment = Alignment.Center) {
            Icon(painterResource(icon), contentDescription = null, tint = style.label, modifier = Modifier.size(15.dp))
        }
    }
}

/**
 * Sets the button's accessibility click itself. In the IME window an accessibility click on a
 * plain clickable never reached its lambda, while explicit semantics work, as on the keys.
 */
internal fun Modifier.actionSemantics(description: String, enabled: Boolean, onClick: () -> Unit) = clearAndSetSemantics {
    contentDescription = description
    role = Role.Button
    if (enabled) {
        onClick {
            onClick()
            true
        }
    } else {
        disabled()
    }
}

@Composable
private fun RowScope.Listening(model: KeyboardViewModel, style: KeyboardStyle, picture: VoicePicture, high: Dp) {
    val partial by model.partial.collectAsState()
    val silent by model.silent.collectAsState()
    BoxWithConstraints(Modifier.weight(1f).padding(start = VoiceRoom - 44.dp)) {
        val wide = minOf(maxWidth * PictureWidth, high * picture.widest)
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Elapsed(model.since, style.hint, Modifier.rise(1))
            // Some lie behind all of this. The others share the room with the words that are heard so far.
            if (!silent && !picture.behind) {
                VoiceCanvas(picture, style.voice, Modifier.rise(2).weight(1f, fill = false).width(wide).height(high)) { heard(model.level.value) }
            }
            if (silent) BarText(Silence.NOTICE, style.label, Modifier.weight(1f, fill = false))
            else if (partial.isNotBlank()) Text(
                partial, color = style.label, fontSize = 15.sp, maxLines = 1, softWrap = false, overflow = TextOverflow.StartEllipsis,
                modifier = Modifier.weight(3f, fill = false).clearAndSetSemantics {},
            )
        }
    }
}

@Composable
private fun Elapsed(start: Long, color: Color, modifier: Modifier) {
    var seconds by remember { mutableLongStateOf((SystemClock.elapsedRealtime() - start) / 1000) }
    LaunchedEffect(start) {
        while (true) {
            val passed = SystemClock.elapsedRealtime() - start
            seconds = passed / 1000
            delay(1000 - passed % 1000)
        }
    }
    // Digits of one width, so nothing beside the clock moves.
    Text(evenDigits("${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}"), modifier, color = color, fontSize = 13.sp)
}

internal enum class VoiceGlyph { Mic, Check, Busy }

/**
 * What the microphone of the bar and the key beside the space bar show. It has no color of its own: an empty microphone with a faint
 * light over it until the model is loaded, then a [filled] one like the other icons.
 */
internal data class VoiceLook(val glyph: VoiceGlyph, val filled: Boolean = false, val shines: Boolean = false, val off: Boolean = false)

internal fun voiceLook(state: KeyboardState) = when {
    state.phase == "listening" -> VoiceLook(VoiceGlyph.Check)
    state.cleaning || !canStart(state.phase) -> VoiceLook(VoiceGlyph.Busy)
    !state.canDictate -> VoiceLook(VoiceGlyph.Mic, off = true)
    // Another computer has its model ready.
    state.voice == Voice.Ready || state.voice == Voice.Remote -> VoiceLook(VoiceGlyph.Mic, filled = true)
    else -> VoiceLook(VoiceGlyph.Mic, shines = true)
}

@Composable
private fun VoiceMark(look: VoiceLook, style: KeyboardStyle, size: Dp) {
    val filled = animateFloatAsState(if (look.filled) 1f else 0f, tween(220), label = "filled")
    Crossfade(look.glyph, animationSpec = tween(150), label = "voice") { glyph ->
        Box(Modifier.size(size), contentAlignment = Alignment.Center) {
            when (glyph) {
                VoiceGlyph.Mic -> {
                    // The filled one comes over the empty one, which leaves only then, so the icon is never thinner in between.
                    Box(Modifier.graphicsLayer { alpha = if (filled.value == 1f) 0f else if (look.off) .3f else 1f }) {
                        Icon(
                            painterResource(R.drawable.f7_mic), contentDescription = null, tint = if (look.off) style.icon else style.waiting,
                            modifier = Modifier.size(size).shine(look.shines, style.shimmer),
                        )
                    }
                    Icon(
                        painterResource(R.drawable.bar_mic_fill), contentDescription = null, tint = style.icon,
                        modifier = Modifier.size(size).graphicsLayer { alpha = filled.value },
                    )
                }
                VoiceGlyph.Check -> Icon(painterResource(R.drawable.f7_checkmark), contentDescription = null, tint = style.icon, modifier = Modifier.size(size))
                VoiceGlyph.Busy -> IosSpinner(style.waiting, Modifier.size(size * .8f))
            }
        }
    }
}

/** The microphone at the right end of the bar: an icon like the others, with more room for the finger. */
@Composable
private fun VoiceButton(state: KeyboardState, micMode: MicMode, model: KeyModel, board: Board, step: Dp, modifier: Modifier) {
    val style = board.style
    val metrics = board.metrics
    val phase by rememberUpdatedState(state.voicePhase)
    val mode by rememberUpdatedState(micMode)
    val touch = remember { KeyTouch() }
    var pressed by remember { mutableStateOf(false) }
    Box(
        modifier
            .width(voiceReach(step) + EndIcon + metrics.edge)
            .height(metrics.barHeight + metrics.barFoot)
            .onGloballyPositioned { touch.cell = it.boundsInRoot() }
            .semantics {
                contentDescription = "Voice"
                text = AnnotatedString("Dictation: ${state.phase}")
                stateDescription = voiceState(state)
                liveRegion = LiveRegionMode.Polite
                role = Role.Button
                if (state.phase == "listening") {
                    onClick(label = "Finish") { model.finish(); true }
                } else if (canStart(state.voicePhase)) {
                    onClick(label = "Talk") { model.toggle(); true }
                }
            }
            .pointerInput(model, board) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    pressed = true
                    try {
                        trackVoice(board, model, phase, mode, touch, down.id)
                    } finally {
                        pressed = false
                    }
                }
            }
            .padding(end = metrics.edge),
        contentAlignment = Alignment.TopEnd,
    ) {
        Box(Modifier.size(EndIcon * 2, metrics.barHeight), contentAlignment = Alignment.Center) {
            if (pressed) Box(Modifier.width(minOf(step, EndIcon * 2)).fillMaxHeight().background(style.functionPressed, RoundedCornerShape(KeyMetrics.Radius)))
            VoiceMark(voiceLook(state), style, 23.dp)
        }
    }
}

/** Voice beside the space bar. */
@Composable
internal fun RowScope.VoiceKey(board: Board, model: KeyModel, state: KeyboardState, micMode: MicMode, weight: Float) {
    val style = board.style
    val phase by rememberUpdatedState(state.voicePhase)
    val mode by rememberUpdatedState(micMode)
    KeyCell(
        board,
        "Voice key",
        style.function,
        style.functionPressed,
        weight = weight,
        state = voiceState(state),
        enabled = state.phase == "listening" || canStart(state.voicePhase),
        onTap = if (state.phase == "listening") model::finish else model::toggle,
        track = { touch, id -> trackVoice(board, model, phase, mode, touch, id) },
    ) { VoiceMark(voiceLook(state), style, board.metrics.iconSize) }
}

/** No dictation starts while selected text is cleaned up. */
internal val KeyboardState.voicePhase get() = if (cleaning) "cleaning" else phase

internal fun canStart(phase: String) = phase !in FlowPhases || phase == "cancelled"

private suspend fun AwaitPointerEventScope.trackVoice(board: Board, model: KeyModel, phase: String, mode: MicMode, touch: KeyTouch, id: PointerId) {
    if (phase != "listening" && !canStart(phase)) return awaitRelease(id)
    board.flush()
    board.feedback.modifier()
    if (phase == "listening") {
        if (awaitLift(touch, id)) model.finish()
        return
    }
    if (mode == MicMode.TapOnly) {
        if (awaitLift(touch, id)) model.toggle()
        return
    }
    val wait = if (mode == MicMode.HoldOnly) HOLD_ONLY_MS else viewConfiguration.longPressTimeoutMillis
    when (withTimeoutOrNull(wait) { awaitLift(touch, id) }) {
        true -> if (mode == MicMode.TapAndHold) model.toggle()
        false -> Unit
        null -> {
            board.feedback.longPress()
            model.holdDown()
            try {
                awaitRelease(id)
            } finally {
                model.holdUp()
            }
        }
    }
}

private fun workingName(state: KeyboardState) = when {
    state.cleaning -> if (state.parts > 1) "Cleaning up, ${state.part} of ${state.parts}" else "Cleaning up"
    state.phase == "transcribing" && state.voice == Voice.Loading -> "Loading the speech model"
    state.phase == "transcribing" -> "Transcribing"
    state.phase == "cleaning" && state.editing -> "Rewriting"
    state.phase == "cleaning" -> "Cleaning up"
    else -> "Inserting"
}

internal fun voiceState(state: KeyboardState): String = when (state.phase) {
    "listening" -> "Listening"
    "transcribing", "cleaning", "inserting" -> workingName(state)
    "cancelled" -> "Cancelled"
    else -> when {
        state.cleaning -> workingName(state)
        !state.canDictate -> "Off in password fields"
        state.voice == Voice.Ready -> "Ready"
        state.voice == Voice.Remote -> "Remote dictation"
        state.voice == Voice.Downloading -> "Downloading the speech model"
        state.voice == Voice.Loading -> "Loading the speech model"
        state.voice == Voice.Unavailable -> barNotice(state.voiceNote) ?: "Unavailable"
        else -> "Not loaded"
    }
}

/** Rust sends error codes; the bar shows a short sentence. A countdown is stale once listening ends. */
internal fun barNotice(raw: String): String? = when {
    raw.isBlank() || raw.endsWith("seconds left.") -> null
    raw == "ENGINE_NO_SPEECH" -> "No speech heard"
    raw == NO_SPEECH_MODEL -> "Download a speech model in Hushpen"
    raw == NO_EDIT_MODEL -> "Edit by Voice needs a model that can edit"
    raw == NO_CLEANUP_MODEL -> "Download a cleanup model in Hushpen"
    readable(raw) == NO_VOICE -> "Download a voice model in Hushpen"
    raw.startsWith("MIC_") || raw.startsWith("CAPTURE_") -> "The microphone stopped"
    raw.startsWith("INSERT_") -> "The text could not be inserted"
    raw.matches(Regex("[A-Z_]+")) -> "Dictation failed"
    else -> readable(raw).removeSuffix(".")
}

/** The page for a notice that only the app can fix, as the action that opens it. Such a notice gets a button. */
internal fun pageFor(raw: String): String? = when {
    raw == NO_SPEECH_MODEL || raw == NO_EDIT_MODEL || raw == NO_CLEANUP_MODEL -> DownloadService.OPEN_MODELS
    raw == NO_MICROPHONE -> Intent.ACTION_MAIN
    readable(raw) == NO_VOICE -> MainActivity.OPEN_READ_ALOUD
    else -> null
}

/** A notice with a button needs time for the way to it. */
internal fun noticeMs(raw: String) = if (pageFor(raw) != null) 12_000L else PASSING_MS

/** Selected text was cleaned up. The bar offers Undo beside it. */
internal const val CLEANED = "Cleaned up."

/** Some of the parts can have [kept] their words, after a failure or a cancel. */
internal fun cleanedNotice(kept: Int, parts: Int) = when {
    kept <= 0 -> CLEANED
    kept == 1 -> "$CLEANED 1 of $parts parts stayed as it was."
    else -> "$CLEANED $kept of $parts parts stayed as they were."
}

internal const val NO_MICROPHONE = "Allow the microphone in Hushpen first."

/** What the core says when the chosen voice model is not downloaded. */
private const val NO_VOICE = "Download this voice first."
