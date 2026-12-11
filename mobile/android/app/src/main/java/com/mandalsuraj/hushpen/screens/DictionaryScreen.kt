package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.SectionHeader

private const val NEW_WORD = -1L

@Composable
fun DictionaryScreen(model: DictionaryViewModel, onBack: () -> Unit) {
    val words by model.words.collectAsStateWithLifecycle()
    val notice by model.notice.collectAsStateWithLifecycle()
    var editing by rememberSaveable { mutableStateOf<Long?>(null) }

    ListScreen(
        title = "Dictionary",
        onBack = onBack,
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = { editing = NEW_WORD },
                icon = { Icon(painterResource(R.drawable.ms_keyboard), contentDescription = null) },
                text = { Text("Add word") },
            )
        },
    ) {
        Notices(listOfNotNull(notice))
        if (words.isEmpty()) {
            GroupFooter("Add names and terms Hushpen should spell your way.")
        } else {
            SectionHeader("Words")
            ListGroup {
                words.forEach { word ->
                    row { shape ->
                        GroupItem(
                            shape = shape,
                            headline = word.phrase,
                            supporting = word.heardAs?.let { "Replaces “$it”" } ?: "Spelling hint",
                            modifier = Modifier.clickable { editing = word.id },
                        )
                    }
                }
            }
        }
        GroupFooter("A word alone is a spelling hint for Whisper models. With “heard as”, Hushpen replaces that spoken text in every dictation.")
    }

    editing?.let { id ->
        val word = words.firstOrNull { it.id == id }
        if (id == NEW_WORD || word != null) WordDialog(
            phrase = word?.phrase.orEmpty(),
            heardAs = word?.heardAs.orEmpty(),
            existing = word != null,
            onSave = { phrase, heardAs ->
                model.save(word?.id, phrase, heardAs)
                editing = null
            },
            onDelete = {
                word?.let { model.delete(it.id) }
                editing = null
            },
            onDismiss = { editing = null },
        )
    }
}

@Composable
private fun WordDialog(
    phrase: String,
    heardAs: String,
    existing: Boolean,
    onSave: (String, String) -> Unit,
    onDelete: () -> Unit,
    onDismiss: () -> Unit,
) {
    var write by rememberSaveable { mutableStateOf(phrase) }
    var heard by rememberSaveable { mutableStateOf(heardAs) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (existing) "Edit word" else "Add word") },
        text = {
            Column {
                OutlinedTextField(write, { write = it }, label = { Text("Write") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Spacer(Modifier.height(12.dp))
                OutlinedTextField(heard, { heard = it }, label = { Text("Heard as (optional)") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = { TextButton(onClick = { onSave(write, heard) }, enabled = write.isNotBlank()) { Text("Save") } },
        dismissButton = {
            if (existing) TextButton(onClick = onDelete) { Text("Delete") } else TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    )
}
