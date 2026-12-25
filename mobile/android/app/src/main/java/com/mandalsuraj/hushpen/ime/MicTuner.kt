package com.mandalsuraj.hushpen.ime

import android.content.Context
import kotlin.math.log10
import kotlin.math.sqrt

data class MicLevels(val noise: Double, val speech: Double, val clipped: Double) {
    val signalToNoise: Double get() = MicTuner.decibels(speech) - MicTuner.decibels(noise)
}

data class MicTrial(val settings: MicSettings, val levels: MicLevels)

object MicTuner {
    private const val FRAME = Microphone.SAMPLE_RATE / 50
    private const val TARGET = 0.1
    private const val QUIET = 0.004
    const val TRIAL_MS = 1_600

    val Candidates = listOf(
        MicSettings(),
        MicSettings(noiseSuppressor = true),
        MicSettings(autoGain = true),
        MicSettings(noiseSuppressor = true, autoGain = true),
    )

    fun decibels(level: Double): Double = 20 * log10(level.coerceAtLeast(1e-6))

    fun analyze(samples: ShortArray): MicLevels {
        val frames = samples.size / FRAME
        if (frames == 0) return MicLevels(0.0, 0.0, 0.0)
        val levels = DoubleArray(frames)
        var clipped = 0
        for (frame in 0 until frames) {
            var sum = 0.0
            for (index in frame * FRAME until (frame + 1) * FRAME) {
                val value = samples[index] / 32768.0
                sum += value * value
                if (samples[index] >= 32_700 || samples[index] <= -32_700) clipped++
            }
            levels[frame] = sqrt(sum / FRAME)
        }
        levels.sort()
        return MicLevels(levels[frames / 10], levels[(frames * 9 / 10).coerceAtMost(frames - 1)], clipped.toDouble() / (frames * FRAME))
    }

    fun score(levels: MicLevels): Double {
        val quiet = if (levels.speech < QUIET) 20.0 else 0.0
        return levels.signalToNoise - levels.clipped * 2_000 - quiet
    }

    fun gain(levels: MicLevels): Int {
        if (levels.speech < QUIET) return 100
        val wanted = (TARGET / levels.speech * 100).toInt()
        val safe = KeyboardPrefs.GainChoices.filter { it <= wanted }.maxOrNull() ?: KeyboardPrefs.GainChoices.first()
        return if (levels.clipped > 0.001) minOf(safe, 100) else safe
    }

    fun best(trials: List<MicTrial>): MicSettings? {
        val winner = trials.maxByOrNull { score(it.levels) } ?: return null
        return winner.settings.copy(gain = gain(winner.levels))
    }

    fun heard(trials: List<MicTrial>): Boolean = trials.any { it.levels.speech >= QUIET }

    suspend fun run(context: Context, onStep: (Int, Int) -> Unit): List<MicTrial> = Candidates.mapIndexed { index, settings ->
        onStep(index + 1, Candidates.size)
        MicTrial(settings, analyze(Microphone.sample(context, settings, TRIAL_MS)))
    }
}
