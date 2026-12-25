package com.mandalsuraj.hushpen.data

import android.content.SharedPreferences
import java.util.UUID

data class PresetPlan(val profile: String, val prompt: String)

class PresetStore(
    private val preferences: SharedPreferences,
    private val builtIns: List<CleanupPreset>,
    private val valid: (String) -> Boolean,
) {
    fun list(): List<CleanupPreset> = builtIns.map { it.copy(prompt = edit(it.id) ?: it.prompt) } + ids().mapNotNull(::custom)

    fun plan(id: String): PresetPlan {
        if (builtIns.any { it.id == id }) return PresetPlan(id, edit(id).orEmpty())
        return PresetPlan(Fallback, custom(id)?.prompt?.takeIf(valid).orEmpty())
    }

    fun save(preset: CleanupPreset): CleanupPreset {
        val prompt = preset.prompt.trim()
        require(valid(prompt)) { "Write a prompt of at most $PromptLimit characters." }
        val builtIn = builtIns.firstOrNull { it.id == preset.id }
        if (builtIn != null) {
            val editor = preferences.edit()
            if (prompt == builtIn.prompt) editor.remove(editKey(builtIn.id)) else editor.putString(editKey(builtIn.id), prompt)
            check(editor.commit()) { "Could not save the preset." }
            return builtIn.copy(prompt = prompt)
        }
        val name = preset.name.trim().take(NameLimit)
        require(name.isNotEmpty()) { "Name the preset." }
        val ids = ids()
        val id = preset.id.takeIf { it in ids } ?: "$CustomPrefix${UUID.randomUUID()}"
        check(preferences.edit()
            .putString(IdsKey, (ids + id).distinct().joinToString(","))
            .putString("presets.$id.name", name)
            .putString("presets.$id.prompt", prompt)
            .commit()) { "Could not save the preset." }
        return CleanupPreset(id, name, prompt, false)
    }

    fun delete(id: String) {
        val editor = preferences.edit()
        if (builtIns.any { it.id == id }) {
            editor.remove(editKey(id))
        } else {
            editor.putString(IdsKey, (ids() - id).joinToString(",")).remove("presets.$id.name").remove("presets.$id.prompt")
        }
        check(editor.commit()) { "Could not delete the preset." }
    }

    private fun ids() = preferences.getString(IdsKey, "").orEmpty().split(',').filter { it.startsWith(CustomPrefix) }

    private fun edit(id: String) = preferences.getString(editKey(id), null)?.takeIf(valid)

    private fun custom(id: String): CleanupPreset? {
        val name = preferences.getString("presets.$id.name", null) ?: return null
        val prompt = preferences.getString("presets.$id.prompt", null) ?: return null
        return CleanupPreset(id, name, prompt, false)
    }

    private fun editKey(id: String) = "cleanup.profileEdits.$id.prompt"

    companion object {
        const val Fallback = "general"
        const val NameLimit = 40
        /** `PROMPT_MAX_CHARS` of the phone core, which has the last word through [valid]. */
        const val PromptLimit = 32_768
        private const val CustomPrefix = "custom-"
        private const val IdsKey = "presets.ids"
    }
}
