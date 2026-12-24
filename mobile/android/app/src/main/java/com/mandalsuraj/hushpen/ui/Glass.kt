package com.mandalsuraj.hushpen.ui

import android.os.Build
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TileMode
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

/** Apple's glass: the page behind it shows through a little, blurred, and a bright edge runs around it. */
@Composable
fun Modifier.glass(shape: Shape, behind: Backdrop? = null): Modifier {
    val ios = LocalIos.current
    val blur = rememberGraphicsLayer()
    var at by remember { mutableStateOf(Offset.Zero) }
    return dropShadow(shape, Shadow(radius = 24.dp, color = Color.Black.copy(alpha = if (ios.dark) .5f else .1f), offset = DpOffset(0.dp, 4.dp)))
        .clip(shape)
        .onPlaced { at = it.positionInRoot() }
        .drawBehind {
            // Text that shows through without a blur cannot be told from the bar's own.
            if (!CanBlur) return@drawBehind drawRect(ios.glass.copy(alpha = 1f))
            if (behind == null) return@drawBehind drawRect(ios.glass)
            blur.renderEffect = BlurEffect(10.dp.toPx(), 10.dp.toPx(), TileMode.Clamp)
            blur.record { translate(behind.at.x - at.x, behind.at.y - at.y) { drawLayer(behind.layer) } }
            drawLayer(blur)
            drawRect(ios.glass, alpha = .84f)
        }
        .border(1.dp, ios.glassEdge, shape)
}

/** The round button in a page's bar. It swells under the finger as Apple's does. [fill] makes it the main action. */
@Composable
fun GlassButton(icon: Int, label: String, modifier: Modifier = Modifier, tint: Color = LocalIos.current.label, fill: Color? = null, enabled: Boolean = true, size: Dp = 44.dp, onClick: () -> Unit) {
    val touch = remember { MutableInteractionSource() }
    Box(
        modifier
            .swell(touch)
            .size(size)
            .then(if (fill == null) Modifier.glass(CircleShape) else Modifier.clip(CircleShape).background(fill))
            .clickable(touch, FocusFill, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Icon(painterResource(icon), contentDescription = null, tint = if (fill == null) tint else Color.White, modifier = Modifier.size(22.dp).alpha(if (enabled) 1f else .3f).mirrored())
    }
}

/** The same button with a word in it, such as Select or Done. */
@Composable
fun GlassWord(text: String, modifier: Modifier = Modifier, color: Color = LocalIos.current.label, enabled: Boolean = true, onClick: () -> Unit) {
    val touch = remember { MutableInteractionSource() }
    Box(
        modifier
            .swell(touch)
            .defaultMinSize(minWidth = 44.dp, minHeight = 44.dp)
            .glass(CircleShape)
            .clickable(touch, FocusFill, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = color, fontWeight = FontWeight.Medium, maxLines = 1, modifier = Modifier.alpha(if (enabled) 1f else .3f))
    }
}

/** The main action of a page: a blue capsule with a white word. */
@Composable
fun MainButton(text: String, modifier: Modifier = Modifier, icon: Int? = null, fill: Color = LocalIos.current.tint, enabled: Boolean = true, onClick: () -> Unit) {
    val touch = remember { MutableInteractionSource() }
    Row(
        modifier
            .swell(touch, by = 1.03f)
            .heightIn(min = 50.dp)
            .clip(CircleShape)
            .background(if (enabled) fill else LocalIos.current.off)
            .clickable(touch, FocusFill, enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 20.dp),
        Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(painterResource(icon), contentDescription = null, tint = Color.White, modifier = Modifier.size(20.dp))
        Text(text, color = Color.White, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun Modifier.swell(touch: MutableInteractionSource, by: Float = 1.1f): Modifier {
    val down by touch.collectIsPressedAsState()
    val size by animateFloatAsState(if (down) by else 1f, spring(dampingRatio = .55f, stiffness = 500f), label = "swell")
    return graphicsLayer {
        scaleX = size
        scaleY = size
    }
}
