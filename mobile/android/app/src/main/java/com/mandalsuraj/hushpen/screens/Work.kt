package com.mandalsuraj.hushpen.screens

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async

/** The actions of one page. A failure becomes the page's [notice], and the next action clears it. */
@Stable
class Work internal constructor(private val scope: CoroutineScope, private val failed: String) {
    var notice by mutableStateOf<String?>(null)
        private set

    /** Gives true when [action] worked. */
    fun run(action: suspend () -> Unit): Deferred<Boolean> = scope.async {
        notice = null
        try {
            action()
            true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            notice = problem.message ?: failed
            false
        }
    }
}

@Composable
fun rememberWork(failed: String): Work {
    val scope = rememberCoroutineScope()
    return remember { Work(scope, failed) }
}
