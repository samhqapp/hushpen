package com.mandalsuraj.hushpen

import android.app.Application
import android.content.Context
import java.io.File
import java.io.IOException
import java.net.URL
import java.net.URLConnection
import java.net.URLStreamHandler
import com.mandalsuraj.hushpen.download.Downloads

/** What the compiler may use in the faster library (armv8.2-a with dot product and half precision, see mobile/build-core.sh). */
private val Arm82 = setOf("atomics", "crc32", "asimdrdm", "fphp", "asimdhp", "asimddp")

/** The Rust library for this chip. Linux names a feature in /proc/cpuinfo only when every core has it. */
internal fun coreFor(cpuinfo: Sequence<String>): String {
    val features = cpuinfo.firstOrNull { it.startsWith("Features") }?.substringAfter(':')?.split(' ').orEmpty()
    return if (features.containsAll(Arm82)) "hushpen_mobile_arm82" else "hushpen_mobile"
}

class PhoneApplication : Application() {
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

    val repository by lazy { PhoneRepository(this) }
    val downloads by lazy { Downloads(this) }
}
