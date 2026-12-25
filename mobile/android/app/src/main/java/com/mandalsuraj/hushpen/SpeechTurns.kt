package com.mandalsuraj.hushpen

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * The turns at the speech engine, which does one thing at a time. A dictation goes first: a recording of the app that is
 * being read stops for it, and is read again behind it. [stop] ends what the engine does now.
 */
internal class SpeechTurns(private val stop: () -> Unit) {
    private class Reading(val again: Boolean) { @Volatile var stopped = false }

    /** Whoever holds it uses the engine. */
    val engine = Mutex()
    /** How many steps of a dictation wait or run. */
    private val steps = MutableStateFlow(0)
    private var live = false
    private var reading: Reading? = null

    /** No recording is read while [work] runs. */
    suspend fun <T> first(work: suspend () -> T): T {
        synchronized(this) {
            steps.value++
            reading?.takeIf { it.again }?.let {
                it.stopped = true
                stop()
            }
        }
        try {
            return work()
        } finally {
            synchronized(this) { steps.value-- }
        }
    }

    /** Runs [work] with the engine, before any recording. */
    suspend fun <T> use(work: suspend () -> T): T = first { engine.withLock { work() } }

    /** A live dictation has the engine from its start to its end, although nobody holds [engine] in between. */
    fun live(on: Boolean) = synchronized(this) {
        if (live != on) {
            live = on
            if (on) steps.value++ else steps.value--
        }
    }

    /** Ends the dictation in the engine. A recording that is being read goes on. */
    fun cancel() = synchronized(this) {
        if (reading == null) stop()
        live(false)
    }

    /** Reads a recording: [prepare] loads the model for [work]. A dictation waits for it unless it may start [again]. */
    suspend fun <T : Any> read(again: Boolean, prepare: suspend () -> Unit = { }, work: suspend () -> T): T {
        while (true) {
            while (steps.value > 0) {
                steps.first { it == 0 }
                delay(PAUSE_MS)
            }
            val turn = Reading(again)
            engine.withLock {
                val free = synchronized(this) { (steps.value == 0).also { if (it) reading = turn } }
                if (!free) return@withLock null
                try {
                    prepare()
                    if (turn.stopped) null else work()
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (problem: Exception) {
                    if (turn.stopped) null else throw problem
                } finally {
                    synchronized(this) { reading = null }
                }
            }?.let { return it }
        }
    }

    private companion object {
        /** The steps of one dictation follow each other faster than this. */
        const val PAUSE_MS = 1_000L
    }
}
