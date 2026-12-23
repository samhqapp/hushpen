package com.mandalsuraj.hushpen.ime

import android.media.AudioManager
import android.media.ToneGenerator
import android.os.Build
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.View

internal class KeyFeedback(private val view: View) {
    private val audio: AudioManager? = view.context.getSystemService(AudioManager::class.java)
    private var ringerChecked = 0L
    private var ringerNormal = false
    private var volume = 0f
    private var tap = HapticFeedbackConstants.CLOCK_TICK

    var prefs: KeyboardPrefs = KeyboardPrefs()
        set(value) {
            if (value.sound && !field.sound) audio?.loadSoundEffects()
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

    fun repeat() {
        sound(AudioManager.FX_KEYPRESS_DELETE)
        haptic(HapticFeedbackConstants.CLOCK_TICK)
    }

    fun longPress() = haptic(HapticFeedbackConstants.LONG_PRESS)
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
        haptic(tap)
    }

    private fun haptic(constant: Int) {
        if (prefs.haptics) view.performHapticFeedback(constant, HapticFeedbackConstants.FLAG_IGNORE_VIEW_SETTING)
    }

    private fun sound(effect: Int) {
        if (!prefs.sound || volume <= 0f) return
        val manager = audio ?: return
        val now = SystemClock.uptimeMillis()
        if (ringerChecked == 0L || now - ringerChecked > RINGER_CHECK_MS) {
            ringerNormal = manager.ringerMode == AudioManager.RINGER_MODE_NORMAL
            ringerChecked = now
        }
        if (ringerNormal) manager.playSoundEffect(effect, volume)
    }

    companion object {
        private const val RINGER_CHECK_MS = 1_000L

        fun soundLevel(percent: Int): Float {
            val linear = percent.coerceIn(0, 100) / 100f
            return linear * linear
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
