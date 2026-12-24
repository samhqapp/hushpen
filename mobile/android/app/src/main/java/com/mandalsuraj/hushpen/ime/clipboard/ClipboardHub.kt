package com.mandalsuraj.hushpen.ime.clipboard

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.util.Log
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.content.FileProvider
import com.mandalsuraj.hushpen.ime.KeyboardPrefs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.security.DigestInputStream
import java.security.MessageDigest

class ClipboardHub(
    private val context: Context,
    private val scope: CoroutineScope,
    private val prefs: () -> KeyboardPrefs,
) {
    private val io = Dispatchers.IO.limitedParallelism(1)
    private val store by lazy { ClipboardStore(context) }
    private val manager: ClipboardManager? = context.getSystemService(ClipboardManager::class.java)
    private val mutableItems = MutableStateFlow<List<Clip>>(emptyList())
    val items: StateFlow<List<Clip>> = mutableItems
    private val mutableBroken = MutableStateFlow(false)

    /** The last read or save failed, so an empty list does not mean that nothing was copied. */
    val broken: StateFlow<Boolean> = mutableBroken
    private val thumbs = object : LruCache<Long, ImageBitmap>(THUMB_BYTES) {
        override fun sizeOf(key: Long, value: ImageBitmap) = value.asAndroidBitmap().allocationByteCount
    }
    private val listener = ClipboardManager.OnPrimaryClipChangedListener { capture() }
    private val saved = context.getSharedPreferences("clipboard", Context.MODE_PRIVATE)
    private var watching = false
    @Volatile private var loaded = 0
    @Volatile private var ended = false

    /**
     * Listens for as long as the keyboard service lives, open or closed. Android tells the default
     * keyboard about every copy, but a listener that starts with the keyboard hears only the newest one.
     * Called again on each open, for a copy made while the service was not running.
     */
    fun start() {
        if (!prefs().clipboard) return
        if (!watching) manager?.addPrimaryClipChangedListener(listener)
        watching = true
        capture()
    }

    fun stop() {
        if (watching) manager?.removePrimaryClipChangedListener(listener)
        watching = false
        trim()
    }

    /** Frees the thumbnails and the long tail while the keyboard is closed. */
    fun trim() {
        thumbs.evictAll()
        if (mutableItems.value.size > ClipPolicy.HOT) {
            mutableItems.value = mutableItems.value.take(ClipPolicy.HOT)
            loaded = ClipPolicy.HOT
            ended = false
        }
    }

    fun open() {
        if (!prefs().clipboard) return
        work {
            sweep()
            reload(maxOf(loaded, ClipPolicy.HOT))
        }
    }

    fun more() {
        if (ended) return
        work {
            val next = store.page(loaded, ClipPolicy.PAGE)
            ended = next.size < ClipPolicy.PAGE
            loaded += next.size
            if (next.isNotEmpty()) mutableItems.value = (mutableItems.value + next).distinctBy { it.id }
        }
    }

    fun pin(clip: Clip) = work {
        store.setPinned(clip.id, !clip.pinned)
        reload(loaded)
    }

    fun delete(clip: Clip) = work {
        store.delete(listOf(clip.id))
        thumbs.remove(clip.id)
        reload(loaded)
    }

    fun clear() = work {
        store.clear(keepPinned = true)
        thumbs.evictAll()
        reload(ClipPolicy.HOT)
    }

    suspend fun text(clip: Clip): String? = withContext(io) { store.text(clip.id) }

    fun file(clip: Clip): File? = clip.file?.let(store::image)

    suspend fun thumbnail(clip: Clip): ImageBitmap? {
        val name = clip.file ?: return null
        thumbs.get(clip.id)?.let { return it }
        return withContext(Dispatchers.IO) {
            val file = store.thumb(name).takeIf(File::isFile) ?: return@withContext null
            BitmapFactory.decodeFile(file.path)?.asImageBitmap()?.also { thumbs.put(clip.id, it) }
        }
    }

    fun share(clip: Clip): Uri? = file(clip)?.takeIf(File::isFile)?.let { uri(context, it) }

    /** Saves the current clip. Each copy counts once, so a clip that was deleted from the history does not come back. */
    private fun capture() {
        val settings = prefs()
        if (!settings.clipboard) return
        val clip = try {
            // The description is small and says enough. The clip itself can be large, so it is fetched only when it is new.
            manager?.primaryClipDescription?.takeIf(::wanted)?.let { manager.primaryClip }?.takeIf { wanted(it.description) }
        } catch (error: RuntimeException) {
            Log.w("Hushpen", "The clipboard could not be read.", error)
            null
        } ?: return
        if (clip.itemCount == 0) return
        val copied = clip.description.timestamp
        work {
            // A copy and an open of the keyboard can both bring the same clip here before it is saved.
            if (!wanted(clip.description)) return@work
            save(clip, settings.clipImages)
            // Only now, so a copy that could not be saved gets another try on the next open.
            saved.edit().putLong(SEEN, copied).apply()
            sweep()
            reload(maxOf(loaded, ClipPolicy.HOT))
        }
    }

    private fun wanted(clip: ClipDescription) =
        ClipPolicy.isNew(clip.timestamp, saved.getLong(SEEN, 0)) && !sensitive(clip) && !ClipboardProvider.passing(clip.label?.toString().orEmpty())

    private fun save(clip: ClipData, images: Boolean) {
        val item = clip.getItemAt(0)
        val uri = item.uri
        val mime = (0 until clip.description.mimeTypeCount).map(clip.description::getMimeType).firstOrNull { it.startsWith("image/") }
        if (uri != null && mime != null) {
            if (images) saveImage(uri, mime)
            return
        }
        val text = (item.text ?: item.coerceToText(context))?.toString().orEmpty()
        if (text.isBlank() || text.length > ClipPolicy.MAX_TEXT_CHARS) return
        store.put(ClipPolicy.hash(text), text, null, null, System.currentTimeMillis())
    }

    private fun saveImage(uri: Uri, mime: String) {
        val temp = File.createTempFile("incoming-", ".tmp", store.folder)
        try {
            val digest = MessageDigest.getInstance("SHA-256")
            val input = context.contentResolver.openInputStream(uri) ?: return
            var total = 0L
            DigestInputStream(input, digest).use { stream ->
                temp.outputStream().use { output ->
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        val count = stream.read(buffer)
                        if (count < 0) break
                        total += count
                        if (total > ClipPolicy.MAX_IMAGE_BYTES) return
                        output.write(buffer, 0, count)
                    }
                }
            }
            if (total == 0L) return
            val hash = ClipPolicy.hex(digest.digest())
            val name = "img-${hash.take(32)}.${ClipPolicy.extension(mime)}"
            val target = store.image(name)
            if (!target.isFile && !temp.renameTo(target)) return
            if (!store.thumb(name).isFile && !thumbnail(target, store.thumb(name))) {
                if (!store.has(hash)) target.delete()
                return
            }
            store.put(hash, null, name, mime, System.currentTimeMillis())
        } finally {
            temp.delete()
        }
    }

    private fun thumbnail(source: File, target: File): Boolean {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(source.path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return false
        val options = BitmapFactory.Options().apply {
            inSampleSize = ClipPolicy.sampleSize(bounds.outWidth, bounds.outHeight, ClipPolicy.THUMB_PX)
            inPreferredConfig = Bitmap.Config.RGB_565
        }
        val bitmap = BitmapFactory.decodeFile(source.path, options) ?: return false
        return try {
            target.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 78, it) }
        } finally {
            bitmap.recycle()
        }
    }

    private fun sweep() {
        val settings = prefs()
        val gone = ClipPolicy.expired(store.meta(), System.currentTimeMillis(), settings.clipMaxAgeDays, settings.clipMaxItems)
        if (gone.isEmpty()) return
        store.delete(gone)
        gone.forEach(thumbs::remove)
    }

    private fun reload(count: Int) {
        val rows = store.page(0, count.coerceAtLeast(ClipPolicy.HOT))
        loaded = rows.size
        ended = false
        mutableItems.value = rows
    }

    private fun work(block: () -> Unit) {
        scope.launch(io) {
            mutableBroken.value = try {
                block()
                false
            } catch (error: Exception) {
                Log.w("Hushpen", "Clipboard work failed.", error)
                true
            }
        }
    }

    companion object {
        private const val SEEN = "seen"
        private const val THUMB_BYTES = 8 * 1024 * 1024

        private fun sensitive(description: ClipDescription): Boolean {
            val extras = description.extras ?: return false
            return extras.getBoolean("android.content.extra.IS_SENSITIVE", false)
        }

        fun uri(context: Context, file: File): Uri? {
            val providers = try {
                context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PROVIDERS).providers
            } catch (error: PackageManager.NameNotFoundException) {
                null
            } ?: return null
            providers.firstOrNull { it.name == ClipboardProvider::class.java.name && ClipboardProvider.valid(file.name) }?.let {
                return Uri.Builder().scheme("content").authority(it.authority).appendPath(file.name).build()
            }
            val authorities = providers.filter { it.grantUriPermissions }.flatMap { it.authority.orEmpty().split(';') }.filter { it.isNotBlank() }
            fun find(candidate: File) = authorities.firstNotNullOfOrNull { authority ->
                try {
                    FileProvider.getUriForFile(context, authority, candidate)
                } catch (error: RuntimeException) {
                    null
                }
            }
            find(file)?.let { return it }
            if (authorities.isEmpty()) return null
            val copy = File(File(context.cacheDir, "clipboard").apply { mkdirs() }, file.name)
            return try {
                file.copyTo(copy, overwrite = true)
                find(copy)
            } catch (error: java.io.IOException) {
                null
            }
        }
    }
}
