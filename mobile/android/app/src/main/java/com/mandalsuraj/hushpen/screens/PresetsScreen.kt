package com.mandalsuraj.hushpen.screens

import androidx.compose.foundation.clickable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mandalsuraj.hushpen.PhoneRepository
import com.mandalsuraj.hushpen.R
import com.mandalsuraj.hushpen.data.CleanupPreset
import com.mandalsuraj.hushpen.data.PresetStore
import com.mandalsuraj.hushpen.ui.GlassButton
import com.mandalsuraj.hushpen.ui.GlyphButton
import com.mandalsuraj.hushpen.ui.GroupScope
import com.mandalsuraj.hushpen.ui.IosSheet
import com.mandalsuraj.hushpen.ui.ListGroup
import com.mandalsuraj.hushpen.ui.ListRow
import com.mandalsuraj.hushpen.ui.ListScreen
import com.mandalsuraj.hushpen.ui.Notices
import com.mandalsuraj.hushpen.ui.PastIcon
import com.mandalsuraj.hushpen.ui.firstFocus

private val NewPreset = CleanupPreset("", "", "", false)

/** One preset is chosen, as in Apple's Wi-Fi list: a check at the left, and the round i opens its prompt. */
@Composable
fun PresetsScreen(repository: PhoneRepository, onBack: (() -> Unit)?) {
    val presets by repository.presets.collectAsStateWithLifecycle()
    val prefs by repository.dictationPrefs.collectAsStateWithLifecycle()
    val cleanup by repository.cleanupEnabled.collectAsStateWithLifecycle()
    val work = rememberWork("The preset could not be changed.")
    var editing by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { work.run { repository.initialize() } }

    fun GroupScope.choices(list: List<CleanupPreset>) = list.forEach { preset ->
        row(preset.name, line = PastIcon) {
            val chosen = prefs.profile == preset.id
            ListRow(
                preset.name,
                Modifier.clickable(role = Role.RadioButton) { work.run { repository.selectPreset(preset.id) } }.semantics { selected = chosen }.testTag("presets.${preset.id}"),
                icon = R.drawable.f7_checkmark_bold, showIcon = chosen, iconSize = 19.dp,
            ) { GlyphButton(R.drawable.f7_info_circle, "Edit ${preset.name}", size = 24) { editing = preset.id } }
        }
    }

    // Decided once, so the switch stays while it is used and the list does not move.
    val offersCleanup = rememberSaveable { !cleanup }

    ListScreen("Cleanup Preset", onBack, actions = { GlassButton(R.drawable.f7_plus, "New Preset", Modifier.testTag("presets.add")) { editing = NewPreset.id } }) {
        Notices(listOfNotNull(work.notice))
        if (offersCleanup) ListGroup { toggle("AI Cleanup", cleanup, "Presets work when this is on") { on -> work.run { repository.setCleanup(on) } } }
        val (ready, own) = presets.partition { it.builtIn }
        val note = "AI Cleanup follows the chosen preset. A preset of your own needs a cleanup model that takes instructions."
        ListGroup(footer = note.takeIf { own.isEmpty() }) { choices(ready) }
        if (own.isNotEmpty()) ListGroup("Your Presets", note) { choices(own) }
    }

    editing?.let { id ->
        val preset = remember(id) { presets.firstOrNull { it.id == id } ?: NewPreset }
        var name by rememberSaveable(id) { mutableStateOf(preset.name) }
        var prompt by rememberSaveable(id) { mutableStateOf(preset.prompt) }
        val new = id == NewPreset.id
        IosSheet(
            if (new) "New Preset" else preset.name, { editing = null },
            onDone = { work.run { repository.savePreset(CleanupPreset(id, name, prompt, preset.builtIn)) } },
            canFinish = prompt.isNotBlank() && name.isNotBlank(),
        ) { close ->
            val first = if (new) Modifier.firstFocus() else Modifier
            if (!preset.builtIn) ListGroup { field("Name", name, { name = it.take(PresetStore.NameLimit) }, "Short replies", modifier = first) }
            ListGroup("Prompt", "Tells the cleanup model how your text should read.") {
                field("Prompt", prompt, { prompt = it.take(PresetStore.PromptLimit) }, "Write short, friendly sentences.", lines = 6, showLabel = false, modifier = Modifier.testTag("presets.prompt"))
            }
            val remove = { work.run { repository.deletePreset(id) }.also { close() } }
            if (preset.builtIn) ListGroup(lone = true) { danger("Reset Prompt", "Reset this prompt?", "Your changes to it are lost.", "Reset", onConfirm = remove) }
            else if (!new) ListGroup(lone = true) { danger("Delete Preset", "Delete this preset?", null, "Delete", onConfirm = remove) }
        }
    }
}
