package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LocalRippleConfiguration
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

/** Apple's colors, read from full-size iOS 27 pictures of Settings and its controls. */
@Immutable
data class IosColors(
    val dark: Boolean,
    val page: Color,
    val item: Color,
    /** Lies over a row while a finger is on it. */
    val pressed: Color,
    val label: Color,
    val secondary: Color,
    val tertiary: Color,
    val separator: Color,
    val tint: Color,
    val green: Color,
    val red: Color,
    val orange: Color,
    /** The switch track when off, and the chevrons. */
    val off: Color,
    /** Behind steppers and segments. */
    val fill: Color,
    /** The empty part of a slider or progress bar. */
    val track: Color,
    val chosen: Color,
    /** The floating bars and round buttons over the page. */
    val glass: Color,
    val glassEdge: Color,
    val glassChosen: Color,
    /** The search field at the top of a page. */
    val field: Color,
) {
    companion object {
        val Light = IosColors(
            dark = false,
            page = Color(0xFFF2F2F7),
            item = Color(0xFFFFFFFF),
            pressed = Color(0x1F000000),
            label = Color(0xFF000000),
            secondary = Color(0xFF8A8A8E),
            tertiary = Color(0xFFC5C5C7),
            separator = Color(0xFFE8E8E8),
            tint = Color(0xFF0088FF),
            green = Color(0xFF34C759),
            red = Color(0xFFFF383C),
            orange = Color(0xFFFF8D28),
            off = Color(0xFFC5C5C7),
            fill = Color(0xFFEEEEEF),
            track = Color(0xFFE6E6E6),
            chosen = Color(0xFFFFFFFF),
            glass = Color(0xF2F6F6FB),
            glassEdge = Color(0xFFFFFFFF),
            glassChosen = Color(0xFFE3E3E8),
            field = Color(0xFFE3E3E9),
        )
        val Dark = IosColors(
            dark = true,
            page = Color(0xFF000000),
            item = Color(0xFF1C1C1E),
            pressed = Color(0x29FFFFFF),
            label = Color(0xFFFFFFFF),
            secondary = Color(0xFF98989F),
            tertiary = Color(0xFF5A5A5E),
            separator = Color(0xFF38383B),
            tint = Color(0xFF0091FF),
            green = Color(0xFF30D158),
            red = Color(0xFFFF4245),
            orange = Color(0xFFFF9230),
            off = Color(0xFF5A5A5E),
            fill = Color(0xFF2C2C2F),
            track = Color(0xFF323234),
            chosen = Color(0xFF69696F),
            glass = Color(0xF21F1F20),
            glassEdge = Color(0xFF3B3B3D),
            glassChosen = Color(0xFF3A3A3C),
            field = Color(0xFF1C1C1E),
        )
    }
}

val LocalIos = staticCompositionLocalOf { IosColors.Light }

@Immutable
data class Surfaces(val page: Color, val item: Color)

val LocalSurfaces = staticCompositionLocalOf { Surfaces(IosColors.Light.page, IosColors.Light.item) }

/** Inter is the open font closest to Apple's. The optical size axis gives titles their tighter drawing. */
@OptIn(ExperimentalTextApi::class)
private fun inter(optical: Float) = FontFamily(
    listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map { weight ->
        Font(R.font.inter, weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight), FontVariation.Setting("opsz", optical)))
    },
)

val InterText = inter(14f)
val InterDisplay = inter(32f)

private fun text(size: Int, line: Int, weight: FontWeight = FontWeight.Normal, tracking: Double = -.018) =
    TextStyle(fontFamily = InterText, fontSize = size.sp, lineHeight = line.sp, fontWeight = weight, letterSpacing = tracking.em)

private fun title(size: Int, line: Int) =
    TextStyle(fontFamily = InterDisplay, fontSize = size.sp, lineHeight = line.sp, fontWeight = FontWeight.Bold, letterSpacing = (-.008).em)

/** Apple's text styles under the closest Material names: large title, titles, headline, body, subhead, footnote, captions. */
private val AppleType = Typography(
    displayLarge = title(48, 56),
    displayMedium = title(40, 48),
    displaySmall = title(34, 41),
    headlineLarge = title(28, 34),
    headlineMedium = title(28, 34),
    headlineSmall = title(22, 28),
    titleLarge = title(20, 25),
    titleMedium = text(17, 22, FontWeight.SemiBold),
    titleSmall = text(17, 22, FontWeight.SemiBold),
    bodyLarge = text(17, 22),
    bodyMedium = text(15, 20, tracking = -.012),
    bodySmall = text(13, 18, tracking = -.004),
    labelLarge = text(17, 22),
    labelMedium = text(13, 18, FontWeight.Medium, tracking = -.004),
    labelSmall = text(11, 13, FontWeight.Medium, tracking = 0.0),
)

/** Rows turn gray the moment a finger lands and fade back when it lifts. Nothing ripples. */
private class PressFill(private val color: Color) : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = PressNode(interactionSource, color)
    override fun equals(other: Any?) = other is PressFill && other.color == color
    override fun hashCode() = color.hashCode()
}

private class PressNode(private val source: InteractionSource, private val color: Color) : Modifier.Node(), DrawModifierNode {
    private val shown = Animatable(0f)

    override fun onAttach() {
        coroutineScope.launch {
            source.interactions.collectLatest { interaction ->
                when (interaction) {
                    is PressInteraction.Press -> shown.snapTo(1f)
                    is PressInteraction.Release, is PressInteraction.Cancel -> shown.animateTo(0f, tween(250))
                }
            }
        }
    }

    override fun ContentDrawScope.draw() {
        if (shown.value > 0f) drawRect(color, alpha = shown.value)
        drawContent()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HushpenTheme(dark: Boolean = isSystemInDarkTheme(), colors: IosColors = if (dark) IosColors.Dark else IosColors.Light, content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = if (dark) DarkScheme else LightScheme, typography = AppleType) {
        CompositionLocalProvider(
            LocalIos provides colors,
            LocalSurfaces provides Surfaces(colors.page, colors.item),
            LocalIndication provides if (dark) DarkPress else LightPress,
            LocalRippleConfiguration provides null,
            LocalTextSelectionColors provides TextSelectionColors(colors.tint, colors.tint.copy(alpha = .3f)),
            content = content,
        )
    }
}

private val LightPress = PressFill(IosColors.Light.pressed)
private val DarkPress = PressFill(IosColors.Dark.pressed)

/** For the few Material parts still in use, such as text fields. */
private val LightScheme = with(IosColors.Light) {
    lightColorScheme(
        primary = tint, onPrimary = Color.White, secondary = tint, onSecondary = Color.White, tertiary = tint,
        background = page, onBackground = label, surface = page, onSurface = label, onSurfaceVariant = secondary,
        surfaceContainerLowest = item, surfaceContainerLow = item, surfaceContainer = item, surfaceContainerHigh = item,
        surfaceContainerHighest = fill, outline = tertiary, outlineVariant = separator, error = red, onError = Color.White,
    )
}
private val DarkScheme = with(IosColors.Dark) {
    darkColorScheme(
        primary = tint, onPrimary = Color.White, secondary = tint, onSecondary = Color.White, tertiary = tint,
        background = page, onBackground = label, surface = page, onSurface = label, onSurfaceVariant = secondary,
        surfaceContainerLowest = item, surfaceContainerLow = item, surfaceContainer = item, surfaceContainerHigh = item,
        surfaceContainerHighest = fill, outline = tertiary, outlineVariant = separator, error = red, onError = Color.White,
    )
}
