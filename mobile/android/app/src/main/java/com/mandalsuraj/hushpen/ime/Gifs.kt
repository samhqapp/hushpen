package com.mandalsuraj.hushpen.ime

import android.animation.ValueAnimator
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Drawable
import android.os.SystemClock
import android.util.LruCache
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.staggeredgrid.LazyStaggeredGridState
import androidx.compose.foundation.lazy.staggeredgrid.LazyVerticalStaggeredGrid
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridCells
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridItemSpan
import androidx.compose.foundation.lazy.staggeredgrid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.mandalsuraj.hushpen.BuildConfig
import com.mandalsuraj.hushpen.core.Gif
import com.mandalsuraj.hushpen.core.GifException
import com.mandalsuraj.hushpen.core.GifSearch
import com.mandalsuraj.hushpen.core.GifSearchInterface
import com.mandalsuraj.hushpen.core.MobileException
import com.mandalsuraj.hushpen.ui.IosSpinner
import com.mandalsuraj.hushpen.ui.appleFling
import com.mandalsuraj.hushpen.ui.edgeFade
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.util.Base64
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.roundToInt

internal const val GIF_NOTICE = "Shows GIFs from KLIPY. KLIPY gets your search words, your network address and which GIFs you look at, and may use them for ads. Nothing is sent while this is off."

/** Opens the GIF search. Null in a build without a KLIPY key: the keyboard then shows nothing of it. */
internal object GifSource {
    @Volatile var open: (() -> GifSearchInterface)? = BuildConfig.KLIPY_KEY.ifEmpty { null }?.let { key -> { GifSearch(key) } }
}

/** One result. [blur] fills its tile until the GIF is here. */
@Immutable
internal class GifTile(val gif: Gif, val blur: Drawable?) {
    val shape = gif.width.toFloat() / gif.height.toFloat()

    /** The list cuts a very tall or very wide GIF, so its neighbors stay in view. It is sent whole. */
    val ratio = shape.coerceIn(.8f, 2.2f)
}

@Immutable
internal data class GifList(
    val words: String = "",
    /** While [page] is 0 these are still the results of the search before. */
    val tiles: List<GifTile> = emptyList(),
    val page: Int = 0,
    val more: Boolean = false,
    val loading: Boolean = false,
    val problem: String? = null,
)

/**
 * The GIF search while the keyboard is open. KLIPY does not allow keeping its pictures, so they stay in memory and go
 * with the keyboard. Only a GIF that is sent becomes a file, because the other app reads it from there.
 */
internal class Gifs(
    private val scope: CoroutineScope,
    private val folder: File,
    private val open: () -> GifSearchInterface,
    /** False while the keyboard is closed or the search is off. The page's timers still run then, and must ask nothing. */
    private val allowed: () -> Boolean,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val now: () -> Long = SystemClock::elapsedRealtime,
) {
    private val mutableList = MutableStateFlow(GifList())
    val list = mutableList.asStateFlow()
    private val mutableOpenings = MutableStateFlow(0)

    /** Counts how often the keyboard opened. A GIF page that was up before then has nothing left and asks again. */
    val openings = mutableOpenings.asStateFlow()

    /** A preview that nobody waits for anymore leaves this line before it is loaded. */
    private val previews = io.limitedParallelism(LOADS)

    /** A picture that is here does not wait for those that still load. */
    private val pictures = io.limitedParallelism(2)
    private var visit = Visit()
    private var search: Job? = null

    /** Until when KLIPY wants no searches, and until when no previews. They come from different servers. */
    @Volatile private var free = 0L
    @Volatile private var rest = 0L

    init {
        scope.launch(io) { folder.deleteRecursively() }
    }

    /** What belongs to one opening of the keyboard. */
    private inner class Visit {
        private val source = lazy(open)
        @Volatile private var over = false
        val answers = object : LinkedHashMap<String, GifList>(16, .75f, true) {
            override fun removeEldestEntry(eldest: Map.Entry<String, GifList>) = size > ANSWERS
        }
        val movies = object : LruCache<String, Drawable>(MOVIES) {
            override fun sizeOf(key: String, value: Drawable) = value.intrinsicWidth * value.intrinsicHeight * 4 * FRAMES
        }
        private val turns = ConcurrentHashMap<String, Mutex>()
        private val files = LinkedHashMap<String, ByteArray>(16, .75f, true)
        private var loading = 0
        private var since = 0L
        private var busy = 0L
        private var got = 0L

        /** Everything that is asked goes through here, so nothing more is asked after [end]. */
        fun klipy(): GifSearchInterface = if (over) throw CancellationException("The GIF search has ended.") else source.value

        fun end() {
            over = true
            if (source.isInitialized()) scope.launch(io) { (source.value as? AutoCloseable)?.close() }
        }

        @Synchronized fun kept(url: String): ByteArray? = files[url]

        /** A preview is loaded once, also when a tile and the look ahead ask for it at the same time. */
        suspend fun preview(url: String): ByteArray = turns.getOrPut(url, ::Mutex).withLock {
            kept(url) ?: load { it.preview(url) }.also { bytes ->
                synchronized(this) {
                    files[url] = bytes
                    while (files.size > 1 && files.values.sumOf { it.size } > KEPT) files.remove(files.keys.first())
                }
            }
        }

        /** The GIF to send. It is needed once, so it takes no room from the previews. */
        fun file(url: String): ByteArray = kept(url) ?: load { it.file(url) }

        private fun load(from: (GifSearchInterface) -> ByteArray): ByteArray {
            val klipy = klipy()
            synchronized(this) { if (loading++ == 0) since = now() }
            return try {
                from(klipy).also { synchronized(this) { got += it.size } }
            } finally {
                synchronized(this) { if (--loading == 0) busy += now() - since }
            }
        }

        /** Whether this much loads within [PATIENCE], going by the speed of what was loaded so far. */
        @Synchronized fun quick(size: Long) = got > 0 && size * (busy + if (loading > 0) now() - since else 0) <= got * PATIENCE
    }

    /** Shows what KLIPY has for [words], or what is popular now. The old results stay for a moment, so a fast answer does not flash. */
    fun show(words: String) {
        val shown = list.value
        if (!allowed() || words == shown.words && shown.problem == null && (shown.loading || shown.page > 0)) return
        search?.cancel()
        visit.answers[words]?.let {
            mutableList.value = it
            return
        }
        mutableList.value = shown.copy(words = words, page = 0, loading = true, problem = null)
        search = scope.launch {
            val slow = launch {
                delay(HOLD)
                mutableList.value = GifList(words, loading = true)
            }
            load(words, 1, emptyList())
            slow.cancel()
        }
    }

    /** The same while the person types. What is here already shows at once, a new search waits for the end of the word. */
    suspend fun typed(query: String) {
        val words = query.trim()
        if (words !in visit.answers) delay(TYPING)
        show(words)
    }

    /** Tries again after a problem. */
    fun again() {
        val shown = list.value
        if (shown.tiles.isEmpty()) return show(shown.words)
        mutableList.value = shown.copy(problem = null)
        more()
    }

    /** Gets the next ones ready while [last] is the last one in view. */
    suspend fun ahead(last: Int) = coroutineScope {
        val shown = list.value
        if (shown.page == 0) return@coroutineScope
        if (last >= shown.tiles.size - NEAR_END) more()
        shown.tiles.drop(last + 1).take(AHEAD).forEach { launch { preview(it.gif) } }
    }

    /** The moving picture of a tile that was in view before, so it does not start with the blurred one again. */
    fun seen(gif: Gif): Drawable? = visit.movies.get(gif.id)

    /** The moving picture of a tile. Null when it did not load, and the tile keeps its blurred one. */
    suspend fun movie(gif: Gif): Drawable? {
        val here = visit
        return preview(gif)?.let { withContext(pictures) { picture(it) } }?.also { here.movies.put(gif.id, it) }
    }

    /** The GIF as a file for the other app: the sharp one when it is here soon, else the small one. It is deleted after [HANDOVER]. */
    suspend fun file(gif: Gif): File {
        val here = visit
        val file = File(folder, "gif-${UUID.randomUUID().toString().replace("-", "")}.gif")
        scope.launch {
            delay(HANDOVER)
            withContext(io) { file.delete() }
        }
        return withContext(io) {
            val sharp = gif.sharp?.takeIf { it.bytes > 0u && here.quick(it.bytes.toLong()) }
            val bytes = here.file(checkNotNull(sharp ?: gif.small ?: gif.sharp).url)
            folder.mkdirs()
            file.apply { writeBytes(bytes) }
        }
    }

    /** The keyboard is open, so [allowed] can say yes again. */
    fun opened() {
        mutableOpenings.value++
    }

    /** Forgets everything when the keyboard closes or the search is turned off. */
    fun clear() {
        search?.cancel()
        mutableList.value = GifList()
        visit.end()
        visit = Visit()
    }

    private fun more() {
        val shown = list.value
        if (!allowed() || !shown.more || shown.loading || shown.problem != null) return
        mutableList.value = shown.copy(loading = true)
        search = scope.launch { load(shown.words, shown.page + 1, shown.tiles) }
    }

    private suspend fun load(words: String, page: Int, before: List<GifTile>) {
        val here = visit
        mutableList.value = try {
            val (next, more) = withContext(io) {
                val wait = free - now()
                if (wait > 0) throw GifException.Busy(((wait + 999) / 1000).toUInt())
                val answer = try {
                    here.klipy().page(words, page.toUInt())
                } catch (error: GifException.Busy) {
                    // Only KLIPY sets the time. A tap on Try Again before it is over must not make it longer.
                    free = until(error)
                    throw error
                }
                answer.gifs.map { GifTile(it, blur(it.blur)) } to answer.more
            }
            GifList(words, (before + next).distinctBy { it.gif.id }, page, more && page < PAGES).also { here.answers[words] = it }
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            GifList(words, before, page - 1, more = before.isNotEmpty(), problem = problem(error))
        }
    }

    private suspend fun preview(gif: Gif): ByteArray? {
        val file = gif.preview ?: gif.small ?: return null
        val here = visit
        here.kept(file.url)?.let { return it }
        if (!allowed()) return null
        return withContext(previews) {
            if (now() < rest) return@withContext null
            try {
                here.preview(file.url)
            } catch (error: CancellationException) {
                throw error
            } catch (error: GifException.Busy) {
                rest = until(error)
                null
            } catch (_: Exception) {
                null
            }
        }
    }

    private fun until(error: GifException.Busy) = now() + error.seconds.toLong() * 1000

    private fun problem(error: Exception): String = when (error) {
        is GifException.Unreachable -> "KLIPY did not answer. Check your connection."
        is GifException.Busy -> error.seconds.toInt().let {
            "Too many searches. Try again in ${if (it == 1) "1 second" else if (it < 90) "$it seconds" else "${(it + 59) / 60} minutes"}."
        }
        is GifException.Refused, is MobileException -> "GIF search is not available right now."
        else -> "The GIFs did not load."
    }

    companion object {
        private const val LOADS = 6
        private const val ANSWERS = 8
        private const val KEPT = 6 * 1024 * 1024
        private const val HOLD = 400L
        private const val NEAR_END = 8
        private const val AHEAD = 6
        private const val PAGES = 5
        private const val PATIENCE = 1000L
        const val HANDOVER = 10 * 60_000L

        /** A moving picture holds up to this many of its frames in memory, at 4 bytes a point. */
        private const val FRAMES = 3

        /** Enough for some screens of GIFs to scroll back to: KLIPY's previews are 220 points wide. */
        private const val MOVIES = 16 * 1024 * 1024
        private const val LARGEST = 512L * 512

        /** Android checks and draws the picture itself. A small file can still hold a huge one, so its size is read first. */
        private fun picture(bytes: ByteArray): Drawable? = try {
            ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { _, info, _ ->
                if (info.size.width.toLong() * info.size.height > LARGEST) throw IOException("The picture is too large.")
            }
        } catch (_: IOException) {
            null
        }

        private fun blur(text: String?): Drawable? = try {
            text?.let { picture(Base64.getDecoder().decode(it)) }
        } catch (_: IllegalArgumentException) {
            null
        }
    }
}

/** The GIF page of the emoji keyboard: what is popular now, or what was found for [words]. */
@Composable
internal fun GifGrid(board: Board, model: KeyboardViewModel, words: String, modifier: Modifier) {
    val prefs by model.prefs.collectAsState()
    if (!prefs.gifs) {
        Box(modifier.fillMaxWidth().padding(horizontal = board.metrics.edge, vertical = Gap)) {
            Group(board) { SwitchRow(board, "GIF Search", false, GIF_NOTICE) { model.update { it.copy(gifs = true) } } }
        }
        return
    }
    val list by model.gifs.list.collectAsState()
    val opening by model.gifs.openings.collectAsState()
    LaunchedEffect(words, opening) { model.gifs.show(words) }
    val note = note(list)
    if (list.tiles.isEmpty() && note != null) {
        Box(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { GifNote(board, note, list.problem != null, model.gifs::again) }
        return
    }
    // A new search starts at its first GIF, the next page of the same search stays where it is.
    val scroll = remember(list.tiles.firstOrNull()) { LazyStaggeredGridState() }
    LookAhead(model.gifs, scroll) { scroll.layoutInfo.visibleItemsInfo.lastOrNull()?.index }
    LazyVerticalStaggeredGrid(
        StaggeredGridCells.Adaptive(if (board.metrics.pad == null) 112.dp else 150.dp),
        modifier.fillMaxWidth().edgeFade(scroll).shimmer(list.tiles.isEmpty(), board.style.key.copy(alpha = .7f)).saysLoading(list.tiles.isEmpty()),
        state = scroll,
        contentPadding = PaddingValues(horizontal = board.metrics.edge, vertical = Gap),
        verticalItemSpacing = Gap,
        horizontalArrangement = Arrangement.spacedBy(Gap),
        flingBehavior = appleFling(),
    ) {
        if (list.tiles.isEmpty()) items(24) { Empty(board, Modifier.fillMaxWidth().aspectRatio(EmptyShapes[it % EmptyShapes.size])) }
        items(list.tiles, key = { it.gif.id }) { GifCell(board, model.gifs, model.sending, model::sendGif, it, Modifier.fillMaxWidth().aspectRatio(it.ratio)) }
        if (list.page > 0 && list.loading) items(6) { Empty(board, Modifier.fillMaxWidth().aspectRatio(1.3f)) }
        if (note != null) item(span = StaggeredGridItemSpan.FullLine) { GifNote(board, note, true, model.gifs::again) }
    }
}

/** The same in one row over the letters, while the search is typed. */
@Composable
internal fun GifStrip(board: Board, gifs: Gifs, sending: StateFlow<String?>, onSend: (Gif) -> Unit, query: String, height: Dp) {
    val list by gifs.list.collectAsState()
    val opening by gifs.openings.collectAsState()
    LaunchedEffect(query, opening) { gifs.typed(query) }
    val note = note(list)
    val low = height < NoteHeight
    Box(Modifier.fillMaxWidth().height(height), contentAlignment = Alignment.Center) {
        if (list.tiles.isEmpty() && note != null) return@Box GifNote(board, note, list.problem != null, gifs::again, low)
        val scroll = remember(list.tiles.firstOrNull()) { LazyListState() }
        LookAhead(gifs, scroll) { scroll.layoutInfo.visibleItemsInfo.lastOrNull()?.index }
        LazyRow(
            Modifier.fillMaxSize().edgeFade(scroll, vertical = false).shimmer(list.tiles.isEmpty(), board.style.key.copy(alpha = .7f)).saysLoading(list.tiles.isEmpty()),
            state = scroll,
            contentPadding = PaddingValues(horizontal = board.metrics.edge, vertical = Gap),
            horizontalArrangement = Arrangement.spacedBy(Gap),
            flingBehavior = appleFling(),
        ) {
            val shape = { ratio: Float -> Modifier.fillMaxHeight().aspectRatio(ratio, matchHeightConstraintsFirst = true) }
            if (list.tiles.isEmpty()) items(16) { Empty(board, shape(EmptyShapes[it % EmptyShapes.size])) }
            items(list.tiles, key = { it.gif.id }) { GifCell(board, gifs, sending, onSend, it, shape(it.ratio)) }
            if (list.page > 0 && list.loading) items(3) { Empty(board, shape(1.3f)) }
            if (note != null) item {
                Box(Modifier.fillMaxHeight().then(if (low) Modifier.widthIn(max = 480.dp) else Modifier), contentAlignment = Alignment.Center) {
                    GifNote(board, note, true, gifs::again, low)
                }
            }
        }
    }
}

private const val TYPING = 200L

/** Room for two lines and the button under them. */
private val NoteHeight = 76.dp
private val Gap = 6.dp
private val TileShape = RoundedCornerShape(10.dp)
private val EmptyShapes = listOf(1f, 1.5f, .8f, 1.2f, .9f, 1.7f, 1f, .8f, 1.3f)

/** What stands in the place of the GIFs, or after the last one. */
private fun note(list: GifList) = list.problem ?: if (list.tiles.isEmpty() && list.page > 0) "No GIFs Found" else null

/** The empty tiles say nothing, so a screen reader hears that the GIFs load. */
private fun Modifier.saysLoading(on: Boolean) = if (on) semantics {
    contentDescription = "Loading GIFs"
    liveRegion = LiveRegionMode.Polite
} else this

@Composable
private fun LookAhead(gifs: Gifs, scroll: Any, last: () -> Int?) {
    LaunchedEffect(scroll) { snapshotFlow { last() ?: -1 }.collectLatest { gifs.ahead(it) } }
}

@Composable
private fun Empty(board: Board, modifier: Modifier) = Spacer(modifier.background(board.style.waitingTile, TileShape))

/** Quieter than a key, because there is nothing to press yet. */
private val KeyboardStyle.waitingTile get() = label.copy(alpha = .08f)

/** With [low] the button stands beside the text: the row of a phone held sideways has no room under it. */
@Composable
private fun GifNote(board: Board, text: String, retry: Boolean, again: () -> Unit, low: Boolean = false) {
    // A screen reader says a problem, and that nothing was found, when it shows.
    val words = @Composable { modifier: Modifier ->
        Text(
            text, modifier.semantics { liveRegion = LiveRegionMode.Polite },
            color = board.style.hint, fontSize = 14.sp, lineHeight = 18.sp, textAlign = TextAlign.Center,
        )
    }
    if (low) {
        Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            words(Modifier.weight(1f, fill = false))
            if (retry) TryAgain(board, again, Modifier.fillMaxHeight().wrapContentHeight().padding(horizontal = 20.dp))
        }
    } else {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            words(Modifier)
            if (retry) TryAgain(board, again, Modifier.padding(horizontal = 20.dp, vertical = 10.dp))
        }
    }
}

/** [room] is the touch area around the words. */
@Composable
private fun TryAgain(board: Board, again: () -> Unit, room: Modifier) = Text(
    "Try Again", color = board.style.tint, fontSize = 16.sp, lineHeight = 20.sp, maxLines = 1, softWrap = false,
    modifier = Modifier
        .actionSemantics("Try Again", true, again)
        .clickable(remember { MutableInteractionSource() }, indication = null) {
            board.feedback.key()
            again()
        }
        .then(room),
)

@Composable
private fun GifCell(board: Board, gifs: Gifs, sending: StateFlow<String?>, onSend: (Gif) -> Unit, tile: GifTile, modifier: Modifier) {
    val loading by sending.collectAsState()
    val touch = remember { MutableInteractionSource() }
    val pressed by touch.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) .95f else 1f, label = "press")
    val send = {
        board.feedback.key()
        onSend(tile.gif)
    }
    Box(
        modifier
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
            .clip(TileShape)
            .background(board.style.waitingTile)
            .clearAndSetSemantics {
                contentDescription = tile.gif.title.ifBlank { "GIF" }
                role = Role.Button
                if (loading == tile.gif.id) stateDescription = "Loading"
                onClick { send(); true }
            }
            .clickable(touch, indication = null, onClick = send),
        contentAlignment = Alignment.Center,
    ) {
        Movie(gifs, tile)
        if (loading == tile.gif.id) Sending()
    }
}

/** The blurred picture first, then the GIF over it. Android's render thread moves it, so typing and scrolling do not wait for it. */
@Composable
private fun Movie(gifs: Gifs, tile: GifTile) {
    val seen = remember(tile) { gifs.seen(tile.gif) }
    val movie by produceState(seen, tile) { value = seen ?: gifs.movie(tile.gif) }
    val appear by animateFloatAsState(if (movie == null) 0f else 1f, tween(150), label = "gif")
    DisposableEffect(movie) {
        val film = movie as? AnimatedImageDrawable
        // Off with "Remove animations" and in battery saver: then the first picture stands still.
        if (ValueAnimator.areAnimatorsEnabled()) film?.start()
        onDispose { film?.stop() }
    }
    Spacer(
        Modifier.fillMaxSize().drawBehind {
            if (appear < 1f) tile.blur?.let { cover(it, tile.shape, 1f) }
            movie?.let { cover(it, tile.shape, appear) }
        },
    )
}

/** Fills the tile and cuts what is over at both sides. Android 10 and 11 draw a moving picture only in its own size, so the canvas is scaled. */
private fun DrawScope.cover(picture: Drawable, shape: Float, alpha: Float) {
    val width = maxOf(size.width, size.height * shape)
    val height = maxOf(size.height, size.width / shape)
    picture.alpha = (alpha * 255).roundToInt()
    picture.setBounds(0, 0, picture.intrinsicWidth, picture.intrinsicHeight)
    withTransform({
        translate((size.width - width) / 2, (size.height - height) / 2)
        scale(width / picture.intrinsicWidth, height / picture.intrinsicHeight, Offset.Zero)
    }) {
        drawIntoCanvas { picture.draw(it.nativeCanvas) }
    }
}

/** Over a GIF that needs a moment to load before it can be sent. */
@Composable
private fun Sending() {
    val shown = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        delay(150)
        shown.animateTo(1f, tween(120))
    }
    Box(Modifier.fillMaxSize().graphicsLayer { alpha = shown.value }.background(Color.Black.copy(alpha = .4f)), contentAlignment = Alignment.Center) {
        IosSpinner(Color.White, Modifier.size(24.dp))
    }
}
