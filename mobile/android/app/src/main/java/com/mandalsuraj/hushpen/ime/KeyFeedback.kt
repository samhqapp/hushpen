package com.mandalsuraj.hushpen.ime

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.ToneGenerator
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.provider.Settings
import android.view.HapticFeedbackConstants
import android.view.View

internal data class Pulse(val milliseconds: Long, val amplitude: Int)

internal class KeyFeedback(private val view: View) {
    private val audio: AudioManager? = view.context.getSystemService(AudioManager::class.java)
    private val vibrator: Vibrator? = runCatching { findVibrator(view.context)?.takeIf { it.hasVibrator() } }.getOrNull()
    private val amplitudes = runCatching { vibrator?.hasAmplitudeControl() }.getOrNull() == true
    private var primed = false
    private var volume = soundLevel(KeyboardPrefs().soundVolume)
    private var tap = HapticFeedbackConstants.CLOCK_TICK

    var prefs: KeyboardPrefs = KeyboardPrefs()
        set(value) {
            if (value.sound && !primed) runCatching { audio?.loadSoundEffects() }
            primed = value.sound
            volume = soundLevel(value.soundVolume)
            tap = when (value.hapticStrength) {
                HapticStrength.Light -> HapticFeedbackConstants.CLOCK_TICK
                HapticStrength.Medium -> HapticFeedbackConstants.KEYBOARD_TAP
                HapticStrength.Strong -> HapticFeedbackConstants.VIRTUAL_KEY
            }
            field = value
        }

    fun key() = press(AudioManager.FX_KEYPRESS_STANDARD)
    fun delete() = press(AudioManager.FX_KEYPRESS_DELETE)
    fun enter() = press(AudioManager.FX_KEYPRESS_RETURN)
    fun space() = press(AudioManager.FX_KEYPRESS_SPACEBAR)
    fun repeat() = press(AudioManager.FX_KEYPRESS_DELETE)

    fun longPress() = vibrate(holdStrength(strength(prefs.hapticStrength)), HapticFeedbackConstants.LONG_PRESS)
    fun trackpad() = haptic(HapticFeedbackConstants.TEXT_HANDLE_MOVE)
    fun step() = haptic(if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) HapticFeedbackConstants.SEGMENT_TICK else HapticFeedbackConstants.CLOCK_TICK)

    fun confirm() = haptic(
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.KEYBOARD_TAP,
    )

    fun reject() = haptic(
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.KEYBOARD_TAP,
    )

    private fun press(effect: Int) {
        sound(effect)
        vibrate(strength(prefs.hapticStrength), tap)
    }

    private fun vibrate(strength: Float, fallback: Int) {
        if (!prefs.haptics) return
        val device = vibrator ?: return haptic(fallback)
        try {
            if (!touchFeedbackAllowed()) return
            val pulse = pulse(strength, amplitudes)
            val effect = VibrationEffect.createOneShot(pulse.milliseconds, pulse.amplitude)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                device.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_TOUCH))
            } else {
                @Suppress("DEPRECATION")
                device.vibrate(effect, TouchAudio)
            }
        } catch (error: RuntimeException) {
            haptic(fallback)
        }
    }

    @Suppress("DEPRECATION")
    private fun touchFeedbackAllowed() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU ||
        Settings.System.getInt(view.context.contentResolver, Settings.System.HAPTIC_FEEDBACK_ENABLED, 1) != 0

    private fun haptic(constant: Int) {
        if (prefs.haptics) view.performHapticFeedback(constant, HapticFeedbackConstants.FLAG_IGNORE_VIEW_SETTING)
    }

    private fun sound(effect: Int) {
        if (!prefs.sound || volume <= 0f) return
        val manager = audio ?: return
        runCatching {
            if (manager.ringerMode == AudioManager.RINGER_MODE_NORMAL) manager.playSoundEffect(effect, volume)
        }
    }

    companion object {
        private const val QUIETEST = .05f
        private val TouchAudio by lazy {
            AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()
        }

        fun soundLevel(percent: Int): Float {
            val linear = percent.coerceIn(0, 100) / 100f
            return if (linear == 0f) 0f else (linear * linear).coerceAtLeast(QUIETEST)
        }

        fun strength(choice: HapticStrength): Float = when (choice) {
            HapticStrength.Light -> .25f
            HapticStrength.Medium -> .5f
            HapticStrength.Strong -> 1f
        }

        fun holdStrength(strength: Float): Float = (strength * 1.6f).coerceAtMost(1f)

        fun pulse(strength: Float, amplitudeControl: Boolean): Pulse = if (amplitudeControl) {
            Pulse(12L + (10 * strength).toLong(), (40 + (215 * strength).toInt()).coerceIn(1, 255))
        } else {
            Pulse(6L + (24 * strength).toLong(), VibrationEffect.DEFAULT_AMPLITUDE)
        }

        private fun findVibrator(context: Context): Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.getSystemService(VibratorManager::class.java)?.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            context.getSystemService(Vibrator::class.java)
        }
    }
}

internal class DictationCues {
    private var tones: ToneGenerator? = null

    fun play(name: String, volume: Int) {
        val generator = tones ?: try {
            ToneGenerator(AudioManager.STREAM_MUSIC, volume.coerceIn(10, 100)).also { tones = it }
        } catch (error: RuntimeException) {
            return
        }
        val (tone, length) = when (name) {
            "start" -> ToneGenerator.TONE_PROP_BEEP to 60
            "stop" -> ToneGenerator.TONE_PROP_ACK to 90
            else -> ToneGenerator.TONE_PROP_NACK to 90
        }
        generator.startTone(tone, length)
    }

    fun release() {
        tones?.release()
        tones = null
    }
}
