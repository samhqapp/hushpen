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
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.data.CleanupPreset
import com.mandalsuraj.hushpen.ui.GroupFooter
import com.mandalsuraj.hushpen.ui.GroupItem
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

private val NewPreset = CleanupPreset("", "", "", false)

@Composable
fun PresetsScreen(repository: PhoneRepository, onBack: () -> Unit) {
    val presets by repository.presets.collectAsStateWithLifecycle()
    val prefs by repository.dictationPrefs.collectAsStateWithLifecycle()
    val cleanup by repository.cleanupEnabled.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    var notice by remember { mutableStateOf<String?>(null) }
    var editing by remember { mutableStateOf<CleanupPreset?>(null) }
    fun run(work: suspend () -> Unit) = scope.launch {
        notice = try {
            work()
            null
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (problem: Exception) {
            problem.message ?: "The preset could not be changed."
        }
    }
    LaunchedEffect(Unit) { run { repository.initialize() } }

    ListScreen(
        title = "Presets",
        onBack = onBack,
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = { editing = NewPreset },
                icon = { Icon(painterResource(R.drawable.ms_auto_awesome), contentDescription = null) },
                text = { Text("Add preset") },
                modifier = Modifier.testTag("presets.add"),
            )
        },
    ) {
        Notices(listOfNotNull(notice))
        ListGroup {
            presets.forEach { preset ->
                row { shape ->
                    GroupItem(
                        shape = shape,
                        headline = preset.name,
                        supporting = preset.prompt.lineSequence().firstOrNull { it.isNotBlank() } ?: if (preset.builtIn) "Built in" else null,
                        leading = { RadioButton(selected = prefs.profile == preset.id, onClick = null) },
                        trailing = { TextButton(onClick = { editing = preset }) { Text("Edit") } },
                        modifier = Modifier.clickable { run { repository.selectPreset(preset.id) } }.testTag("presets.${preset.id}"),
                    )
                }
            }
        }
        GroupFooter(
            if (cleanup) "Cleanup follows the selected preset. A custom prompt needs a cleanup model that takes instructions."
            else "Turn on cleanup in Settings to use a preset.",
        )
        Spacer(Modifier.height(96.dp))
    }

    editing?.let { preset ->
        PresetDialog(
            preset = preset,
            onDismiss = { editing = null },
            onSave = { name, prompt ->
                editing = null
                run { repository.savePreset(preset.copy(name = name, prompt = prompt)) }
            },
            onDelete = {
                editing = null
                run { repository.deletePreset(preset.id) }
            },
        )
    }
}

@Composable
private fun PresetDialog(preset: CleanupPreset, onDismiss: () -> Unit, onSave: (String, String) -> Unit, onDelete: () -> Unit) {
    var name by rememberSaveable(preset.id) { mutableStateOf(preset.name) }
    var prompt by rememberSaveable(preset.id) { mutableStateOf(preset.prompt) }
    val existing = preset.id.isNotEmpty()
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (existing) "Edit preset" else "Add preset") },
        text = {
            Column {
                if (!preset.builtIn) {
                    OutlinedTextField(name, { name = it.take(40) }, label = { Text("Name") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    Spacer(Modifier.height(12.dp))
                }
                OutlinedTextField(
                    prompt,
                    { prompt = it.take(4000) },
                    label = { Text("Prompt") },
                    minLines = 4,
                    maxLines = 10,
                    modifier = Modifier.fillMaxWidth().testTag("presets.prompt"),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onSave(name, prompt) }, enabled = prompt.isNotBlank() && (preset.builtIn || name.isNotBlank())) { Text("Save") }
        },
        dismissButton = {
            when {
                preset.builtIn -> TextButton(onClick = onDelete) { Text("Reset") }
                existing -> TextButton(onClick = onDelete) { Text("Delete") }
                else -> TextButton(onClick = onDismiss) { Text("Cancel") }
            }
        },
    )
}
