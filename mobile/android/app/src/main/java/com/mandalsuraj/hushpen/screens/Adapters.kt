package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.PhoneRepository

class RepositorySummary(private val repository: PhoneRepository) : SettingsSummary {
    override val models get() = repository.models
    override val selectedModel get() = repository.selectedModel
    override val presets get() = repository.presets
    override suspend fun storageBytes() = repository.storage().total
}
