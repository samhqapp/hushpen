package com.mandalsuraj.hushpen.ime

import android.content.ContentResolver
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.util.LruCache
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.lifecycleScope
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ime.clipboard.ClipPolicy
import com.mandalsuraj.hushpen.ui.appleFling
import com.mandalsuraj.hushpen.ui.edgeFade
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/** Pictures and GIFs the user chose as stickers. They stay in the app's own folder until the user sends one. */
object Stickers {
    private const val SIZE = 512
    private const val MAX_BYTES = 10 * 1024 * 1024
    private val Moving = setOf("image/gif", "image/webp")
    const val MAX_PICK = 20
    private val mutableItems = MutableStateFlow<List<File>>(emptyList())
    val items: StateFlow<List<File>> = mutableItems
    private val stills = object : LruCache<String, ImageBitmap>(8 * 1024 * 1024) {
        override fun sizeOf(key: String, value: ImageBitmap) = value.asAndroidBitmap().allocationByteCount
    }

    /** When the picture picker closed. */
    @Volatile internal var closedAt = 0L

    /**
     * After the picture picker the keyboard opens with the stickers, as it was left. Android can connect the same field
     * twice in a row, so this holds for a moment and not for one opening.
     */
    internal fun back() = SystemClock.uptimeMillis() - closedAt < 2_000

    fun folder(context: Context) = File(context.filesDir, "stickers")

    /** The small picture of a sticker, when it is still in memory. */
    fun kept(file: File): ImageBitmap? = stills[file.name]

    suspend fun still(file: File): ImageBitmap? = kept(file) ?: withContext(Dispatchers.IO) {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.path, bounds)
        val options = BitmapFactory.Options().apply { inSampleSize = ClipPolicy.sampleSize(bounds.outWidth, bounds.outHeight, 200) }
        BitmapFactory.decodeFile(file.path, options)?.asImageBitmap()?.also { stills.put(file.name, it) }
    }

    /** Frees the pictures while the keyboard is closed. */
    fun trim() = stills.evictAll()

    suspend fun load(context: Context) = withContext(Dispatchers.IO) {
        mutableItems.value = folder(context).listFiles { file -> file.name.startsWith("stk-") && !file.name.endsWith(".tmp") }.orEmpty().sortedByDescending { it.lastModified() }
    }

    suspend fun delete(context: Context, file: File) {
        withContext(Dispatchers.IO) { file.delete() }
        load(context)
    }

    /** Returns how many pictures could not be read. */
    suspend fun add(context: Context, pictures: List<Uri>): Int {
        val failed = withContext(Dispatchers.IO) {
            pictures.count { uri ->
                try {
                    save(folder(context).apply { mkdirs() }, context.contentResolver, uri)
                    false
                } catch (error: IOException) {
                    Log.w("Hushpen", "A sticker was not saved.", error)
                    true
                }
            }
        }
        load(context)
        return failed
    }

    /**
     * A still picture is drawn again at sticker size, so its hidden data, such as the place it was
     * taken, is gone. A moving one keeps its frames and is copied as it is.
     */
    private fun save(folder: File, resolver: ContentResolver, uri: Uri) {
        var moving = false
        var type = "image/png"
        val picture = ImageDecoder.decodeBitmap(ImageDecoder.createSource(resolver, uri)) { decoder, info, _ ->
            type = info.mimeType
            moving = info.isAnimated && type in Moving
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val scale = SIZE / maxOf(info.size.width, info.size.height).toFloat()
            if (scale < 1f) decoder.setTargetSize((info.size.width * scale).toInt().coerceAtLeast(1), (info.size.height * scale).toInt().coerceAtLeast(1))
        }
        val temp = File.createTempFile("stk-", ".tmp", folder)
        try {
            if (moving) copy(resolver, uri, temp) else temp.outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
            val hash = ClipPolicy.hex(MessageDigest.getInstance("SHA-256").digest(temp.readBytes())).take(32)
            val target = File(folder, "stk-$hash.${if (moving) ClipPolicy.extension(type) else "png"}")
            if (!temp.renameTo(target)) throw IOException("The picture could not be stored.")
            target.setLastModified(System.currentTimeMillis())
        } finally {
            picture.recycle()
            temp.delete()
        }
    }

    private fun copy(resolver: ContentResolver, uri: Uri, target: File) {
        val input = resolver.openInputStream(uri) ?: throw IOException("The picture could not be opened.")
        input.use { source ->
            target.outputStream().use { output ->
                val buffer = ByteArray(64 * 1024)
                var total = 0
                while (true) {
                    val count = source.read(buffer)
                    if (count < 0) break
                    total += count
                    if (total > MAX_BYTES) throw IOException("The picture is larger than 10 MB.")
                    output.write(buffer, 0, count)
                }
            }
        }
    }
}

/** Opens Android's own picture picker, which shows the app only the pictures the user taps. */
class StickerPickerActivity : ComponentActivity() {
    private val picker = registerForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(Stickers.MAX_PICK)) { pictures ->
        lifecycleScope.launch {
            val failed = withContext(NonCancellable) { Stickers.add(applicationContext, pictures) }
            if (failed > 0) {
                val text = if (failed == 1) "One picture could not be added." else "$failed pictures could not be added."
                Toast.makeText(applicationContext, text, Toast.LENGTH_LONG).show()
            }
            finish()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // This page shows nothing itself. With the keyboard's focus it would hide the keyboard, which then can stay away.
        window.addFlags(WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM)
        if (savedInstanceState == null) picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
    }

    override fun finish() {
        Stickers.closedAt = SystemClock.uptimeMillis()
        super.finish()
    }
}

@Composable
internal fun StickerPage(board: Board, model: KeyboardViewModel, modifier: Modifier) {
    val style = board.style
    val stickers by Stickers.items.collectAsState()
    var chosen by remember { mutableStateOf<File?>(null) }
    val scroll = rememberLazyGridState()
    LaunchedEffect(Unit) { model.loadStickers() }
    LazyVerticalGrid(
        GridCells.Adaptive(76.dp),
        modifier.fillMaxWidth().edgeFade(scroll),
        state = scroll,
        contentPadding = PaddingValues(horizontal = board.metrics.edge, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
        flingBehavior = appleFling(),
    ) {
        item {
            Tile(board, "Add stickers", null, { model.addStickers() }) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Icon(painterResource(R.drawable.f7_plus), contentDescription = null, tint = style.tint, modifier = Modifier.size(26.dp))
                    Text("Add", color = style.tint, fontSize = 13.sp, modifier = Modifier.padding(top = 2.dp))
                }
            }
        }
        items(stickers, key = { it.name }) { file ->
            if (chosen == file) {
                Tile(board, "Delete this sticker", null, { chosen = null; model.deleteSticker(file) }) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Icon(painterResource(R.drawable.f7_trash), contentDescription = null, tint = style.error, modifier = Modifier.size(24.dp))
                        Text("Delete", color = style.error, fontSize = 13.sp, modifier = Modifier.padding(top = 2.dp))
                    }
                }
            } else {
                Tile(board, "Sticker", { chosen = file }, { if (chosen != null) chosen = null else model.sendSticker(file) }) {
                    val image by produceState(Stickers.kept(file), file) { value = Stickers.still(file) }
                    image?.let { Image(it, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize().padding(5.dp)) }
                }
            }
        }
        if (stickers.isEmpty()) {
            item(span = { GridItemSpan(maxLineSpan) }) {
                Text("Add your own pictures and GIFs. They stay on this device until you send one.", color = style.hint, fontSize = 13.sp, lineHeight = 18.sp, modifier = Modifier.padding(horizontal = 6.dp, vertical = 4.dp))
            }
        }
    }
}

@Composable
private fun Tile(board: Board, description: String, onHold: (() -> Unit)?, onTap: () -> Unit, content: @Composable () -> Unit) {
    val style = board.style
    var pressed by remember { mutableStateOf(false) }
    Box(
        Modifier
            .aspectRatio(1f)
            .clearAndSetSemantics {
                contentDescription = description
                role = Role.Button
                onClick { onTap(); true }
                if (onHold != null) onLongClick(label = "Delete") { onHold(); true }
            }
            .background(if (pressed) style.functionPressed else if (onHold == null) style.key else Color.Transparent, RoundedCornerShape(14.dp))
            .pointerInput(description, onHold == null) {
                detectTapGestures(
                    onPress = {
                        pressed = true
                        tryAwaitRelease()
                        pressed = false
                    },
                    onLongPress = onHold?.let { hold -> { board.feedback.longPress(); hold() } },
                    onTap = {
                        board.feedback.key()
                        onTap()
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) { content() }
}
