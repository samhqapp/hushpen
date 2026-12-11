package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.PhoneRepository

class RepositorySummary(private val repository: PhoneRepository) : SettingsSummary {
    override val models get() = repository.models
    override val selectedModel get() = repository.selectedModel
    override val presets get() = repository.presets
    override suspend fun storageBytes() = repository.storage().total
}

class RepositoryHome(private val repository: PhoneRepository) : HomeData {
    override suspend fun historyStats(sinceMs: Long) = repository.historyStats(sinceMs)
    override suspend fun storage() = repository.storage()
}

class RepositoryStorage(private val repository: PhoneRepository) : StorageData {
    override suspend fun storage() = repository.storage()
    override suspend fun storageItems() = repository.storageItems()
    override suspend fun deleteStorage(ids: List<String>) = repository.deleteStorage(ids)
}

class RepositoryHistory(private val repository: PhoneRepository) : HistoryData {
    override suspend fun history(query: String, limit: Int, offset: Int) = repository.history(query, limit, offset)
    override suspend fun deleteHistory(ids: List<String>) = repository.deleteHistory(ids)
    override suspend fun clearHistory() = repository.clearHistory()
    override suspend fun exportHistory(format: String) = repository.exportHistory(format)
}
