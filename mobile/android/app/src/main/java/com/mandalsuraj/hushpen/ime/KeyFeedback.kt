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
import java.util.concurrent.Executors

/** What a pulse is for. A letter is the lightest, and a key that changes something is a little firmer, as on our iPhone keyboard. */
internal enum class Tap(val part: Float) { Letter(1f), Space(1.1f), Delete(1.15f), Modifier(1.15f), Enter(1.25f), Step(.85f), Hold(1.6f) }

internal data class Pulse(val milliseconds: Long, val amplitude: Int)

/** The sound and the vibration of a key. Android can take its time for both, so they never run on the thread that draws. */
internal class KeyFeedback(view: View) {
    private val audio: AudioManager? = view.context.getSystemService(AudioManager::class.java)
    private val vibrator: Vibrator? by lazy { motor(view.context) }
    private val amplitudes by lazy { vibrator?.hasAmplitudeControl() == true }
    private val clicks by lazy {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            vibrator?.areAllPrimitivesSupported(VibrationEffect.Composition.PRIMITIVE_CLICK) == true
    }
    private var primed = false
    private var volume = soundLevel(KeyboardPrefs().soundVolume)

    var prefs: KeyboardPrefs = KeyboardPrefs()
        set(value) {
            if (value.sound && !primed) beside { audio?.loadSoundEffects() }
            primed = value.sound
            volume = soundLevel(value.soundVolume)
            field = value
        }

    fun key() = press(AudioManager.FX_KEYPRESS_STANDARD, Tap.Letter)
    fun modifier() = press(AudioManager.FX_KEYPRESS_STANDARD, Tap.Modifier)
    fun delete() = press(AudioManager.FX_KEYPRESS_DELETE, Tap.Delete)
    fun enter() = press(AudioManager.FX_KEYPRESS_RETURN, Tap.Enter)
    fun space() = press(AudioManager.FX_KEYPRESS_SPACEBAR, Tap.Space)

    /** A held delete key goes on more softly than it began. */
    fun repeat() = press(AudioManager.FX_KEYPRESS_DELETE, Tap.Step)

    fun longPress() = vibrate(Tap.Hold)
    fun trackpad() = vibrate(Tap.Step)
    fun step() = vibrate(Tap.Step)
    fun confirm() = vibrate(Tap.Hold)

    fun reject() = play {
        val pulse = pulse(strength(prefs.hapticStrength, Tap.Hold), amplitudes)
        VibrationEffect.createWaveform(longArrayOf(0, pulse.milliseconds, 70, pulse.milliseconds), -1)
    }

    private fun press(effect: Int, tap: Tap) {
        sound(effect)
        vibrate(tap)
    }

    private fun vibrate(tap: Tap) = play {
        val strength = strength(prefs.hapticStrength, tap)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && clicks) {
            VibrationEffect.startComposition().addPrimitive(VibrationEffect.Composition.PRIMITIVE_CLICK, strength).compose()
        } else {
            val pulse = pulse(strength, amplitudes)
            VibrationEffect.createOneShot(pulse.milliseconds, pulse.amplitude)
        }
    }

    /**
     * Android takes a short pulse with no usage for touch feedback, and drops it while its own touch vibration is
     * off. The keyboard has its own switch, so from Android 13 on the pulse says that it is something else.
     */
    private fun play(effect: () -> VibrationEffect) {
        if (!prefs.haptics) return
        beside {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                vibrator?.vibrate(effect(), VibrationAttributes.createForUsage(VibrationAttributes.USAGE_MEDIA))
            } else {
                vibrator?.vibrate(effect())
            }
        }
    }

    private fun sound(effect: Int) {
        val loud = volume
        if (!prefs.sound || loud <= 0f) return
        beside { if (audio?.ringerMode == AudioManager.RINGER_MODE_NORMAL) audio.playSoundEffect(effect, loud) }
    }

    private fun beside(work: () -> Unit) = Beside.execute {
        try {
            work()
        } catch (error: RuntimeException) {
            Log.w("Hushpen", "Key feedback failed.", error)
        }
    }

    companion object {
        /** One thread for all of it, so the keys keep their order. */
        private val Beside = Executors.newSingleThreadExecutor()
        private const val QUIETEST = .05f

        fun soundLevel(percent: Int): Float {
            val linear = percent.coerceIn(0, 100) / 100f
            return if (linear == 0f) 0f else (linear * linear).coerceAtLeast(QUIETEST)
        }

        fun strength(choice: HapticStrength, tap: Tap): Float = (tap.part * when (choice) {
            HapticStrength.Light -> .4f
            HapticStrength.Medium -> .65f
            HapticStrength.Strong -> 1f
        }).coerceAtMost(1f)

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
