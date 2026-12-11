package com.mandalsuraj.hushpen.share

import android.net.Uri
import com.mandalsuraj.hushpen.PhoneRepository

class RepositoryShare(private val repository: PhoneRepository) : ShareData {
    override val models get() = repository.models
    override val selectedModel get() = repository.selectedModel
    override suspend fun initialize() = repository.initialize()
    override suspend fun transcribeFile(uri: String, modelId: String?) = repository.transcribeFile(Uri.parse(uri), modelId)
}
