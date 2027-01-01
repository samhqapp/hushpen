package com.mandalsuraj.hushpen.ime

import android.animation.ValueAnimator
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.withInfiniteAnimationFrameNanos
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.ui.IosColors
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

/** Colors after Apple's iOS 27 keyboard. The keys that type stand out from the board, and all the others share one quieter fill. */
@Immutable
internal class KeyboardStyle(
    val dark: Boolean,
    val board: Color,
    /** The hairline along the top of the board. */
    val edge: Color,
    /** Letters, digits, signs and the space bar. */
    val key: Color,
    /** Shift, delete, 123, emoji, voice, a plain return, and the other keys that type nothing. */
    val function: Color,
    /** The lower edge of every key. */
    val shadow: Color,
    /** A letter under a finger. Its callout shows the letter bigger. */
    val keyPressed: Color,
    /** Stronger feedback when key previews are off. */
    val padPressed: Color,
    /** The space bar and the function keys under a finger. */
    val functionPressed: Color,
    /** Every key while the space bar works as a trackpad. */
    val ghost: Color,
    val label: Color,
    val hint: Color,
    /** How much of the label's color the second sign of a tablet key has. */
    val sign: Float,
    /** The blue of a filled key, and what stands on it. Blue icons and words have the [tint]. */
    val action: Color,
    val onAction: Color,
    val error: Color,
    val icon: Color,
    val popup: Color,
    val popupShadow: Float,
    /** The chosen menu row, on a popup. */
    val picked: Color,
    /** The circle of the chosen emoji category, its icon, and the icons of the others. */
    val tab: Color,
    val tabIcon: Color,
    val otherTab: Color,
    val field: Color,
    /** The microphone until the speech model is ready. */
    val waiting: Color,
    val shimmer: Color,
    /** What moves with the voice. */
    val voice: Color,
    /** Switches, segments and grouped rows inside the keyboard. */
    val controls: IosColors,
) {
    val tint = controls.tint

    /** The title over a group of emoji, the same in Light and Dark. */
    val title = Color(0xFFA5A6A9)

    companion object {
        val Light = KeyboardStyle(
            dark = false,
            board = Color(0xFFE2E3E8),
            edge = Color.Transparent,
            key = Color(0xFFFFFFFF),
            function = Color(0xFFCBCED6),
            shadow = Color(0x2E000000),
            keyPressed = Color(0xFFDDDDDD),
            padPressed = Color(0xFFD0D2D9),
            functionPressed = Color(0xFFB2B5BE),
            ghost = Color(0xFFF1F2F6),
            label = Color(0xFF000000),
            hint = Color(0xCC3C3C43),
            sign = .64f,
            action = Color(0xFF007AFF),
            onAction = Color(0xFFFFFFFF),
            error = Color(0xFFFF3B30),
            icon = Color(0xFF3C3C43),
            popup = Color(0xFFFFFFFF),
            popupShadow = .17f,
            picked = Color(0xFFE4E4E6),
            tab = Color(0xFFBDBFCA),
            tabIcon = Color(0xFF000000),
            otherTab = Color(0xFF6C6D70),
            field = Color(0xFFEFF0F5),
            waiting = Color(0xFF76767B),
            shimmer = Color(0xCCFFFFFF),
            voice = Color(0xFF6C8FBB),
            controls = IosColors.Light.copy(page = Color(0xFFE2E3E8)),
        )
        val Dark = KeyboardStyle(
            dark = true,
            board = Color(0xFF222223),
            edge = Color(0xFF38383B),
            key = Color(0xFF4C4C4F),
            function = Color(0xFF353538),
            shadow = Color(0x59000000),
            keyPressed = Color(0xFF6C6C70),
            padPressed = Color(0xFF6C6C70),
            functionPressed = Color(0xFF707074),
            ghost = Color(0xFF38383A),
            label = Color(0xFFFFFFFF),
            hint = Color(0xDDEBEBF5),
            sign = .72f,
            action = Color(0xFF007AFF),
            onAction = Color(0xFFFFFFFF),
            error = Color(0xFFFF453A),
            icon = Color(0xFFD1D1D6),
            popup = Color(0xFF57575B),
            popupShadow = .4f,
            picked = Color(0xFF747478),
            tab = Color(0xFF363638),
            tabIcon = Color(0xFFA0A0A2),
            otherTab = Color(0xFF69696A),
            field = Color(0xFF3B3B3C),
            waiting = Color(0xFF98989D),
            shimmer = Color(0xCCFFFFFF),
            voice = Color(0xFF8FB0D8),
            controls = IosColors.Dark.copy(
                page = Color(0xFF222223), item = Color(0xFF363638), fill = Color(0xFF48484B), separator = Color(0xFF4A4A4D),
                track = Color(0xFF4A4A4D), off = Color(0xFF636366), chosen = Color(0xFF7C7C81),
            ),
        )
    }
}

/** A light that keeps crossing what is drawn here, and only that: the space around an icon stays as it is. */
@Composable
internal fun Modifier.shimmer(on: Boolean, color: Color): Modifier {
    if (!on) return this
    val sweep = rememberInfiniteTransition(label = "shimmer")
    val progress = sweep.animateFloat(-.6f, 1.6f, infiniteRepeatable(tween(1200, easing = LinearEasing)), label = "sweep")
    return graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
        drawContent()
        val center = size.width * progress.value
        val band = size.width * .6f
        drawRect(
            Brush.linearGradient(
                listOf(Color.Transparent, color, Color.Transparent),
                start = Offset(center - band, 0f),
                end = Offset(center + band, band / 2),
            ),
            blendMode = BlendMode.SrcAtop,
        )
    }
}

/**
 * One faint light that crosses an icon slowly and then rests. Each frame draws only this icon again. It stops while the keyboard is
 * closed, and never starts when Android's animations are off.
 */
@Composable
internal fun Modifier.shine(on: Boolean, color: Color): Modifier {
    val moves = remember { ValueAnimator.areAnimatorsEnabled() }
    if (!on || !moves) return this
    val progress = remember { mutableFloatStateOf(1f) }
    LaunchedEffect(progress) {
        while (true) {
            val start = withInfiniteAnimationFrameNanos { it }
            do withInfiniteAnimationFrameNanos { progress.floatValue = ((it - start) / SHINE_NANOS).coerceAtMost(1f) } while (progress.floatValue < 1f)
            delay(SHINE_REST)
        }
    }
    return graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithCache {
        val band = size.width
        val light = Brush.linearGradient(listOf(Color.Transparent, color, Color.Transparent), Offset.Zero, Offset(band, band * .3f))
        onDrawWithContent {
            drawContent()
            val left = (size.width + band * 1.3f) * progress.floatValue - band * 1.3f
            if (progress.floatValue < 1f) translate(left) { drawRect(light, Offset(-left, 0f), blendMode = BlendMode.SrcAtop) }
        }
    }
}

private const val SHINE_NANOS = 2.4e9f
private const val SHINE_REST = 1_600L

/** Screen size changes the key metrics, never the row order. */
internal enum class KeyScreen {
    Phone, Short, Tablet, Wide;

    companion object {
        fun of(tablet: Boolean, widthDp: Int, heightDp: Int) = when {
            heightDp < 480 -> Short
            tablet && widthDp >= 600 -> if (widthDp > heightDp) Wide else Tablet
            else -> Phone
        }
    }
}

/** The sizes of what stands on the keys, at Apple's own row height. A small [letter] is set bigger than a [capital], a digit or a sign. */
@Immutable
internal class KeyLabels(val letter: Float, val capital: Float, val word: Float, val icon: Float, val hint: Float) {
    companion object {
        val Phone = KeyLabels(letter = 24f, capital = 21f, word = 17f, icon = 22.5f, hint = 10f)
        val Tablet = KeyLabels(letter = 27f, capital = 24f, word = 19f, icon = 25f, hint = 12f)
        val Wide = KeyLabels(letter = 29f, capital = 26f, word = 20f, icon = 27f, hint = 14f)
    }
}

/** What only the keys of a tablet have, at Apple's own row height. */
@Immutable
internal class PadPlaces(
    /** From the upper right corner of a key to the ink of its small sign. */
    val sign: DpSize,
    /** The room beside the row under the emoji, and how many letter keys wide its last key is. */
    val categories: PaddingValues,
    val hide: Float,
) {
    companion object {
        val Tablet = PadPlaces(DpSize(6.dp, 6.dp), PaddingValues(start = 2.5.dp, end = 12.dp), .9f)
        val Wide = PadPlaces(DpSize(9.dp, 9.dp), PaddingValues(start = 16.dp, end = 27.dp), .65f)
    }
}

/** Sizes read from Apple's keyboards: an iPhone 402 pt wide, and an iPad 834 pt wide in both directions. */
@Immutable
internal data class KeyMetrics(
    private val row: Int,
    /** The row height at which the labels have Apple's size. */
    private val base: Float,
    private val labels: KeyLabels,
    val gap: Dp,
    val rowGap: Dp,
    val side: Dp,
    /** The bar over the keys, and the room over and under it. With the gap of the first row there is as much under the tools as over them. */
    val barHeight: Dp,
    val barTop: Dp,
    val barFoot: Dp,
    /** Tablet pull-down gestures and emoji controls. */
    val pad: PadPlaces? = null,
    val radius: Dp = Radius,
) {
    val rowHeight get() = row.dp
    private val scale get() = row / base
    private val half get() = 1 + (scale - 1) / 2
    val wordSize get() = (labels.word * half).sp
    val iconSize get() = (labels.icon * half).dp
    val hintSize get() = (labels.hint * half).sp

    /** The outer edge of the first and the last key of a row. What stands over or in the place of the keys ends there too. */
    val edge get() = side + gap / 2

    /** The size of a letter, a digit or a sign on its key. */
    fun size(text: String) = scaled(if (text[0].isLowerCase()) labels.letter else labels.capital)

    private fun scaled(size: Float) = (size * scale).sp

    /** Everything over the first row of keys. */
    val barRoom get() = barTop + barHeight + barFoot

    fun areaHeight(rows: Int) = rowHeight * rows + BottomInset

    companion object {
        private val Phone = intArrayOf(46, 50, 54, 60, 66)
        private val Short = intArrayOf(36, 38, 40, 43, 46)
        private val Tablet = intArrayOf(54, 59, 64, 70, 76)
        private val Wide = intArrayOf(58, 64, 72, 78, 84)

        fun of(step: Int, screen: KeyScreen = KeyScreen.Phone, widthDp: Int = if (screen == KeyScreen.Wide) 1316 else 823): KeyMetrics {
            val at = step.coerceIn(0, KeyboardPrefs.HeightSteps - 1)
            // Width already stretches the ten cells. Grow the other dimensions more slowly.
            val factor = (widthDp / (if (screen == KeyScreen.Wide) 1316f else 823f)).coerceIn(.75f, 1.25f)
            val height = 1f + (factor - 1f) * .4f
            return when (screen) {
                KeyScreen.Phone -> KeyMetrics(Phone[at], 54f, KeyLabels.Phone, 6.3.dp, 11.dp, 3.85.dp, 40.dp, barTop = 9.dp, barFoot = 4.dp)
                KeyScreen.Short -> KeyMetrics(Short[at], 54f, KeyLabels.Phone, 6.3.dp, 7.dp, 3.85.dp, 40.dp, barTop = 6.dp, barFoot = 2.5.dp)
                KeyScreen.Tablet -> KeyMetrics((Tablet[at] * height).roundToInt(), 64f, KeyLabels.Tablet,
                    10.dp * factor, 11.dp * height, 9.dp * factor, 44.dp, 8.dp, 3.5.dp, PadPlaces.Tablet, 10.dp * height)
                KeyScreen.Wide -> KeyMetrics((Wide[at] * height).roundToInt(), 72f, KeyLabels.Wide,
                    14.dp * factor, 12.dp * height, 16.dp * factor, 44.dp, 8.dp, 2.dp, PadPlaces.Wide, minOf(11.dp * height, 11.dp))
            }
        }

        val Radius = 9.dp
        val KeyEdge = 1.dp

        /** How far under the room over the bar a finger still takes the top edge of the board. */
        val EdgeReach = 3.dp
        val BottomInset = 2.dp
        val ResizeStep = 22.dp
        val BoardRadius = 26.dp
        val Board = RoundedCornerShape(topStart = BoardRadius, topEnd = BoardRadius)

        /** Clear space over the board for the callouts of the top row. Touches there go to the app behind it. */
        val Headroom = 20.dp

        // The callout floats above its key. Accents use the same height, with a picked cell inside.
        val CalloutWidth = 58.dp
        val CalloutHeight = 67.dp
        val CalloutGap = 3.dp
        val CalloutRadius = 16.dp
        val CalloutSize = 36.sp
        val AccentCell = 37.5.dp
        val AccentPadding = 10.dp
        val AccentRadius = 21.dp
        val AccentPick = 11.dp
        val AccentSize = 23.sp

        // The menu over the emoji key.
        val MenuWidth = 228.dp
        val MenuRow = 50.dp
        val MenuPadding = 12.5.dp
        val MenuInset = 4.7.dp
        val MenuRadius = 30.dp

        /** Apple gives the keys 320 of 402 points. */
        const val OneHandedWidth = .796f

        /** How far a finger pulls an iPad key down until its sign has taken the letter's place. Apple's keyboard types the letter at 42 and the sign at 46. */
        val PullDown = 44.dp

        /** From this width the quick settings stand in columns, and this is how high they are then. */
        val Columns = 800.dp
        val ColumnsHeight = 356.dp

        /** On a phone they are this much higher than the keys. They never cover more of the screen than [TallestBoard]. */
        val PanelRoom = 300.dp
        const val TallestBoard = .72f
    }
}
