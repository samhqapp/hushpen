package com.mandalsuraj.hushpen.data

/** One caller owns playback through the last sample and cleanup. Stop must reach that same caller. */
internal class PlaybackSession {
    private var stopCurrent: (() -> Unit)? = null

    val busy get() = synchronized(this) { stopCurrent != null }

    fun play(stop: () -> Unit, prepare: () -> Unit = {}, work: () -> Unit) {
        synchronized(this) {
            check(stopCurrent == null) { "Read aloud is already speaking." }
            prepare()
            stopCurrent = stop
        }
        try {
            work()
        } finally {
            synchronized(this) { stopCurrent = null }
        }
    }

    @Synchronized fun stop() {
        stopCurrent?.invoke()
    }
}
