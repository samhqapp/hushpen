package com.mandalsuraj.hushpen

import android.app.Application
import android.content.Context
import android.util.Log
import java.io.File
import java.io.IOException
import java.net.URL
import java.net.URLConnection
import java.net.URLStreamHandler
import com.mandalsuraj.hushpen.download.Downloads
import com.mandalsuraj.hushpen.notes.NoteStore
import com.mandalsuraj.hushpen.notes.Notes
import com.mandalsuraj.hushpen.notes.NotesHost
import com.mandalsuraj.hushpen.notes.PhoneMicrophone
import com.mandalsuraj.hushpen.notes.RecordingService
import com.mandalsuraj.hushpen.notes.RepositorySpeech
import com.mandalsuraj.hushpen.screens.RepositoryClone
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/** What the compiler may use in the faster library (armv8.2-a with dot product and half precision, see mobile/build-core.sh). */
private val Arm82 = setOf("atomics", "crc32", "asimdrdm", "fphp", "asimdhp", "asimddp")

/** The Rust library for this chip. Linux names a feature in /proc/cpuinfo only when every core has it. */
internal fun coreFor(cpuinfo: Sequence<String>): String {
    val features = cpuinfo.firstOrNull { it.startsWith("Features") }?.substringAfter(':')?.split(' ').orEmpty()
    return if (features.containsAll(Arm82)) "hushpen_mobile_arm82" else "hushpen_mobile"
}

class PhoneApplication : Application(), NotesHost {
    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        // The generated Rust bindings read this name once, before their first call.
        val core = try { File("/proc/cpuinfo").useLines { coreFor(it) } } catch (_: IOException) { "hushpen_mobile" }
        System.setProperty("uniffi.component.hushpen_mobile.libraryOverride", core)
        URL.setURLStreamHandlerFactory { protocol ->
            if (protocol == "http" || protocol == "https") object : URLStreamHandler() {
                override fun openConnection(url: URL): URLConnection =
                    throw IOException("Platform HTTP is disabled. Rust owns network access.")
            } else null
        }
    }

    override fun onCreate() {
        super.onCreate()
        // Not in the background: no page may have a recording in there yet.
        RepositoryClone.visits(cacheDir).deleteRecursively()
    }

    val repository by lazy { PhoneRepository(this) }
    val downloads by lazy { Downloads(this) }

    /** For work that goes on when its page is closed. A failure in it, as with a full storage, does not end the keyboard. */
    override val background = CoroutineScope(SupervisorJob() + Dispatchers.Default + CoroutineExceptionHandler { _, problem ->
        Log.e("Hushpen", "Work in the background failed.", problem)
    })
    override val notes by lazy {
        Notes(NoteStore(this), RepositorySpeech(repository), PhoneMicrophone(this, repository), background, sync = repository, onWork = { RecordingService.follow(this, it) })
    }
}
