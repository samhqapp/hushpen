package com.mandalsuraj.hushpen.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.mandalsuraj.hushpen.R
import kotlin.math.max
import kotlin.math.roundToInt

/** The search of a page. Its field [stays] below the bar while the page scrolls, or scrolls away with the page. */
class Search(val query: String, val stays: Boolean = true, val enabled: Boolean = true, val onQuery: (String) -> Unit)

/**
 * Apple's search field: a gray capsule that turns to [glass] over a page that scrolls. While it is [open] it has the bar's place, with a cross beside it.
 * [part] is how far it is on its way there, and [rest] its place under the [bar] when it is not in use. [drags] are a finger's on the page.
 */
@Composable
internal fun SearchBar(search: Search, hint: String, open: Boolean, glass: Boolean, bar: Dp, part: () -> Float, rest: () -> Float, drags: InteractionSource, onOpen: () -> Unit, onQuery: (String) -> Unit, onClose: () -> Unit) {
    val ios = LocalIos.current
    val focus = remember { FocusRequester() }
    val manager = LocalFocusManager.current
    val input = LocalInputModeManager.current
    val dragged by drags.collectIsDraggedAsState()
    var focused by remember { mutableStateOf(false) }
    val lit by animateFloatAsState(if (glass) 1f else 0f, tween(180), label = "glass")
    val cross by remember { derivedStateOf { part() > 0f } }
    fun close() {
        manager.clearFocus()
        onClose()
    }

    BackHandler(open, ::close)
    // A finger in the field opens the search. The Tab key only passes through it.
    LaunchedEffect(focused, input.inputMode) { if (focused && input.inputMode == InputMode.Touch) onOpen() }
    // A finger that scrolls the results puts the on-screen keyboard away.
    LaunchedEffect(dragged) { if (dragged && focused) manager.clearFocus() }
    Row(
        Modifier
            .layout { field, room ->
                val body = field.measure(room)
                layout(body.width, 0) {
                    val from = rest()
                    // A field that scrolls away is gone before it comes to the bar's buttons.
                    val seen = if (search.stays) 1f else max(part(), ((from - BarRow.toPx()) / BarGap.toPx()).coerceIn(0f, 1f))
                    if (seen > 0f) body.placeWithLayer(0, (bar.toPx() + from * (1f - part())).roundToInt()) { alpha = seen }
                }
            }
            .padding(horizontal = LocalPageFrame.current.side)
            .alpha(if (search.enabled) 1f else .4f),
    ) {
        Box(Modifier.weight(1f).height(BarRow).pointerInput(Unit) { detectTapGestures { focus.requestFocus() } }) {
            Box(Modifier.matchParentSize().graphicsLayer { alpha = lit; compositingStrategy = CompositingStrategy.ModulateAlpha }.glass())
            Box(Modifier.matchParentSize().graphicsLayer { alpha = 1f - lit }.background(ios.field, CircleShape))
            Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
                Icon(painterResource(R.drawable.f7_search_bold), contentDescription = null, tint = ios.label, modifier = Modifier.padding(start = 11.dp, end = 8.dp).size(20.5.dp))
                PlainField(
                    search.query, onQuery, hint, hint, Modifier.weight(1f).focusRequester(focus).onFocusChanged { focused = it.isFocused }, secret = false, lines = 1,
                    KeyboardOptions(imeAction = ImeAction.Search), KeyboardActions { manager.clearFocus() }, ios.secondary, search.enabled,
                )
                val clears = Modifier.clip(CircleShape).clickable(role = Role.Button) {
                    onQuery("")
                    focus.requestFocus()
                }.semantics { contentDescription = "Clear the search" }
                Box(Modifier.padding(end = 3.dp).size(BarRow).then(if (search.query.isEmpty()) Modifier else clears), Alignment.Center) {
                    if (search.query.isNotEmpty()) Icon(painterResource(R.drawable.f7_xmark_circle_fill), contentDescription = null, tint = ios.label, modifier = Modifier.size(20.dp))
                }
            }
        }
        if (cross) Box(
            // It comes in from the edge, always as far beside the field.
            Modifier.layout { button, _ ->
                val body = button.measure(Constraints())
                val gap = 11.dp.roundToPx()
                layout(((body.width + gap) * part()).roundToInt(), body.height) {
                    body.placeRelativeWithLayer(gap, 0) {
                        alpha = part()
                        compositingStrategy = CompositingStrategy.ModulateAlpha
                    }
                }
            },
        ) { GlassButton(R.drawable.f7_xmark_bold, "Close the search", iconSize = SignSize, onClick = ::close) }
    }
}
