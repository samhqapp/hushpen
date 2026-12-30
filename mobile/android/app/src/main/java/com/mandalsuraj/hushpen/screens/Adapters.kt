package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.PhoneRepository

class RepositoryHome(private val repository: PhoneRepository) : HomeData {
    override suspend fun activity() = repository.activity(sinceMs = 0)
    override suspend fun recent() = repository.history("", limit = HomeViewModel.RECENT, offset = 0)
    override suspend fun storage() = repository.storage()
}

class RepositoryStorage(private val repository: PhoneRepository) : StorageData {
    override suspend fun storage() = repository.storage()
    override suspend fun storageItems() = repository.storageItems()
    override suspend fun deleteStorage(ids: List<String>) = repository.deleteStorage(ids)
}

class RepositoryHistory(private val repository: PhoneRepository) : HistoryData {
    override suspend fun history(query: String, limit: Int, offset: Int) = repository.history(query, limit, offset)
    override suspend fun item(id: String) = repository.historyItem(id)
    override suspend fun deleteHistory(ids: List<String>) = repository.deleteHistory(ids)
    override suspend fun exportHistory(format: String) = repository.exportHistory(format)
}
