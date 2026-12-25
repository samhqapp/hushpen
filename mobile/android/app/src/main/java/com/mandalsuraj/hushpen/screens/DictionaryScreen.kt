package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.Chevron
import com.mandalsuraj.hushpen.ui.Empty
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.IosSheet
import com.mandalsuraj.hushpen.ui.LazyListScreen
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.LocalPageFrame
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.firstFocus
import com.mandalsuraj.hushpen.ui.groupRows

private const val NEW_WORD = -1L

/** Names and terms, laid out as Apple's Text Replacement page: a plus in the bar and a sheet for one word. */
@Composable
fun DictionaryScreen(model: DictionaryViewModel, onBack: (() -> Unit)?) {
    val words by model.words.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    val ignoredBy by model.ignoredBy.collectAsStateWithLifecycle()
    val alone = ignoredBy?.let { "Not used by $it. Add a Heard As text." } ?: "Helps Whisper models spell this word"
    var editing by rememberSaveable { mutableStateOf<Long?>(null) }

    LazyListScreen(
        "Dictionary", onBack, empty = if (words.isEmpty()) Empty(R.drawable.f7_book, "No Words", "Add names and terms so Hushpen spells them correctly.") else null,
        actions = { GlassButton(R.drawable.f7_plus, "Add Word") { editing = NEW_WORD } },
    ) {
        notice?.let { item(key = "notice") { Notices(listOf(it)) } }
        groupRows(words, key = { it.id }) { word ->
            ListRow(word.phrase, Modifier.clickable(role = Role.Button) { editing = word.id }, detail = word.heardAs?.let { "Replaces \"$it\"" } ?: alone) { Chevron() }
        }
        if (words.isNotEmpty()) item(key = "note") {
            GroupFooter("A word without \"Heard As\" only helps Whisper models spell it. Other models ignore it. With \"Heard As\", Hushpen replaces that text with the word in every dictation.", Modifier.padding(horizontal = LocalPageFrame.current.side))
        }
    }

    editing?.let { id ->
        // Taken once: the sheet still shows the word while it slides away after a delete.
        val word = remember(id) { words.firstOrNull { it.id == id } }
        var write by rememberSaveable(id) { mutableStateOf(word?.phrase.orEmpty()) }
        var heard by rememberSaveable(id) { mutableStateOf(word?.heardAs.orEmpty()) }
        val new = id == NEW_WORD
        IosSheet(if (new) "New Word" else "Word", { editing = null }, { model.save(id.takeUnless { new }, write, heard) }, canFinish = write.isNotBlank()) { close ->
            val first = if (new) Modifier.firstFocus() else Modifier
            ListGroup(footer = "Hushpen writes the word exactly as you type it here. \"Heard As\" is the wrong text it writes today, such as \"hush\u00A0pen\".") {
                // Every dictation spells the word as it stands here, so no capital letter comes by itself.
                field("Write", write, { write = it }, "Hushpen", keyboard = KeyboardOptions.Default, modifier = first)
                field("Heard As", heard, { heard = it }, "Optional", keyboard = KeyboardOptions.Default)
            }
            if (!new) ListGroup(lone = true) { danger("Delete Word", "Delete this word?", null, "Delete") { model.delete(id).also { close() } } }
        }
    }
}
