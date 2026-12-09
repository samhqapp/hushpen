//! Online cleanup: the free models an OpenAI-compatible service such as OpenRouter lists, and
//! the cache that keeps the list for a day. No IO; the app fetches and writes the file.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// The list is fetched again at most once in this time.
pub const REFRESH_SECS: u64 = 24 * 60 * 60;

/// Where online cleanup sends text, saved as `cleanup.online.service`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    OpenRouter,
    /// Any OpenAI-compatible service at an address the person types.
    Custom,
}

impl Service {
    pub const ALL: [Service; 2] = [Service::OpenRouter, Service::Custom];

    pub fn key(self) -> &'static str {
        match self {
            Service::OpenRouter => "openrouter",
            Service::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Service::OpenRouter => "OpenRouter",
            Service::Custom => "Custom",
        }
    }

    /// Unknown text counts as OpenRouter, the default.
    pub fn parse(key: &str) -> Self {
        if key == "custom" {
            Service::Custom
        } else {
            Service::OpenRouter
        }
    }

    /// The address requests go to: OpenRouter's own, or the typed one for Custom.
    pub fn url(self, typed: &str) -> String {
        match self {
            Service::OpenRouter => crate::endpoint::OPENROUTER_URL.to_owned(),
            Service::Custom => typed.trim().to_owned(),
        }
    }
}

/// One free model the person can pick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeModel {
    /// What the chat request names, such as `nvidia/nemotron-3.5-lightning:free`.
    pub id: String,
    /// What the list shows, such as `NVIDIA: Nemotron 3.5 Lightning (free)`.
    pub name: String,
}

/// The free models of `GET {url}/models`, in the order the service lists them. A model is free
/// when its id ends in `:free` or its prompt and completion prices are both "0". Models that
/// answer with more than text, such as music, are left out. `None` for a body that is no list.
pub fn free_models(body: &str) -> Option<Vec<FreeModel>> {
    let value: Value = serde_json::from_str(body).ok()?;
    let data = value.get("data")?.as_array()?;
    Some(
        data.iter()
            .filter_map(|model| {
                let id = model.get("id")?.as_str()?.trim();
                let price = |part: &str| {
                    model
                        .get("pricing")
                        .and_then(|pricing| pricing.get(part))
                        .and_then(Value::as_str)
                        .and_then(|price| price.parse::<f64>().ok())
                };
                let free = id.ends_with(":free")
                    || (price("prompt") == Some(0.0) && price("completion") == Some(0.0));
                let text_only = model
                    .pointer("/architecture/output_modalities")
                    .and_then(Value::as_array)
                    .is_none_or(|out| out.iter().all(|kind| kind.as_str() == Some("text")));
                (free && text_only && !id.is_empty()).then(|| FreeModel {
                    id: id.to_owned(),
                    name: model
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .unwrap_or(id)
                        .to_owned(),
                })
            })
            .collect(),
    )
}

/// The file the app keeps the list in, with the last time each model took.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cache {
    /// Unix seconds of the last fetch that worked. 0: never.
    pub fetched_at: u64,
    pub models: Vec<FreeModel>,
    /// The last cleanup time of each model id, in ms.
    #[serde(default)]
    pub speeds: BTreeMap<String, u32>,
}

impl Cache {
    /// An unreadable file counts as no cache, so the list is fetched again.
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// A fetch is due when the list is empty or a day old. A clock set back counts as due.
    pub fn due(&self, now: u64) -> bool {
        self.models.is_empty() || now < self.fetched_at || now - self.fetched_at >= REFRESH_SECS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODELS: &str = include_str!("../tests/fixtures/openrouter-models.json");

    #[test]
    fn the_free_list_keeps_free_text_models_in_order() {
        let free = free_models(MODELS).unwrap();
        let ids: Vec<_> = free.iter().map(|model| model.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "nvidia/nemotron-3.5-lightning:free",
                "openrouter/free",
                "google/gemma-4-26b-a4b-it:free",
                "acme/zero-priced",
            ]
        );
        assert_eq!(free[0].name, "NVIDIA: Nemotron 3.5 Lightning (free)");
        // A model with no name shows its id.
        assert_eq!(free[3].name, "acme/zero-priced");
    }

    #[test]
    fn paid_music_and_broken_entries_are_not_free() {
        let free = free_models(MODELS).unwrap();
        for id in [
            "openai/gpt-4",
            "google/lyria-3-pro-preview",
            "acme/half-free",
        ] {
            assert!(free.iter().all(|model| model.id != id), "{id}");
        }
        assert_eq!(free_models("not json"), None);
        assert_eq!(free_models(r#"{"error":{"code":429}}"#), None);
        assert_eq!(free_models(r#"{"data":[]}"#), Some(Vec::new()));
    }

    #[test]
    fn openrouter_ignores_a_typed_address_and_custom_uses_it() {
        assert_eq!(
            Service::parse("openrouter").url("https://evil.example/v1"),
            crate::endpoint::OPENROUTER_URL
        );
        assert_eq!(
            Service::parse("custom").url(" http://box:8080/v1 "),
            "http://box:8080/v1"
        );
        assert_eq!(Service::parse("bogus"), Service::OpenRouter);
    }

    #[test]
    fn the_list_is_fetched_at_most_once_a_day() {
        let mut cache = Cache::default();
        assert!(cache.due(1_000), "an empty cache is due");
        cache.models = free_models(MODELS).unwrap();
        cache.fetched_at = 1_000;
        assert!(!cache.due(1_000 + REFRESH_SECS - 1));
        assert!(cache.due(1_000 + REFRESH_SECS));
        assert!(cache.due(999), "a clock set back is due");
    }

    #[test]
    fn the_cache_file_round_trips_and_a_broken_one_is_empty() {
        let cache = Cache {
            fetched_at: 5,
            models: free_models(MODELS).unwrap(),
            speeds: BTreeMap::from([("openrouter/free".to_owned(), 1906)]),
        };
        let text = serde_json::to_string(&cache).unwrap();
        assert_eq!(Cache::parse(&text), cache);
        assert_eq!(Cache::parse("{"), Cache::default());
    }
}
