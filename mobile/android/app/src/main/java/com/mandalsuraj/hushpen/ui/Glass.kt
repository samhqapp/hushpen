package com.mandalsuraj.hushpen.ui

import android.os.Build
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.dropShadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.graphics.shadow.Shadow
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/** What the app draws, kept so a floating bar can show it blurred behind itself, like Apple's glass. */
class Backdrop internal constructor(internal val layer: GraphicsLayer) {
    internal var at by mutableStateOf(Offset.Zero)
}

@Composable
fun rememberBackdrop(): Backdrop {
    val layer = rememberGraphicsLayer()
    return remember(layer) { Backdrop(layer) }
}

/** Android can blur a layer since version 12. */
private val CanBlur = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

fun Modifier.backdrop(source: Backdrop): Modifier = if (!CanBlur) this else onPlaced { source.at = it.positionInRoot() }.drawWithContent {
    source.layer.record { this@drawWithContent.drawContent() }
    drawLayer(source.layer)
}

/**
 * Apple's glass, always a circle or a capsule: the page behind it shows through a little, blurred. Light catches its top and
 * its bottom, and a fine line runs around it, strongest at the sides. [press] is how far a finger lights it up.
 */
@Composable
fun Modifier.glass(behind: Backdrop? = null, press: State<Float>? = null): Modifier {
    val ios = LocalIos.current
    val blur = rememberGraphicsLayer()
    var at by remember { mutableStateOf(Offset.Zero) }
    val line = remember(ios) { with(ios.glassLine) { Brush.verticalGradient(0f to copy(alpha * .4f), .3f to this, .7f to this, 1f to copy(alpha * .4f)) } }
    val rim = remember(ios) { with(ios.glassRim) { Brush.verticalGradient(0f to this, .2f to copy(0f), .8f to copy(0f), 1f to this) } }
    return dropShadow(CircleShape, if (ios.dark) DarkShadow else LightShadow)
        .drawBehind {
            val wide = .7f.dp.toPx()
            drawRoundRect(line, Offset(-wide / 2, -wide / 2), Size(size.width + wide, size.height + wide), CornerRadius((size.height + wide) / 2), style = Stroke(wide))
        }
        .clip(CircleShape)
        .onPlaced { at = it.positionInRoot() }
        .drawBehind {
            // Text that shows through without a blur cannot be told from the bar's own.
            if (!CanBlur) drawRect(ios.glass.copy(alpha = 1f)) else if (behind == null) drawRect(ios.glass) else {
                blur.renderEffect = BlurEffect(10.dp.toPx(), 10.dp.toPx(), TileMode.Clamp)
                blur.record { translate(behind.at.x - at.x, behind.at.y - at.y) { drawLayer(behind.layer) } }
                drawLayer(blur)
                drawRect(ios.glass, alpha = .84f)
            }
            press?.let { drawRect(ios.glassLit, alpha = it.value.coerceIn(0f, 1f)) }
        }
        .border(1.dp, rim, CircleShape)
}

private val LightShadow = Shadow(radius = 12.dp, color = Color.Black.copy(alpha = .04f), offset = DpOffset(0.dp, 4.dp))
private val DarkShadow = Shadow(radius = 24.dp, color = Color.Black.copy(alpha = .5f), offset = DpOffset(0.dp, 4.dp))

/** A colored button's ground, which gets lighter under the finger. */
private fun Modifier.lit(fill: Color, press: State<Float>) = clip(CircleShape).background(fill).drawBehind { drawRect(Color.White, alpha = .12f * press.value.coerceIn(0f, 1f)) }

/** The cross of a round button, as large as Apple's. */
val CloseSize = 24.6.dp

/** The round button in a page's bar. It swells and lights up under the finger as Apple's does. [fill] makes it the main action. */
@Composable
fun GlassButton(
    icon: Int, label: String, modifier: Modifier = Modifier, tint: Color = LocalIos.current.label, fill: Color? = null, enabled: Boolean = true,
    size: Dp = 44.dp, iconSize: Dp = 22.dp, onClick: () -> Unit,
) {
    val touch = remember { MutableInteractionSource() }
    val press = touch.press()
    val left = if (fill == null) LocalIos.current.glassLitIcon else 1f
    Box(
        modifier
            .swell(press)
            .size(size)
            .then(if (fill == null) Modifier.glass(press = press) else Modifier.lit(fill, press))
            .clickable(touch, FocusFill, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painterResource(icon), contentDescription = null, tint = if (fill == null) tint else Color.White,
            modifier = Modifier.size(iconSize).graphicsLayer { alpha = (if (enabled) 1f else .3f) * (1f - (1f - left) * press.value.coerceIn(0f, 1f)) }.mirrored(),
        )
    }
}

/** The same button with a word in it, such as Select or Done. */
@Composable
fun GlassWord(text: String, modifier: Modifier = Modifier, color: Color = LocalIos.current.label, enabled: Boolean = true, onClick: () -> Unit) {
    val touch = remember { MutableInteractionSource() }
    val press = touch.press()
    Box(
        modifier
            .swell(press)
            .defaultMinSize(minWidth = 44.dp, minHeight = 44.dp)
            .glass(press = press)
            .clickable(touch, FocusFill, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = color, fontWeight = FontWeight.Medium, maxLines = 1, modifier = Modifier.alpha(if (enabled) 1f else .3f))
    }
}

/** The main action of a page: a blue capsule with a white word. A new word, such as Copied, fades in over the old one. */
@Composable
fun MainButton(text: String, modifier: Modifier = Modifier, icon: Int? = null, fill: Color = LocalIos.current.tint, enabled: Boolean = true, onClick: () -> Unit) {
    val touch = remember { MutableInteractionSource() }
    val press = touch.press()
    AnimatedContent(
        text to icon,
        modifier
            .swell(press)
            .heightIn(min = 50.dp)
            .lit(if (enabled) fill else LocalIos.current.off, press)
            .clickable(touch, FocusFill, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 20.dp),
        { fadeIn(tween(200)) togetherWith fadeOut(tween(200)) },
        Alignment.Center,
    ) { (word, sign) ->
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
            if (sign != null) Icon(painterResource(sign), contentDescription = null, tint = Color.White, modifier = Modifier.size(20.dp))
            Text(word, color = Color.White, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** From 0 to 1 while a finger is down, a little past it on the way. A quick tap shows too. */
@Composable
private fun MutableInteractionSource.press(): State<Float> {
    var down by remember { mutableStateOf(false) }
    LaunchedEffect(this) {
        interactions.collect {
            if (it is PressInteraction.Press) {
                down = true
                delay(100)
            } else if (it is PressInteraction.Release || it is PressInteraction.Cancel) down = false
        }
    }
    return animateFloatAsState(if (down) 1f else 0f, spring(dampingRatio = .75f, stiffness = 500f), label = "press")
}

/** Under the finger Apple's glass gets 17 points longer, however long it is. */
private fun Modifier.swell(press: State<Float>) = graphicsLayer {
    val by = 1f + press.value * 17.dp.toPx() / size.maxDimension
    scaleX = by
    scaleY = by
}
