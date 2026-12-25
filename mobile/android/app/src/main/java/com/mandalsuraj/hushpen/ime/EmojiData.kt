package com.mandalsuraj.hushpen.ime

import android.content.Context
import android.graphics.Paint
import androidx.compose.runtime.Immutable
import com.mandalsuraj.hushpen.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** [toned] is the same emoji with ~ where a skin tone goes, or empty when it has none. */
@Immutable
internal class Emoji(val text: String, private val toned: String = "", val name: String = text, words: String = "") {
    /** The plain emoji first, then Unicode's five skin tones from light to dark. */
    val variants: List<String> get() = if (toned.isEmpty()) emptyList() else listOf(text) + Tones.map { toned.replace("~", it) }

    /** Drawn with letters and signs, so it is wider than an emoji. */
    val face = text in FaceSet
    private val named = " " + name.lowercase()
    private val known = "$named $words "

    /** How well this emoji fits, 0 for best, or null when a word fits nothing. Every word may be cut short. */
    fun rank(query: String, parts: List<String>): Int? = when {
        parts.any { " $it" !in known } -> null
        named.startsWith(" $query") -> 0
        parts.all { " $it" in named } -> 1
        parts.all { " $it " in known } -> 2
        else -> 3
    }

    companion object {
        val Tones = listOf("🏻", "🏼", "🏽", "🏾", "🏿")
    }
}

@Immutable
internal class EmojiSection(val title: String, val icon: Int, val items: List<Emoji>)

internal object EmojiData {
    private const val FOUND = 48
    private val Icons = mapOf(
        "Smileys & People" to R.drawable.ms_mood,
        "Animals & Nature" to R.drawable.ms_cruelty_free,
        "Food & Drink" to R.drawable.ms_fastfood,
        "Activity" to R.drawable.ms_sports_soccer,
        "Travel & Places" to R.drawable.ms_emoji_transportation,
        "Objects" to R.drawable.ms_emoji_objects,
        "Symbols" to R.drawable.ms_emoji_symbols,
        "Flags" to R.drawable.ms_flag,
    )

    /** Empty until [load] is done. */
    @Volatile var loaded: List<EmojiSection> = emptyList()
        private set

    /** Every emoji this phone's font can draw. Read once, then kept while the keyboard runs. */
    suspend fun load(context: Context): List<EmojiSection> = loaded.ifEmpty {
        withContext(Dispatchers.Default) {
            val paint = Paint()
            context.assets.open("emoji.txt").bufferedReader().useLines { parse(it, paint::hasGlyph) }
        }.also { loaded = it }
    }

    /** The file is made by mobile/android/emoji.py, which also explains its lines. */
    fun parse(lines: Sequence<String>, shown: (String) -> Boolean): List<EmojiSection> {
        val sections = mutableListOf<Pair<String, MutableList<Emoji>>>()
        for (line in lines) {
            if (line.startsWith("# ")) {
                sections += line.drop(2) to mutableListOf()
                continue
            }
            val cells = line.split('\t')
            if (cells.size != 3 || !shown(cells[0])) continue
            sections.last().second += Emoji(cells[0], cells[1], cells[2].substringBefore('|'), cells[2].substringAfter('|'))
        }
        return sections.map { (title, items) -> EmojiSection(title, Icons.getValue(title), items) }
    }

    fun search(sections: List<EmojiSection>, query: String): List<Emoji> {
        val clean = query.lowercase().trim()
        val parts = clean.split(' ').filter { it.isNotEmpty() }
        if (parts.isEmpty()) return emptyList()
        return sections.flatMap { section -> section.items.mapNotNull { emoji -> emoji.rank(clean, parts)?.let { it to emoji } } }
            .sortedBy { it.first }.take(FOUND).map { it.second }
    }
}

internal val TextFaces: List<String> =
    """
    :) :D ;) :( :P :O <3 xD ^_^ ^^ -_- o_O T_T >_< :3 (^_^) (^o^)/ (>_<) (T_T) (^_^;) (*^▽^*) (✿◠‿◠)
    ʕ•ᴥ•ʔ (•‿•) (◕‿◕) (¬‿¬) (ಠ_ಠ) (╯°□°)╯︵┻━┻ ┬─┬ノ(º_ºノ) ¯\_(ツ)_/¯ (づ｡◕‿‿◕｡)づ (っ˘ω˘ς) (≧▽≦) (｡•̀ᴗ-)✧
    (ง'̀-'́)ง (•_•) (⌐■_■) (˘▽˘)っ♨ (ᵔᴥᵔ) (￣▽￣)ノ ♪(´▽｀) ヽ(•‿•)ノ (ﾉ◕ヮ◕)ﾉ*:･ﾟ✧ (˘･_･˘) (；一_一) (◞‸◟)
    """.trim().split(Regex("\\s+"))

private val FaceSet = TextFaces.toSet()

internal object RecentEmoji {
    const val LIMIT = 32

    fun add(recent: List<String>, emoji: String): List<String> =
        if (emoji.isBlank()) recent else (listOf(emoji) + (recent - emoji)).take(LIMIT)

    fun encode(recent: List<String>): String = JSONArray(recent).toString()

    fun decode(text: String?): List<String> {
        val saved = try {
            JSONArray(text ?: return emptyList())
        } catch (error: JSONException) {
            return emptyList()
        }
        return (0 until saved.length()).mapNotNull { saved.opt(it) as? String }.filter { it.isNotBlank() }.distinct().take(LIMIT)
    }

    /** The skin tone picked last for each emoji, by its plain form. */
    fun decodeTones(text: String?): Map<String, String> {
        val saved = try {
            JSONObject(text ?: return emptyMap())
        } catch (error: JSONException) {
            return emptyMap()
        }
        return saved.keys().asSequence().associateWith { saved.optString(it) }.filterValues { it.isNotBlank() }
    }
}
