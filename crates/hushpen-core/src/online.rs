//! Provider presets and model lists for endpoints and the legacy online cleanup cache.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointProvider {
    ChatGpt,
    Claude,
    OpenRouter,
    Custom,
}

impl EndpointProvider {
    pub const ALL: [Self; 4] = [Self::ChatGpt, Self::Claude, Self::OpenRouter, Self::Custom];

    pub fn key(self) -> &'static str {
        match self {
            Self::ChatGpt => "chatgpt",
            Self::Claude => "claude",
            Self::OpenRouter => "openrouter",
            Self::Custom => "custom",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Claude => "Claude",
            Self::OpenRouter => "OpenRouter",
            Self::Custom => "Custom",
        }
    }

    pub fn base_url(self) -> &'static str {
        match self {
            Self::ChatGpt => "https://api.openai.com/v1",
            Self::Claude => "https://api.anthropic.com/v1",
            Self::OpenRouter => crate::endpoint::OPENROUTER_URL,
            Self::Custom => "",
        }
    }

    pub fn supports_speech(self) -> bool {
        self != Self::Claude
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointModel {
    pub id: String,
    pub name: String,
    pub top_pick: bool,
}

const SPEECH: &[&str] = &[
    "gpt-4o-mini-transcribe",
    "gpt-4o-transcribe",
    "whisper-1",
    "whisper-large-v3-turbo",
    "whisper-large-v3",
    "distil-whisper",
    "cohere-transcribe",
    "whisper",
    "transcribe",
    "asr",
    "stt",
];
const CLEANUP: &[&str] = &[
    "gpt-4.1-nano",
    "gpt-4.1-mini",
    "gpt-4o-mini",
    "claude-haiku-4-5",
    "claude-3-5-haiku",
    "claude-sonnet-4",
    "gemini-2.5-flash-lite",
    "gemini-2.5-flash",
    "llama-3.3-70b",
    "llama-3.1-8b",
    "qwen",
    "nemotron",
    ":free",
];

pub fn rank_speech_models(body: &str) -> Option<Vec<EndpointModel>> {
    ranked_models(body, SPEECH, |_, _| true)
}

pub fn rank_cleanup_models(body: &str) -> Option<Vec<EndpointModel>> {
    ranked_models(body, CLEANUP, |id, model| {
        ![
            "embed",
            "tts",
            "whisper",
            "transcribe",
            "asr",
            "stt",
            "dall-e",
            "image",
            "moderation",
        ]
        .iter()
        .any(|part| id.contains(part))
            && model
                .pointer("/architecture/output_modalities")
                .and_then(Value::as_array)
                .is_none_or(|output| output.iter().any(|kind| kind == "text"))
    })
}

/// Model IDs can carry a vendor prefix, version, or price suffix. Keep the service's
/// order within each family and for the unranked tail.
fn ranked_models(
    body: &str,
    picks: &[&str],
    include: impl Fn(&str, &Value) -> bool,
) -> Option<Vec<EndpointModel>> {
    let response: Value = serde_json::from_str(body).ok()?;
    let mut seen = BTreeSet::new();
    let mut models = Vec::new();
    for model in response.get("data")?.as_array()? {
        let Some(id) = model.get("id").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        let lower = id.to_ascii_lowercase();
        if id.is_empty()
            || id.chars().any(char::is_control)
            || !include(&lower, model)
            || !seen.insert(id)
        {
            continue;
        }
        let name = ["name", "display_name"]
            .into_iter()
            .filter_map(|key| model.get(key)?.as_str().map(str::trim))
            .find(|name| !name.is_empty())
            .unwrap_or(id);
        let rank = picks
            .iter()
            .position(|part| lower.contains(part))
            .unwrap_or(picks.len());
        models.push((
            rank,
            EndpointModel {
                id: id.to_owned(),
                name: name.to_owned(),
                top_pick: rank < picks.len(),
            },
        ));
    }
    models.sort_by_key(|(rank, _)| *rank);
    Some(models.into_iter().map(|(_, model)| model).collect())
}

fn defaults(ids: &[&str]) -> Vec<EndpointModel> {
    ids.iter()
        .map(|&id| EndpointModel {
            id: id.into(),
            name: id.into(),
            top_pick: true,
        })
        .collect()
}

pub fn default_speech_models(provider: EndpointProvider) -> Vec<EndpointModel> {
    match provider {
        EndpointProvider::ChatGpt => defaults(&SPEECH[..3]),
        EndpointProvider::Claude => Vec::new(),
        EndpointProvider::OpenRouter => defaults(&[
            "openai/gpt-4o-mini-transcribe",
            "openai/gpt-4o-transcribe",
            "openai/whisper-1",
            "openai/whisper-large-v3-turbo",
            "openai/whisper-large-v3",
        ]),
        EndpointProvider::Custom => defaults(&SPEECH[..7]),
    }
}

pub fn default_cleanup_models(provider: EndpointProvider) -> Vec<EndpointModel> {
    match provider {
        EndpointProvider::ChatGpt | EndpointProvider::Custom => defaults(&CLEANUP[..3]),
        EndpointProvider::Claude => defaults(&["claude-haiku-4-5", "claude-sonnet-4-6"]),
        EndpointProvider::OpenRouter => defaults(&[
            "openai/gpt-4.1-nano",
            "openai/gpt-4.1-mini",
            "google/gemini-2.5-flash-lite",
            "openrouter/free",
        ]),
    }
}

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
    fn endpoint_presets_supply_models_for_each_supported_role() {
        for (provider, (key, label, url)) in EndpointProvider::ALL.into_iter().zip([
            ("chatgpt", "ChatGPT", "https://api.openai.com/v1"),
            ("claude", "Claude", "https://api.anthropic.com/v1"),
            ("openrouter", "OpenRouter", "https://openrouter.ai/api/v1"),
            ("custom", "Custom", ""),
        ]) {
            assert_eq!(EndpointProvider::parse(key), Some(provider));
            assert_eq!((provider.label(), provider.base_url()), (label, url));
            assert_eq!(
                provider.supports_speech(),
                provider != EndpointProvider::Claude
            );
            let speech = default_speech_models(provider);
            let cleanup = default_cleanup_models(provider);
            assert_eq!(!speech.is_empty(), provider.supports_speech());
            assert!(!cleanup.is_empty());
            assert!(speech.iter().chain(&cleanup).all(|entry| entry.top_pick));
        }
        assert_eq!(EndpointProvider::parse("unknown"), None);
    }

    #[test]
    fn endpoint_speech_pins_specialists_and_retains_the_rest_in_order() {
        let models = rank_speech_models(
            r#"{"data":[
            {"id":"other"},{"id":"my-ASR"},{"id":"whisper-1"},{"id":"vendor/gpt-4o-transcribe"},
            {"id":"whisper-1"},{"id":"gpt-4o-mini-transcribe"},{"id":"last"},{"id":" "},{}
        ]}"#,
        )
        .unwrap();
        assert_eq!(
            models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            [
                "gpt-4o-mini-transcribe",
                "vendor/gpt-4o-transcribe",
                "whisper-1",
                "my-ASR",
                "other",
                "last"
            ]
        );
        assert!(models[..4].iter().all(|m| m.top_pick));
        assert!(models[4..].iter().all(|m| !m.top_pick));
        assert_eq!(rank_speech_models("not json"), None);
    }

    #[test]
    fn endpoint_cleanup_uses_display_names_and_drops_non_text_models() {
        let models = rank_cleanup_models(
            r#"{"data":[
            {"id":"slow"},{"id":"vendor/tiny:free","name":"Tiny"},
            {"id":"claude-haiku-4-5-20251001","display_name":"Haiku"},
            {"id":"gpt-4o-mini-transcribe"},{"id":"openai/gpt-4.1-nano"},
            {"id":"gpt-image-1"},{"id":"whisper-1"},{"id":"tts-1"},{"id":"text-embedding-3-large"},
            {"id":"dall-e-3"},{"id":"omni-moderation-latest"},
            {"id":"music:free","architecture":{"output_modalities":["audio"]}}
        ]}"#,
        )
        .unwrap();
        assert_eq!(
            models
                .iter()
                .map(|m| (m.name.as_str(), m.top_pick))
                .collect::<Vec<_>>(),
            [
                ("openai/gpt-4.1-nano", true),
                ("Haiku", true),
                ("Tiny", true),
                ("slow", false)
            ]
        );
        assert_eq!(rank_cleanup_models(r#"{"error":"bad key"}"#), None);
    }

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
