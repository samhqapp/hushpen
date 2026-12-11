package com.mandalsuraj.hushpen.ime

import android.media.AudioManager
import android.os.Build
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.View

/** Key sounds and haptics. Call on key down, so the feedback lands with the touch. */
internal class KeyFeedback(private val view: View) {
    private val audio: AudioManager? = view.context.getSystemService(AudioManager::class.java)
    private var ringerChecked = 0L
    private var ringerNormal = false

    var prefs: KeyboardPrefs = KeyboardPrefs()
        set(value) {
            // Loads the samples ahead of the first key, which would otherwise play late.
            if (value.sound && !field.sound) audio?.loadSoundEffects()
            field = value
        }

    fun key() = press(AudioManager.FX_KEYPRESS_STANDARD)
    fun delete() = press(AudioManager.FX_KEYPRESS_DELETE)
    fun enter() = press(AudioManager.FX_KEYPRESS_RETURN)
    fun space() = press(AudioManager.FX_KEYPRESS_SPACEBAR)

    fun longPress() = haptic(HapticFeedbackConstants.LONG_PRESS)
    fun trackpad() = haptic(HapticFeedbackConstants.TEXT_HANDLE_MOVE)

    fun confirm() = haptic(
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.KEYBOARD_TAP,
    )

    fun reject() = haptic(
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.KEYBOARD_TAP,
    )

    private fun press(effect: Int) {
        sound(effect)
        haptic(
            when (prefs.hapticStrength) {
                HapticStrength.Light -> HapticFeedbackConstants.CLOCK_TICK
                HapticStrength.Medium -> HapticFeedbackConstants.KEYBOARD_TAP
                HapticStrength.Strong -> HapticFeedbackConstants.VIRTUAL_KEY
            },
        )
    }

    private fun haptic(constant: Int) {
        if (prefs.haptics) view.performHapticFeedback(constant, HapticFeedbackConstants.FLAG_IGNORE_VIEW_SETTING)
    }

    private fun sound(effect: Int) {
        if (!prefs.sound) return
        val manager = audio ?: return
        // The ringer mode is a system call, so one answer serves a second of typing.
        val now = SystemClock.uptimeMillis()
        if (ringerChecked == 0L || now - ringerChecked > RINGER_CHECK_MS) {
            ringerNormal = manager.ringerMode == AudioManager.RINGER_MODE_NORMAL
            ringerChecked = now
        }
        if (ringerNormal) manager.playSoundEffect(effect, SOUND_VOLUME)
    }

    private companion object {
        const val RINGER_CHECK_MS = 1_000L
        const val SOUND_VOLUME = .4f
    }
}
