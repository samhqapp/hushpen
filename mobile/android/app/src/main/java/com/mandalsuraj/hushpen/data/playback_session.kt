package com.mandalsuraj.hushpen.data

/** One caller owns playback through the last sample and cleanup. Stop must reach that same caller. */
internal class PlaybackSession {
    private var stopCurrent: (() -> Unit)? = null
    private var stops = 0L

    val busy get() = synchronized(this) { stopCurrent != null }

    /** Plays nothing when a [stop] came after the one that gave [turn]. */
    fun play(stop: () -> Unit, turn: Long? = null, work: () -> Unit) {
        synchronized(this) {
            if (turn != null && turn != stops) return
            check(stopCurrent == null) { "Read aloud is already speaking." }
            stopCurrent = stop
        }
        try {
            work()
        } finally {
            synchronized(this) { stopCurrent = null }
        }
    }

    /** Stops what plays. The turn it gives back is for a request that begins here: a later stop ends it, also before [play]. */
    @Synchronized fun stop(): Long {
        stopCurrent?.invoke()
        return ++stops
    }
}
