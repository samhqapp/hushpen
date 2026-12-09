//! The free models of online cleanup, kept in `cache/online-models.json` and fetched at most
//! once a day, with the last time each model took for a cleanup.

use hushpen_core::online::{Cache, free_models};
use hushpen_store::data_dir::DataDir;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn path(data: &DataDir) -> PathBuf {
    data.root().join("cache").join("online-models.json")
}

pub fn read(path: &Path) -> Cache {
    std::fs::read_to_string(path)
        .map(|text| Cache::parse(&text))
        .unwrap_or_default()
}

fn write(path: &Path, cache: &Cache) {
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .map_err(|error| error.to_string())
        .and_then(|()| serde_json::to_vec(cache).map_err(|error| error.to_string()))
        .and_then(|bytes| {
            hushpen_store::atomic::write(path, &bytes).map_err(|error| error.to_string())
        });
    if let Err(error) = written {
        log::warn!("the online model list could not be saved: {error}");
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// Takes a fetched `GET /models` body into the cache. A body that is no list keeps the old one.
pub fn store(path: &Path, body: &str, now: u64) -> Result<Cache, String> {
    let models = free_models(body).ok_or("The service did not send a model list.")?;
    let mut cache = read(path);
    cache.models = models;
    cache.fetched_at = now;
    write(path, &cache);
    Ok(cache)
}

/// Remembers how long the last cleanup on `model` took.
pub fn note_speed(path: &Path, model: &str, ms: u32) {
    let mut cache = read(path);
    cache.speeds.insert(model.to_owned(), ms);
    write(path, &cache);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fetch_replaces_the_list_and_keeps_the_speeds() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cache").join("online-models.json");
        note_speed(&file, "a:free", 900);
        let body = r#"{"data":[{"id":"a:free","name":"A"},{"id":"b","pricing":{"prompt":"1","completion":"1"}}]}"#;
        let cache = store(&file, body, 42).unwrap();
        assert_eq!(cache.fetched_at, 42);
        assert_eq!(cache.models.len(), 1);
        assert_eq!(read(&file), cache);
        assert_eq!(read(&file).speeds.get("a:free"), Some(&900));
        assert!(store(&file, "<html>", 50).is_err());
        assert_eq!(read(&file).fetched_at, 42, "a bad body keeps the old list");
    }
}
