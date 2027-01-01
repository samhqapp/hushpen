package com.mandalsuraj.hushpen.screens

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.DownloadState
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.core.ModelKind
import com.mandalsuraj.hushpen.core.ModelStatus
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.LocalIos
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.MainButton
import com.mandalsuraj.hushpen.ui.PageFrame
import com.mandalsuraj.hushpen.ui.edgeFade
import com.mandalsuraj.hushpen.ui.readable
import com.mandalsuraj.hushpen.ui.tap

/**
 * The first launch: one thing at a time, each with its reason, and each can wait. What Android already allows is not
 * asked for. It ends with the first words that the person put into a field.
 */
@Composable
fun WelcomeScreen(onboarding: OnboardingViewModel, models: ModelsViewModel, actions: SetupActions, onDone: () -> Unit) {
    val ios = LocalIos.current
    val setup by onboarding.state.collectAsStateWithLifecycle()
    val catalog by models.models.collectAsStateWithLifecycle()
    val selected by models.selectedModel.collectAsStateWithLifecycle()
    val download by models.download.collectAsStateWithLifecycle()
    val status by models.status.collectAsStateWithLifecycle()
    var skipped by rememberSaveable { mutableStateOf(emptyList<SetupStep>()) }
    var words by rememberSaveable { mutableStateOf("") }
    val speech = catalog.filter { it.kind == ModelKind.SPEECH }
    val model = speech.firstOrNull { it.id == selected } ?: speech.firstOrNull { it.recommended }
    val ready = model?.status == ModelStatus.READY
    val loading = model != null && status.failureFor(model.id) == null && (model.id in download || model.id in status.active)
    val step = nextStep(setup, ready, loading, skipped.toSet())

    Column(Modifier.fillMaxSize().background(ios.page).safeDrawingPadding().testTag("welcome"), horizontalAlignment = Alignment.CenterHorizontally) {
        Column(Modifier.widthIn(max = 520.dp).fillMaxSize().padding(horizontal = 24.dp)) {
            Progress(step.ordinal, SetupStep.entries.size, onDone)
            AnimatedContent(step, Modifier.weight(1f).fillMaxWidth(), { fadeIn(tween(220, 90)) togetherWith fadeOut(tween(90)) }, label = "step") { shown ->
                // During a transition the outgoing page can still receive a tap.
                val skip = { if (shown == step && shown !in skipped) skipped = skipped + shown }
                when (shown) {
                    SetupStep.Microphone -> Step(R.drawable.f7_mic_fill, "Allow the Microphone", "Hushpen turns your speech into text. It listens only while you dictate or record.", "Allow Microphone", actions.allowMicrophone, skip)
                    SetupStep.TurnOn -> Step(R.drawable.f7_keyboard, "Turn On the Keyboard", "Switch on Hushpen in Android's keyboard list, then come back. It works in every app.", "Open Keyboard List", actions.turnOnKeyboard, skip)
                    SetupStep.Switch -> Step(R.drawable.f7_globe, "Switch to Hushpen", "Choose Hushpen as your keyboard. You can switch back at any time.", "Choose Keyboard", actions.pickKeyboard, skip)
                    SetupStep.Model -> Step(
                        R.drawable.f7_waveform, "Download a Speech Model", "${model?.let { "${it.name} turns" } ?: "A speech model turns"} your voice into text on this ${deviceKind()}, without the internet.",
                        model?.let { "Download ${sizeLabel(it.bytes)}" } ?: "Loading", { model?.let { actions.beforeDownload(); models.download(it.id) } }, skip, enabled = model != null,
                        problem = model?.let { status.failureFor(it.id) }?.let { readable(it.message) },
                    )
                    SetupStep.TryIt -> Try(words, { words = it }, setup, ready, if (loading) modelState(model, download[model.id] ?: DownloadState(), status) else null, actions.pickKeyboard, onDone)
                }
            }
        }
    }
}

@Composable
private fun Progress(done: Int, of: Int, onSkipAll: () -> Unit) {
    val ios = LocalIos.current
    val part by animateFloatAsState((done + 1f) / of, tween(300), label = "progress")
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
        Box(Modifier.weight(1f).height(4.dp).clip(CircleShape).background(ios.fill).semantics { contentDescription = "Step ${done + 1} of $of" }) {
            Box(Modifier.fillMaxWidth(part).fillMaxHeight().background(ios.tint, CircleShape))
        }
        Box(Modifier.heightIn(min = 48.dp).tap(onClick = onSkipAll).testTag("welcome.skipAll"), Alignment.Center) { Text("Skip Setup", color = ios.secondary, style = MaterialTheme.typography.bodyMedium, softWrap = false) }
    }
}

@Composable
private fun ColumnScope.Head(icon: Int, title: String, text: String) {
    Icon(painterResource(icon), contentDescription = null, tint = LocalIos.current.tint, modifier = Modifier.size(64.dp))
    Text(title, style = MaterialTheme.typography.headlineLarge, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 24.dp).semantics { heading() })
    Text(text, color = LocalIos.current.secondary, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 12.dp))
}

/** The text scrolls when it is large, and the two actions stay in reach of the thumb. */
@Composable
private fun Step(icon: Int, title: String, text: String, action: String, onAction: () -> Unit, onSkip: () -> Unit, enabled: Boolean = true, problem: String? = null) = Column(Modifier.fillMaxSize()) {
    val ios = LocalIos.current
    val scroll = rememberScrollState()
    Column(Modifier.weight(1f).fillMaxWidth().edgeFade(scroll).verticalScroll(scroll).padding(top = 8.dp, bottom = 16.dp), Arrangement.Center, Alignment.CenterHorizontally) {
        Head(icon, title, text)
        if (problem != null) Text(problem, color = ios.orange, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 16.dp))
    }
    MainButton(action, Modifier.fillMaxWidth().testTag("welcome.action"), enabled = enabled, onClick = onAction)
    Box(Modifier.fillMaxWidth().padding(vertical = 8.dp)) { SkipStep(onSkip) }
}

@Composable
private fun SkipStep(onClick: () -> Unit) =
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).tap(onClick = onClick), Arrangement.Center, Alignment.CenterVertically) { Text("Skip", color = LocalIos.current.tint) }

/** The practice field. It is the end of the setup, so the first sentence is already a success. */
@Composable
private fun Try(words: String, onWords: (String) -> Unit, setup: OnboardingState, ready: Boolean, loading: String?, onPicker: () -> Unit, onDone: () -> Unit) = Column(Modifier.fillMaxSize()) {
    val able = setup.keyboardSelected && setup.microphoneGranted
    val text = when {
        able && ready -> "Tap the field, then the microphone above the keys, and say a sentence."
        able && loading != null -> "The speech model is downloading. Type a few words while you wait."
        else -> "Type a few words. You can finish the skipped steps on the Home page."
    }
    val scroll = rememberScrollState()
    Column(Modifier.weight(1f).fillMaxWidth().edgeFade(scroll).verticalScroll(scroll).padding(top = 8.dp, bottom = 16.dp), Arrangement.Center, Alignment.CenterHorizontally) {
        Head(R.drawable.f7_quote_bubble, "Try It", text)
        // As wide as the button under it.
        CompositionLocalProvider(LocalPageFrame provides PageFrame(side = 0.dp)) {
            Column(Modifier.padding(top = 24.dp)) {
                ListGroup(footer = loading?.let { "Speech model: $it" }) {
                    field("Try it", words, onWords, "Type or dictate here", lines = 3, showLabel = false, modifier = Modifier.testTag("welcome.try"))
                    if (setup.keyboardEnabled && !setup.keyboardSelected) button("Switch Keyboard", onClick = onPicker)
                }
            }
        }
    }
    val written = words.isNotBlank()
    MainButton("Get Started", Modifier.fillMaxWidth().testTag("welcome.done"), enabled = written, onClick = onDone)
    // The room stays, so the button does not jump with the first letter.
    Box(Modifier.fillMaxWidth().padding(vertical = 8.dp).heightIn(min = 48.dp)) { if (!written) SkipStep(onDone) }
}
