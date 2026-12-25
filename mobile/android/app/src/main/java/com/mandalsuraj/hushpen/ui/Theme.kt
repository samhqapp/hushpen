package com.mandalsuraj.hushpen.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.IndicationNodeFactory
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.LocalOverscrollFactory
import androidx.compose.foundation.interaction.FocusInteraction
import androidx.compose.foundation.interaction.HoverInteraction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalRippleConfiguration
import androidx.compose.material3.LocalTextStyle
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
import androidx.compose.ui.node.CompositionLocalConsumerModifierNode
import androidx.compose.ui.node.DelegatableNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.currentValueOf
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.R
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
    /** Lets the ground show through, as Apple's does, so it stays readable on a gray field. */
    val secondary: Color,
    val tertiary: Color,
    val separator: Color,
    val tint: Color,
    /** The tint of a page's controls while a question is open over them. */
    val asleep: Color,
    val green: Color,
    val red: Color,
    val orange: Color,
    /** The switch track when off, and the chevrons. */
    val off: Color,
    /** Behind steppers, over any card. */
    val fill: Color,
    /** The empty part of a slider or progress bar. */
    val track: Color,
    /** Behind segments, over a page or a card, and the chosen one over it. */
    val segments: Color,
    val chosen: Color,
    /** The floating bars and round buttons over the page. */
    val glass: Color,
    /** The light rim of the glass, brightest at the top and the bottom. */
    val glassRim: Color,
    /** The fine line around the glass, strongest at the sides. */
    val glassLine: Color,
    /** The glass under a finger, and what is left of its icon. */
    val glassLit: Color,
    val glassLitIcon: Float,
    /** Lies over the glass on the chosen tab. */
    val glassChosen: Color,
    /** The search field at the top of a page. */
    val field: Color,
    /** Menus and small popovers. */
    val card: Color,
    val alert: Color,
    /** The capsules in an alert or popover, over any card, and red words on them. */
    val button: Color,
    val buttonRed: Color,
    /** Lies over the page behind an alert or sheet. */
    val dim: Color,
    /** The sidebar and the list half of a split view. */
    val side: Color,
    val sideChosen: Color,
    val sideField: Color,
) {
    /** The same colors on a sheet, which Apple lifts off the page in Dark. */
    fun raised() = if (dark) copy(page = Color(0xFF1C1C1E), item = Color(0xFF2C2C2E), track = Color(0xFF424245), separator = Color(0xFF444448), glass = Color(0xFF363639)) else this

    /** The same colors in the sidebar and in the list half of a split view. In Dark a card there is as much lighter than its ground as on a sheet. */
    fun beside() = copy(page = side, item = if (dark) Color(0xFF282D30) else item, field = sideField, glass = sideField)

    companion object {
        val Light = IosColors(
            dark = false,
            page = Color(0xFFF2F2F7),
            item = Color(0xFFFFFFFF),
            pressed = Color(0x1F000000),
            label = Color(0xFF000000),
            secondary = Color(0x993C3C43),
            tertiary = Color(0xFFC5C5C7),
            separator = Color(0xFFE8E8E8),
            tint = Color(0xFF0088FF),
            asleep = Color(0xFFB6B6B8),
            green = Color(0xFF34C759),
            red = Color(0xFFFF383C),
            orange = Color(0xFFFF8D28),
            off = Color(0xFFC5C5C7),
            fill = Color(0x1F767680),
            track = Color(0xFFE6E6E6),
            segments = Color(0x1F767680),
            chosen = Color(0xFFFFFFFF),
            glass = Color(0xF2F6F6FB),
            glassRim = Color(0xFFFFFFFF),
            glassLine = Color(0x40000000),
            glassLit = Color(0xFFFDFDFD),
            glassLitIcon = .56f,
            glassChosen = Color(0x14000000),
            field = Color(0xFFE3E3E9),
            card = Color(0xFFFDFDFE),
            alert = Color(0xFFEAEAEC),
            button = Color(0x20000000),
            buttonRed = Color(0xFFF22F32),
            dim = Color(0x33000000),
            side = Color(0xFFE2E6F0),
            sideChosen = Color(0xFFCED2DC),
            sideField = Color(0xFFEEF2FB),
        )
        val Dark = IosColors(
            dark = true,
            page = Color(0xFF000000),
            item = Color(0xFF1C1C1E),
            pressed = Color(0x29FFFFFF),
            label = Color(0xFFFFFFFF),
            secondary = Color(0x99EBEBF5),
            tertiary = Color(0xFF5A5A5E),
            separator = Color(0xFF38383B),
            tint = Color(0xFF0091FF),
            asleep = Color(0xFF5C5C5C),
            green = Color(0xFF30D158),
            red = Color(0xFFFF4245),
            orange = Color(0xFFFF9230),
            off = Color(0xFF5A5A5E),
            fill = Color(0x2E767680),
            track = Color(0xFF323234),
            segments = Color(0x3D767680),
            chosen = Color(0x4DEBEBF5),
            glass = Color(0xF21F1F20),
            glassRim = Color(0x38FFFFFF),
            glassLine = Color.Transparent,
            glassLit = Color(0xFF7A7A7A),
            glassLitIcon = 1f,
            glassChosen = Color(0xB0000000),
            field = Color(0xFF1C1C1E),
            card = Color(0xFF363638),
            alert = Color(0xFF2D2D2F),
            button = Color(0x2BFFFFFF),
            buttonRed = Color(0xFFFF7679),
            dim = Color(0x78000000),
            side = Color(0xFF181D20),
            sideChosen = Color(0xFF2E3336),
            sideField = Color(0xFF363D40),
        )
    }
}

val LocalIos = staticCompositionLocalOf { IosColors.Light }

/** In small segments Apple's words are a little stronger than Inter's of the same name. */
internal val SegmentWeight = FontWeight(450)
internal val ChosenWeight = FontWeight(540)

/** Inter is the open font closest to Apple's. The optical size axis gives titles their tighter drawing. */
@OptIn(ExperimentalTextApi::class)
private fun inter(optical: Float) = FontFamily(
    listOf(FontWeight.Normal, SegmentWeight, FontWeight.Medium, ChosenWeight, FontWeight.SemiBold, FontWeight.Bold).map { weight ->
        Font(R.font.inter, weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight), FontVariation.Setting("opsz", optical)))
    },
)

val InterText = inter(14f)
val InterDisplay = inter(32f)

private fun text(size: Int, line: Int, weight: FontWeight = FontWeight.Normal, tracking: Double = -.018) =
    TextStyle(fontFamily = InterText, fontSize = size.sp, lineHeight = line.sp, fontWeight = weight, letterSpacing = tracking.em)

private fun title(size: Int, line: Int, tracking: Double = -.008) =
    TextStyle(fontFamily = InterDisplay, fontSize = size.sp, lineHeight = line.sp, fontWeight = FontWeight.Bold, letterSpacing = tracking.em)

/** Apple's text styles under the closest Material names: large title, titles, headline, body, subhead, footnote, captions. */
private val AppleType = Typography(
    displayLarge = title(48, 56),
    displayMedium = title(40, 48),
    displaySmall = title(34, 41, tracking = .004),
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

/** Rows turn gray the moment a finger lands and fade back when it lifts. Nothing ripples, and the focus of a hardware keyboard is the same gray, never a ring. */
private object RowFill : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = FillNode(interactionSource, press = true)
    override fun equals(other: Any?) = other === this
    override fun hashCode() = 1
}

/** For controls that answer a finger in a way of their own: only a hardware keyboard or a mouse turns them gray. */
object FocusFill : IndicationNodeFactory {
    override fun create(interactionSource: InteractionSource): DelegatableNode = FillNode(interactionSource, press = false)
    override fun equals(other: Any?) = other === this
    override fun hashCode() = 2
}

private class FillNode(private val source: InteractionSource, private val press: Boolean) : Modifier.Node(), DrawModifierNode, CompositionLocalConsumerModifierNode {
    private val shown = Animatable(0f)

    override fun onAttach() {
        coroutineScope.launch {
            var pressed = false
            var focused = false
            var hovered = false
            // collectLatest would start to listen a moment too late, and a row's first focus, hover or press would show nothing.
            source.interactions.collect { interaction ->
                when (interaction) {
                    is PressInteraction.Press -> pressed = press
                    is PressInteraction.Release, is PressInteraction.Cancel -> pressed = false
                    is FocusInteraction.Focus -> focused = true
                    is FocusInteraction.Unfocus -> focused = false
                    is HoverInteraction.Enter -> hovered = true
                    is HoverInteraction.Exit -> hovered = false
                }
                val part = if (pressed || focused) 1f else if (hovered) .5f else 0f
                launch { if (part > shown.value) shown.snapTo(part) else shown.animateTo(part, tween(250)) }
            }
        }
    }

    override fun ContentDrawScope.draw() {
        if (shown.value > 0f) drawRect(currentValueOf(LocalIos).pressed, alpha = shown.value)
        drawContent()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HushpenTheme(dark: Boolean = isSystemInDarkTheme(), colors: IosColors = if (dark) IosColors.Dark else IosColors.Light, content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = if (dark) DarkScheme else LightScheme, typography = AppleType) {
        CompositionLocalProvider(
            LocalIos provides colors,
            LocalContentColor provides colors.label,
            LocalTextStyle provides AppleType.bodyLarge,
            LocalOverscrollFactory provides RubberBand,
            LocalIndication provides RowFill,
            LocalRippleConfiguration provides null,
            LocalTextSelectionColors provides TextSelectionColors(colors.tint, colors.tint.copy(alpha = .3f)),
            content = content,
        )
    }
}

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
