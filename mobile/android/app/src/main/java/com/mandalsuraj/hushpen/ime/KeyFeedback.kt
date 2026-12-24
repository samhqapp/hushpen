package com.mandalsuraj.hushpen.ime

import android.content.Context
import android.media.AudioManager
import android.media.ToneGenerator
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.util.Log
import android.view.View

internal data class Pulse(val milliseconds: Long, val amplitude: Int)

internal class KeyFeedback(view: View) {
    private val audio: AudioManager? = view.context.getSystemService(AudioManager::class.java)
    private val vibrator: Vibrator? = motor(view.context)
    private val amplitudes = vibrator?.hasAmplitudeControl() == true
    private val clicks = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
        vibrator?.areAllPrimitivesSupported(VibrationEffect.Composition.PRIMITIVE_CLICK) == true
    private var primed = false
    private var volume = soundLevel(KeyboardPrefs().soundVolume)

    var prefs: KeyboardPrefs = KeyboardPrefs()
        set(value) {
            if (value.sound && !primed) runCatching { audio?.loadSoundEffects() }
            primed = value.sound
            volume = soundLevel(value.soundVolume)
            field = value
        }

    fun key() = press(AudioManager.FX_KEYPRESS_STANDARD)
    fun delete() = press(AudioManager.FX_KEYPRESS_DELETE)
    fun enter() = press(AudioManager.FX_KEYPRESS_RETURN)
    fun space() = press(AudioManager.FX_KEYPRESS_SPACEBAR)
    fun repeat() = press(AudioManager.FX_KEYPRESS_DELETE)

    fun longPress() = vibrate(holdStrength(strength(prefs.hapticStrength)))
    fun trackpad() = vibrate(strength(prefs.hapticStrength))
    fun step() = vibrate(strength(prefs.hapticStrength))
    fun confirm() = vibrate(holdStrength(strength(prefs.hapticStrength)))

    fun reject() {
        val pulse = pulse(holdStrength(strength(prefs.hapticStrength)), amplitudes)
        play(VibrationEffect.createWaveform(longArrayOf(0, pulse.milliseconds, 70, pulse.milliseconds), -1))
    }

    private fun press(effect: Int) {
        sound(effect)
        vibrate(strength(prefs.hapticStrength))
    }

    private fun vibrate(strength: Float) {
        val pulse = pulse(strength, amplitudes)
        play(
            if (clicks) {
                VibrationEffect.startComposition().addPrimitive(VibrationEffect.Composition.PRIMITIVE_CLICK, strength).compose()
            } else {
                VibrationEffect.createOneShot(pulse.milliseconds, pulse.amplitude)
            },
        )
    }

    /**
     * Android takes a short pulse with no usage for touch feedback, and drops it while its own touch vibration is
     * off. The keyboard has its own switch, so from Android 13 on the pulse says that it is something else.
     */
    private fun play(effect: VibrationEffect) {
        if (!prefs.haptics) return
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                vibrator?.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_MEDIA))
            } else {
                vibrator?.vibrate(effect)
            }
        } catch (error: RuntimeException) {
            Log.w("Hushpen", "Key vibration failed.", error)
        }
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

        fun soundLevel(percent: Int): Float {
            val linear = percent.coerceIn(0, 100) / 100f
            return if (linear == 0f) 0f else (linear * linear).coerceAtLeast(QUIETEST)
        }

        fun strength(choice: HapticStrength): Float = when (choice) {
            HapticStrength.Light -> .4f
            HapticStrength.Medium -> .65f
            HapticStrength.Strong -> 1f
        }

        fun holdStrength(strength: Float): Float = (strength * 1.6f).coerceAtMost(1f)

        fun pulse(strength: Float, amplitudeControl: Boolean): Pulse = if (amplitudeControl) {
            Pulse(12L + (10 * strength).toLong(), (40 + (215 * strength).toInt()).coerceIn(1, 255))
        } else {
            Pulse(6L + (24 * strength).toLong(), VibrationEffect.DEFAULT_AMPLITUDE)
        }

        /** The vibration motor, or null on a device without one. Many tablets have none. */
        fun motor(context: Context): Vibrator? {
            val found = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                context.getSystemService(VibratorManager::class.java)?.defaultVibrator
            } else {
                @Suppress("DEPRECATION")
                context.getSystemService(Vibrator::class.java)
            }
            return found?.takeIf { it.hasVibrator() }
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
