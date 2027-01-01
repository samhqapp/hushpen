//! The model catalog: `assets/models.json`, embedded at build time.
//!
//! The file pins every downloadable model by size and sha256. The app trusts a model file only
//! when it matches its entry here. Schema 2 adds each model's kind and the details the Models view
//! shows; a schema 1 file, without them, still parses. A file may list the earlier pins it
//! `replaces`, so the app updates an old copy instead of calling it damaged. An entry may give
//! other values for one [`PROCESSOR`] under `processors`: Kokoro does (see `kokoro`). An entry with
//! `only` is in the catalog of that processor alone.

pub mod measured;

use crate::llm_prompt::{Profile, Tuned};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::OnceLock;

const EMBEDDED: &str = include_str!("../../../assets/models.json");

/// The first schema that requires `kind` and the details on every entry.
const DETAILS_SCHEMA: u64 = 2;

/// This processor in the catalog: Rust's name for it such as `aarch64`, and `apple` for Apple's own.
const PROCESSOR: &str = if cfg!(all(target_vendor = "apple", target_arch = "aarch64")) {
    "apple"
} else {
    std::env::consts::ARCH
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Languages {
    Multilingual,
    English,
    European,
    /// The 14 languages of Cohere Transcribe 2.
    Cohere,
    /// The 9 languages of NeuTTS Mini 1.
    NeuTts,
    Japanese,
    /// The languages of one TinyASR pack, from [`TINYASR_PACKS`].
    TinyAsr(&'static [&'static str]),
}

/// Telegram's TinyASR comes as packs of a few languages. The id names the first one, and the first
/// pack is the default. The Kurdish, Kyrgyz and Odia models are left out, as `dictation.language`
/// does not know these languages.
pub const TINYASR_PACKS: [(&str, &[&str]); 36] = [
    ("tinyasr-en", &["en", "ru", "uk"]),
    ("tinyasr-es", &["es", "pt", "it"]),
    ("tinyasr-fr", &["fr", "de"]),
    ("tinyasr-nl", &["nl", "sv", "no", "nn", "da", "is", "af"]),
    ("tinyasr-pl", &["pl", "cs", "sk"]),
    ("tinyasr-bg", &["bg", "sr", "hr", "bs", "sl", "mk"]),
    ("tinyasr-ro", &["ro", "sq"]),
    ("tinyasr-hu", &["hu", "fi", "et"]),
    ("tinyasr-lt", &["lt", "lv"]),
    ("tinyasr-el", &["el"]),
    ("tinyasr-be", &["be"]),
    ("tinyasr-tr", &["tr", "az"]),
    ("tinyasr-ar", &["ar"]),
    ("tinyasr-fa", &["fa"]),
    ("tinyasr-he", &["he"]),
    ("tinyasr-hi", &["hi", "mr", "ur"]),
    ("tinyasr-bn", &["bn"]),
    ("tinyasr-gu", &["gu", "pa", "si", "as"]),
    ("tinyasr-ta", &["ta", "te", "kn", "ml"]),
    ("tinyasr-id", &["id", "ms"]),
    ("tinyasr-vi", &["vi"]),
    ("tinyasr-th", &["th", "lo"]),
    ("tinyasr-km", &["km"]),
    ("tinyasr-my", &["my"]),
    ("tinyasr-ja", &["ja"]),
    ("tinyasr-ko", &["ko"]),
    ("tinyasr-zh", &["zh"]),
    ("tinyasr-yue", &["yue"]),
    ("tinyasr-ka", &["ka", "hy"]),
    ("tinyasr-kk", &["kk"]),
    ("tinyasr-uz", &["uz"]),
    ("tinyasr-tg", &["tg"]),
    ("tinyasr-tk", &["tk"]),
    ("tinyasr-tt", &["tt", "ba"]),
    ("tinyasr-mn", &["mn"]),
    ("tinyasr-am", &["am"]),
];

/// The languages NVIDIA Parakeet v3 can recognize. It always detects among these.
pub const PARAKEET_LANGUAGES: [&str; 25] = [
    "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt",
    "pl", "pt", "ro", "sk", "sl", "es", "sv", "ru", "uk",
];

/// The languages Cohere Transcribe 2 and 2 Nano can recognize. Auto detects among these.
pub const COHERE_LANGUAGES: [&str; 14] = [
    "ar", "de", "el", "en", "es", "fr", "it", "ja", "ko", "nl", "pl", "pt", "vi", "zh",
];

/// TinyASR English: the default for new installs on computers and phones (`"default": true` in the
/// catalog, settings schema 11).
pub const SPEECH_TINY: &str = "tinyasr-en";
/// Parakeet v3: the desktop choice kept for installs from before Nemotron Unified became the
/// desktop default (settings schema 6), and a phone fallback.
pub const SPEECH_DEFAULT: &str = "parakeet-v3-q4_k";
/// Nemotron Unified: the desktop default from settings schema 6 to 7, kept for those installs.
pub const SPEECH_UNIFIED: &str = "nemotron-labs-unified-asr-0.6b-q8_0";
/// Cohere Transcribe 2 Nano: the desktop default from settings schema 7 to 10, kept for those
/// installs.
pub const SPEECH_NANO: &str = "cohere-transcribe-2-nano-q8_0";
pub const SPEECH_TURBO: &str = "large-v3-turbo-q5_0";
pub const VAD_FILE: &str = "ggml-silero-v5.1.2.bin";
pub const VAD_BYTES: u64 = 885_098;
pub const VAD_SHA256: &str = "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf";

/// Speech models removed from the catalog. Only these known files are deleted at startup.
pub const RETIRED_SPEECH: &[&str] = &[
    "tiny",
    "tiny.en",
    "base",
    "base.en",
    "small",
    "small.en",
    "medium",
    "medium.en",
    "large-v3-turbo",
    "large-v3",
];

/// What a model does. The order is the order of the Models view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModelKind {
    /// A speech model (`models/whisper/<file>`, including Parakeet).
    Speech,
    /// The part of [`SPEECH_DEFAULT`] that only some Macs can use, see [`parakeet_encoder`]. The
    /// catalog has no list of these, and the Models view shows it under its model.
    SpeechExtra,
    /// An AI cleanup model (`models/llm/<id>.gguf`).
    Cleanup,
    /// A voice model for Read aloud (`models/tts/<id>/`).
    Voice,
    /// A part of NeuTTS that only some people need (in the folder of [`crate::neutts::MODEL_ID`]).
    VoiceExtra,
    /// A model that tells the speakers of a meeting apart (`models/speakers/<file>`).
    Speakers,
}

impl ModelKind {
    /// Every kind with a list in the catalog.
    pub const ALL: [ModelKind; 5] = [
        ModelKind::Speech,
        ModelKind::Cleanup,
        ModelKind::Voice,
        ModelKind::VoiceExtra,
        ModelKind::Speakers,
    ];

    /// The value of the entry's `kind` field.
    pub fn key(self) -> &'static str {
        match self {
            ModelKind::Speech => "speech",
            ModelKind::SpeechExtra => "speech_extra",
            ModelKind::Cleanup => "cleanup",
            ModelKind::Voice => "voice",
            ModelKind::VoiceExtra => "voice_extra",
            ModelKind::Speakers => "speakers",
        }
    }

    /// The catalog list that holds this kind.
    fn list(self) -> &'static str {
        match self {
            ModelKind::Speech => "whisper",
            ModelKind::SpeechExtra => "speech_extras",
            ModelKind::Cleanup => "llm",
            ModelKind::Voice => "voice",
            ModelKind::VoiceExtra => "voice_extras",
            ModelKind::Speakers => "speakers",
        }
    }
}

/// One pinned file of a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFile {
    /// The name in the model's folder. In a list of files it can be in a folder of its own there,
    /// such as `japanese/sys.dic`.
    pub file: String,
    pub bytes: u64,
    /// Lower-case hex.
    pub sha256: String,
    pub url: String,
    /// Earlier pins of this file. A file on disk that matches one is a good old copy that the
    /// app replaces, not a damaged file.
    pub replaces: Vec<OldPin>,
}

/// The size and hash of an earlier version of a [`ModelFile`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldPin {
    pub bytes: u64,
    /// Lower-case hex.
    pub sha256: String,
}

impl ModelFile {
    /// The earlier pin that a file of `bytes` can be, judged by size alone.
    pub fn old_pin_of_size(&self, bytes: u64) -> Option<&OldPin> {
        self.replaces.iter().find(|pin| pin.bytes == bytes)
    }
}

/// What the Models view tells about a model beyond its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// One line: what the model is.
    pub description: String,
    /// In half dots, from 1 (half a dot, the slowest) to 10 (five dots, the fastest). The
    /// catalog writes dots, such as `4.5`, from the benchmark mapping in DESIGN.md.
    pub speed: u8,
    /// In half dots, from 1 to 10 (five dots, the most accurate), like [`ModelInfo::speed`].
    pub accuracy: u8,
    /// How most weights are stored, by the name whisper.cpp, llama.cpp, or ONNX gives it: `F16`,
    /// `Q5_1`, `Q4_K_M`, `INT8`.
    pub quantization: String,
    /// Approximate memory right after loading on an M4 Pro Mac with 24 GB and 8 threads.
    /// Speech uses resident memory with Metal; cleanup and voices use the larger of resident
    /// memory and physical footprint. Other computers and operating systems differ.
    /// Kokoro has figures of its own for ARM Linux and x86-64.
    pub ram_idle_bytes: u64,
    /// Peak memory in the reference workload: the speech dictation benchmark, a cleanup of
    /// 500 words, or a paragraph read aloud. Longer jobs can use more.
    pub ram_peak_bytes: u64,
    /// Who or what the model suits, as one short line.
    pub recommended_for: String,
    /// The model's page on Hugging Face.
    pub source_page: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEntry {
    /// Short id: `parakeet-v3-q4_k`, `qwen3.5-2b`, `kokoro-82m-int8`. A speech model's id is also the
    /// value of `dictation.modelId`.
    pub id: String,
    pub kind: ModelKind,
    pub name: String,
    /// One file for a speech or a cleanup model, every file of the folder for a voice model.
    /// Never empty. No two entries put a file in the same place: speech and cleanup file names
    /// are unique across the catalog, and a voice model's files sit in a folder of its own.
    pub files: Vec<ModelFile>,
    pub license: String,
    pub languages: Languages,
    /// The model the app proposes first among its kind.
    pub default: bool,
    /// `"new": true`: a newly added model; Models shows a New badge when it has no other badge.
    pub new: bool,
    /// `"gated": true`: Hugging Face gives the files only to an account that accepted the terms
    /// on the model's page, so a download needs that account's access token.
    pub gated: bool,
    /// `None` in a schema 1 catalog.
    pub info: Option<ModelInfo>,
}

impl ModelEntry {
    /// The size of every file together.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    /// The model's folder in `models/tts/`, for a voice model or a part of one.
    pub fn voice_folder(&self) -> &str {
        match self.kind {
            ModelKind::VoiceExtra => crate::neutts::MODEL_ID,
            _ => &self.id,
        }
    }

    pub fn supports_language(&self, code: &str) -> bool {
        code == "auto"
            || match self.languages {
                Languages::Multilingual => crate::language::is_setting_value(code),
                Languages::English => code == "en",
                Languages::European => PARAKEET_LANGUAGES.contains(&code),
                Languages::Cohere => COHERE_LANGUAGES.contains(&code),
                Languages::NeuTts => crate::neutts::LANGUAGES.contains(&code),
                Languages::Japanese => code == "ja",
                Languages::TinyAsr(codes) => codes.contains(&code),
            }
    }

    pub fn is_tinyasr(&self) -> bool {
        matches!(self.languages, Languages::TinyAsr(_))
    }

    /// No translate task exists in Parakeet, English-only Whisper, or Whisper Turbo.
    pub fn supports_translation(&self) -> bool {
        self.kind == ModelKind::Speech
            && self.languages == Languages::Multilingual
            && !self.id.contains("turbo")
    }

    pub fn language_notice(&self, code: &str) -> Option<&'static str> {
        if self.id == SPEECH_UNIFIED && !self.supports_language(code) {
            return Some(
                "Nemotron Unified does not support this language. Choose Whisper Large v3 Turbo Q5 in Models.",
            );
        }
        if self.languages == Languages::Cohere && !self.supports_language(code) {
            return Some(
                "Cohere Transcribe does not support this language. Choose Whisper Large v3 Turbo Q5 in Models.",
            );
        }
        if self.is_tinyasr() && !self.supports_language(code) {
            return Some(
                "This TinyASR model does not support this language. Choose another model in Models.",
            );
        }
        (self.languages == Languages::European && !self.supports_language(code)).then_some(
            "Parakeet does not support this language. Choose Whisper Large v3 Turbo Q5 in Models.",
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub whisper: Vec<ModelEntry>,
    /// The AI cleanup models. The file name is `<id>.gguf`, which is where the worker looks.
    pub llm: Vec<ModelEntry>,
    pub voice: Vec<ModelEntry>,
    pub voice_extras: Vec<ModelEntry>,
    pub speakers: Vec<ModelEntry>,
}

/// Kirinki Edit corrects plain English and nothing else. It is a
/// word-edit tagger with a runtime of its own, not a llama.cpp model.
pub const LLM_EDIT: &str = "kirinki-edit-14m";
/// The suggested cleanup model, a generative one for English: small and fast, cleanup only.
pub const LLM_CLEANUP: &str = "s1-mini";
/// The cleanup model that also does Command Mode and other languages.
pub const LLM_GENERAL: &str = "qwen3.5-2b";

pub const PHONE_SPEECH_DEFAULT: &str = SPEECH_TINY;
pub const PHONE_SPEECH_FALLBACK: &str = SPEECH_DEFAULT;
/// The speech models a phone offers after the TinyASR packs.
pub const PHONE_SPEECH: [&str; 6] = [
    "base-q5_1",
    "tdt_ctc-110m-q8_0",
    "small-q5_1",
    SPEECH_DEFAULT,
    SPEECH_NANO,
    SPEECH_UNIFIED,
];
/// Speech models an earlier phone app offered. Turbo took too long to load on a phone. A
/// downloaded file stays, and Storage lists it, until the person deletes it.
pub const PHONE_RETIRED_SPEECH: [&str; 1] = [SPEECH_TURBO];
pub const PHONE_MEMORY_FACTOR: u64 = 3;
const PHONE_UNKNOWN_MEMORY: u64 = 2_100_000_000;
const PHONE_CLEANUP_MEMORY: u64 = 4_000_000_000;
/// The memory sizes phones are sold with, in GB.
const PHONE_SIZES: [u8; 7] = [2, 3, 4, 6, 8, 12, 16];

fn phone_memory(physical_memory_bytes: u64) -> u64 {
    if physical_memory_bytes == 0 {
        PHONE_UNKNOWN_MEMORY
    } else {
        physical_memory_bytes
    }
}

fn fits_phone(entry: &ModelEntry, memory: u64) -> bool {
    entry
        .info
        .as_ref()
        .is_none_or(|info| memory >= info.ram_peak_bytes.saturating_mul(PHONE_MEMORY_FACTOR))
}

/// The Read aloud voice models allowed by the physical memory of the phone, in bytes.
pub fn phone_voices(physical_memory_bytes: u64) -> Vec<&'static ModelEntry> {
    let memory = phone_memory(physical_memory_bytes);
    embedded()
        .voice
        .iter()
        // The ARM phone weights peak at 800 MB even when the Mac catalog uses smaller weights.
        .filter(|entry| {
            entry.id != crate::kokoro::MODEL_ID || memory >= 800_000_000 * PHONE_MEMORY_FACTOR
        })
        .filter(|entry| fits_phone(entry, memory))
        .collect()
}

/// The parts of NeuTTS a phone offers: all of them where the voice model fits.
pub fn phone_voice_extras(physical_memory_bytes: u64) -> Vec<&'static ModelEntry> {
    let offered = phone_voices(physical_memory_bytes)
        .iter()
        .any(|entry| entry.id == crate::neutts::MODEL_ID);
    embedded().voice_extras.iter().filter(|_| offered).collect()
}

/// Speech and cleanup models allowed by the physical memory reported by the platform, in bytes.
pub fn phone_models(physical_memory_bytes: u64) -> Vec<&'static ModelEntry> {
    let catalog = embedded();
    let memory = phone_memory(physical_memory_bytes);
    TINYASR_PACKS
        .into_iter()
        .map(|(id, _)| id)
        .chain(PHONE_SPEECH)
        .filter_map(|id| catalog.whisper(id))
        .filter(|entry| fits_phone(entry, memory))
        .chain(
            [LLM_EDIT, LLM_CLEANUP]
                .into_iter()
                .filter(|_| memory >= PHONE_CLEANUP_MEMORY)
                .filter_map(|id| catalog.llm(id)),
        )
        .collect()
}

/// The phone models that need more memory than this phone has, each with the smallest phone that
/// runs it, as the size in GB it is sold with. A phone never downloads or loads one of these.
pub fn phone_models_too_large(physical_memory_bytes: u64) -> Vec<(&'static ModelEntry, u8)> {
    let offered = phone_models(physical_memory_bytes);
    phone_models(u64::MAX)
        .into_iter()
        .filter(|entry| !offered.iter().any(|other| other.id == entry.id))
        .filter_map(|entry| {
            let size = PHONE_SIZES.into_iter().find(|size| {
                // The system keeps a part for itself and reports the rest.
                let reported = u64::from(*size) * (1 << 30) / 100 * 85;
                phone_models(reported)
                    .iter()
                    .any(|other| other.id == entry.id)
            })?;
            Some((entry, size))
        })
        .collect()
}

/// The file of the cleanup model `id` in `models/llm/`.
pub fn llm_file(id: &str) -> String {
    let extension = if id == LLM_EDIT {
        "safetensors"
    } else {
        "gguf"
    };
    format!("{id}.{extension}")
}

/// Whether [`LLM_EDIT`] can do this cleanup: English, with no style or prompt of the user's own.
pub fn plain_correction(tuned: &Tuned, language: &str) -> bool {
    language == "en" && tuned.profile == Profile::General && !tuned.edited()
}

/// The local model for one cleanup while [`LLM_EDIT`] is the choice: itself for plain English,
/// else the first generative model that `has` says can run. A prompt the user wrote and another
/// language never reach a model that ignores them. `None`: the rule text stays.
pub fn correction_model(
    tuned: &Tuned,
    language: &str,
    has: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    // S1-mini follows the styling controls. Only a prompt of the user's own is lost on it.
    let own_prompt = tuned.prompt != tuned.profile.prompt() && *tuned != Tuned::selection();
    let built_in = !matches!(tuned.profile, Profile::Custom(_)) && !own_prompt;
    let order: &[&str] = if plain_correction(tuned, language) {
        &[LLM_EDIT, LLM_CLEANUP, LLM_GENERAL]
    } else if language == "en" && built_in {
        &[LLM_CLEANUP, LLM_GENERAL]
    } else {
        &[LLM_GENERAL]
    };
    order.iter().copied().find(|id| has(id))
}

/// The model a phone recommends: the TinyASR pack of the first preferred language that has one.
pub fn phone_speech_default(physical_memory_bytes: u64, preferred: &[String]) -> &'static str {
    let offered = phone_models(physical_memory_bytes);
    let pack = preferred
        .iter()
        .find_map(|code| embedded().tinyasr_for(code))
        .map_or(PHONE_SPEECH_DEFAULT, |entry| entry.id.as_str());
    [pack, PHONE_SPEECH_FALLBACK]
        .into_iter()
        .find(|id| offered.iter().any(|entry| entry.id == *id))
        .unwrap_or(PHONE_SPEECH[0])
}

pub fn language_codes(languages: Languages) -> Vec<&'static str> {
    match languages {
        Languages::Multilingual => crate::language::LANGUAGES
            .iter()
            .map(|(code, _)| *code)
            .collect(),
        Languages::English => vec!["en"],
        Languages::European => PARAKEET_LANGUAGES.to_vec(),
        Languages::Cohere => COHERE_LANGUAGES.to_vec(),
        Languages::NeuTts => crate::neutts::LANGUAGES.to_vec(),
        Languages::Japanese => vec!["ja"],
        Languages::TinyAsr(codes) => codes.to_vec(),
    }
}

/// Free process memory needed before loading a phone cleanup model.
pub fn phone_cleanup_memory(id: &str) -> Option<u64> {
    embedded()
        .llm(id)?
        .info
        .as_ref()?
        .ram_peak_bytes
        .checked_add(128 * 1024 * 1024)
}

/// Cleanup models an earlier version offered. Their files are deleted.
pub const RETIRED_LLM: &[&str] = &["gemma-4-e2b"];

impl Catalog {
    /// The catalog for the processor this program runs on.
    pub fn parse(json: &str) -> Result<Self, String> {
        Self::parse_for(json, PROCESSOR)
    }

    fn parse_for(json: &str, processor: &str) -> Result<Self, String> {
        let mut root: Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
        let schema = match root.get("schema") {
            None => 1,
            Some(value) => value
                .as_u64()
                .filter(|version| *version > 0)
                .ok_or("the catalog schema must be a positive integer")?,
        };
        for kind in ModelKind::ALL {
            if let Some(list) = root.get_mut(kind.list()).and_then(Value::as_array_mut) {
                list.retain(|item| item.get("only").is_none_or(|only| only == processor));
                for item in list {
                    use_values_for(processor, item);
                }
            }
        }
        let catalog = Self {
            whisper: parse_list(&root, ModelKind::Speech, schema)?,
            llm: parse_list(&root, ModelKind::Cleanup, schema)?,
            voice: parse_list(&root, ModelKind::Voice, schema)?,
            voice_extras: parse_list(&root, ModelKind::VoiceExtra, schema)?,
            speakers: parse_list(&root, ModelKind::Speakers, schema)?,
        };
        if let Some(entry) = catalog
            .llm
            .iter()
            .find(|entry| entry.files.iter().any(|f| f.file != llm_file(&entry.id)))
        {
            return Err(format!(
                "model `{}` must be stored as `{}`",
                entry.id,
                llm_file(&entry.id)
            ));
        }
        let (mut ids, mut places) = (HashSet::new(), HashSet::new());
        for entry in catalog.models() {
            if !ids.insert(entry.id.as_str()) {
                return Err(format!("duplicate model id `{}`", entry.id));
            }
            let place = |file: &ModelFile| match entry.kind {
                ModelKind::Voice | ModelKind::VoiceExtra => {
                    format!("{}/{}", entry.voice_folder(), file.file)
                }
                ModelKind::Speech
                | ModelKind::SpeechExtra
                | ModelKind::Cleanup
                | ModelKind::Speakers => file.file.clone(),
            };
            if let Some(file) = entry.files.iter().find(|f| !places.insert(place(f))) {
                return Err(format!("the file `{}` is listed twice", file.file));
            }
        }
        Ok(catalog)
    }

    /// Every model, in the order of [`ModelKind::ALL`].
    pub fn models(&self) -> impl Iterator<Item = &ModelEntry> {
        self.whisper
            .iter()
            .chain(&self.llm)
            .chain(&self.voice)
            .chain(&self.voice_extras)
            .chain(&self.speakers)
    }

    pub fn whisper(&self, id: &str) -> Option<&ModelEntry> {
        self.whisper.iter().find(|entry| entry.id == id)
    }

    pub fn default_whisper(&self) -> Option<&ModelEntry> {
        self.whisper.iter().find(|entry| entry.default)
    }

    /// Preserves a supported choice, or replaces a retired or missing choice with the default.
    pub fn chosen_speech(&self, stored: &str) -> Option<&ModelEntry> {
        self.whisper(stored).or_else(|| self.default_whisper())
    }

    /// The TinyASR pack for a language code.
    pub fn tinyasr_for(&self, code: &str) -> Option<&ModelEntry> {
        self.whisper
            .iter()
            .find(|entry| entry.is_tinyasr() && code != "auto" && entry.supports_language(code))
    }

    /// The speech model a dictation uses, for the stored model, the dictation language, and the
    /// languages the computer or phone prefers. Another model than TinyASR is always kept. With
    /// TinyASR, or with no choice, a fixed language outside the pack picks the pack that has it.
    /// With no choice and Auto, the first preferred language that a pack has decides.
    pub fn speech_for<'a>(
        &self,
        stored: &str,
        language: &str,
        preferred: impl IntoIterator<Item = &'a str>,
    ) -> Option<&ModelEntry> {
        let chosen = self.whisper(stored);
        if let Some(entry) = chosen
            && (!entry.is_tinyasr() || entry.supports_language(language))
        {
            return chosen;
        }
        let default = self.default_whisper();
        if !default.is_some_and(ModelEntry::is_tinyasr) {
            return chosen.or(default);
        }
        self.tinyasr_for(language)
            .or(chosen)
            .or_else(|| {
                (language == crate::language::AUTO)
                    .then(|| {
                        preferred
                            .into_iter()
                            .find_map(|code| self.tinyasr_for(code))
                    })
                    .flatten()
            })
            .or(default)
    }

    pub fn llm(&self, id: &str) -> Option<&ModelEntry> {
        self.llm.iter().find(|entry| entry.id == id)
    }

    pub fn voice(&self, id: &str) -> Option<&ModelEntry> {
        self.voice.iter().find(|entry| entry.id == id)
    }

    pub fn voice_extra(&self, id: &str) -> Option<&ModelEntry> {
        self.voice_extras.iter().find(|entry| entry.id == id)
    }

    /// The AI cleanup models, best first: [`LLM_CLEANUP`], [`LLM_EDIT`], then [`LLM_GENERAL`].
    /// Every machine gets all; none is over 1.5 GB.
    pub fn offered_llm(&self) -> Vec<&ModelEntry> {
        [LLM_CLEANUP, LLM_EDIT, LLM_GENERAL]
            .into_iter()
            .filter_map(|id| self.llm(id))
            .collect()
    }

    /// The model Settings proposes first.
    pub fn suggested_llm(&self) -> Option<&ModelEntry> {
        self.offered_llm().into_iter().next()
    }

    /// The model AI cleanup uses: the stored choice while it is offered, otherwise the
    /// suggested one. A retired choice was a generative model, so it moves to [`LLM_CLEANUP`].
    pub fn chosen_llm(&self, stored: &str) -> Option<&ModelEntry> {
        let offered = self.offered_llm();
        let stored = if RETIRED_LLM.contains(&stored) {
            LLM_CLEANUP
        } else {
            stored
        };
        offered
            .iter()
            .find(|entry| entry.id == stored)
            .or_else(|| offered.first())
            .copied()
    }
}

/// The catalog that ships in the app. A broken embedded file would be a build defect that the
/// unit tests catch; at run time it yields an empty list rather than a crash.
pub fn embedded() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        Catalog::parse(EMBEDDED).unwrap_or(Catalog {
            whisper: Vec::new(),
            llm: Vec::new(),
            voice: Vec::new(),
            voice_extras: Vec::new(),
            speakers: Vec::new(),
        })
    })
}

/// Puts the values `item` gives for `processor` in place of its own.
fn use_values_for(processor: &str, item: &mut Value) {
    let values = item
        .get_mut("processors")
        .and_then(|processors| processors.get_mut(processor))
        .map(Value::take);
    if let (Some(item), Some(Value::Object(values))) = (item.as_object_mut(), values) {
        item.extend(values);
    }
}

/// The list of `kind`. Only the speech list is required, so a catalog from before cleanup or
/// voice models still parses.
fn parse_list(root: &Value, kind: ModelKind, schema: u64) -> Result<Vec<ModelEntry>, String> {
    let Some(value) = root.get(kind.list()) else {
        return if kind == ModelKind::Speech {
            Err(format!("the catalog has no `{}` list", kind.list()))
        } else {
            Ok(Vec::new())
        };
    };
    let list = value
        .as_array()
        .ok_or_else(|| format!("the catalog `{}` must be a list", kind.list()))?;
    let entries = list
        .iter()
        .map(|item| parse_entry(item, kind, schema))
        .collect::<Result<Vec<_>, _>>()?;
    if entries.iter().filter(|entry| entry.default).count() > 1 {
        return Err(format!("more than one default {} model", kind.key()));
    }
    Ok(entries)
}

fn text(item: &Value, key: &str) -> Result<String, String> {
    item.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("model entry needs a text `{key}`"))
}

fn parse_entry(item: &Value, kind: ModelKind, schema: u64) -> Result<ModelEntry, String> {
    let id = text(item, "id")?;
    if !is_safe_name(&id) {
        return Err(format!("model `{id}` has an unsafe id"));
    }
    match item.get("kind") {
        Some(_) if text(item, "kind")? != kind.key() => {
            return Err(format!("model `{id}` must be of kind `{}`", kind.key()));
        }
        None if schema >= DETAILS_SCHEMA => return Err(format!("model `{id}` needs a `kind`")),
        _ => {}
    }
    let files = if matches!(kind, ModelKind::Voice | ModelKind::VoiceExtra) {
        parse_files(item, &id)?
    } else {
        let file = parse_file(item, &id)?;
        if !is_safe_name(&file.file) {
            return Err(format!("model `{id}` has an unsafe file name"));
        }
        vec![file]
    };
    Ok(ModelEntry {
        kind,
        name: text(item, "name")?,
        files,
        license: text(item, "license")?,
        languages: parse_languages(item, &id)?,
        default: item
            .get("default")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        new: item.get("new").and_then(Value::as_bool).unwrap_or(false),
        gated: item.get("gated").and_then(Value::as_bool).unwrap_or(false),
        info: if schema >= DETAILS_SCHEMA {
            Some(parse_info(item, &id)?)
        } else {
            None
        },
        id,
    })
}

/// Optional Mac companion. Keep it out of the speech list and automatic model installs.
pub fn parakeet_encoder() -> &'static [ModelFile] {
    static FILES: OnceLock<Vec<ModelFile>> = OnceLock::new();
    FILES.get_or_init(|| {
        let root: Value = serde_json::from_str(EMBEDDED).expect("embedded model catalog");
        let extra = &root["parakeet_encoder"];
        assert_eq!(extra["parent"], SPEECH_DEFAULT);
        parse_files(extra, SPEECH_DEFAULT).expect("pinned Parakeet encoder")
    })
}

/// The `files` list of a model that is a folder of files.
fn parse_files(item: &Value, id: &str) -> Result<Vec<ModelFile>, String> {
    let mut files: Vec<ModelFile> = Vec::new();
    let mut total = 0_u64;
    for file in item
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let file = parse_file(file, id)?;
        total = total
            .checked_add(file.bytes)
            .ok_or_else(|| format!("model `{id}` exceeds the maximum byte size"))?;
        files.push(file);
    }
    if files.is_empty() {
        return Err(format!("model `{id}` needs a list of files"));
    }
    Ok(files)
}

/// The pinned file fields of model `id`: a safe name or path, a size, a sha256, and a URL.
fn parse_file(item: &Value, id: &str) -> Result<ModelFile, String> {
    let OldPin { bytes, sha256 } = parse_pin(item, id)?;
    let file = text(item, "file")?;
    if !file
        .split('/')
        .all(|part| !part.is_empty() && is_safe_name(part))
    {
        return Err(format!("model `{id}` has an unsafe file name"));
    }
    let replaces = item
        .get("replaces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|pin| parse_pin(pin, id))
        .collect::<Result<Vec<_>, _>>()?;
    if replaces
        .iter()
        .any(|pin| pin.sha256 == sha256 || pin.bytes == bytes)
    {
        return Err(format!(
            "model `{id}` lists its current file as one it replaces"
        ));
    }
    Ok(ModelFile {
        file,
        bytes,
        sha256,
        url: text(item, "url")?,
        replaces,
    })
}

/// A size and a sha256, which a file and each of its earlier versions carry.
fn parse_pin(item: &Value, id: &str) -> Result<OldPin, String> {
    let sha256 = text(item, "sha256")?;
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(format!("model `{id}` has no 64-digit lower-case sha256"));
    }
    let bytes = item
        .get("bytes")
        .and_then(Value::as_u64)
        .filter(|bytes| *bytes > 0)
        .ok_or_else(|| format!("model `{id}` needs a byte size"))?;
    Ok(OldPin { bytes, sha256 })
}

fn parse_info(item: &Value, id: &str) -> Result<ModelInfo, String> {
    // Dots from 0.5 to 5 in half steps, kept as half dots.
    let scale = |key: &str| {
        item.get(key)
            .and_then(Value::as_f64)
            .map(|dots| dots * 2.0)
            .filter(|halves| halves.fract() == 0.0 && (1.0..=10.0).contains(halves))
            .map(|halves| halves as u8)
            .ok_or_else(|| format!("model `{id}` needs a `{key}` from 0.5 to 5 in half steps"))
    };
    let bytes = |key: &str| {
        item.get(key)
            .and_then(Value::as_u64)
            .filter(|bytes| *bytes > 0)
            .ok_or_else(|| format!("model `{id}` needs `{key}`"))
    };
    let source_page = text(item, "source_page")?;
    if !source_page.starts_with("https://huggingface.co/") {
        return Err(format!("model `{id}` needs a Hugging Face `source_page`"));
    }
    let (ram_idle_bytes, ram_peak_bytes) = (bytes("ram_idle_bytes")?, bytes("ram_peak_bytes")?);
    if ram_peak_bytes < ram_idle_bytes {
        return Err(format!(
            "model `{id}` has a peak memory under its idle memory"
        ));
    }
    Ok(ModelInfo {
        description: text(item, "description")?,
        speed: scale("speed")?,
        accuracy: scale("accuracy")?,
        quantization: text(item, "quantization")?,
        ram_idle_bytes,
        ram_peak_bytes,
        recommended_for: text(item, "recommended_for")?,
        source_page,
    })
}

/// A name that stays inside its folder.
fn is_safe_name(name: &str) -> bool {
    !name.contains(['/', '\\']) && !name.starts_with('.')
}

fn parse_languages(item: &Value, id: &str) -> Result<Languages, String> {
    match text(item, "languages")?.as_str() {
        "multilingual" => Ok(Languages::Multilingual),
        "english" => Ok(Languages::English),
        "european" => Ok(Languages::European),
        "cohere" => Ok(Languages::Cohere),
        "neutts" => Ok(Languages::NeuTts),
        "japanese" => Ok(Languages::Japanese),
        "tinyasr" => TINYASR_PACKS
            .iter()
            .find(|(pack, _)| *pack == id)
            .map(|(_, codes)| Languages::TinyAsr(codes))
            .ok_or_else(|| format!("model `{id}` is not in the list of TinyASR packs")),
        other => Err(format!("model `{id}` has unknown languages `{other}`")),
    }
}

#[test]
fn malformed_catalog_fields_are_not_treated_as_absent() {
    assert!(Catalog::parse(r#"{"whisper":[]}"#).is_ok());
    assert!(Catalog::parse(r#"{"whisper":[],"schema":"2"}"#).is_err());
    assert!(Catalog::parse(r#"{"whisper":[],"voice":{}}"#).is_err());
}

#[test]
fn combined_voice_file_sizes_must_fit_in_u64() {
    let file = |name: &str, bytes: u64| serde_json::json!({"file": name, "bytes": bytes, "sha256": "a".repeat(64), "url": "u"});
    let manifest = |first| {
        serde_json::json!({
            "whisper": [],
            "voice": [{
                "id": "test", "name": "Test", "license": "MIT", "languages": "english",
                "files": [file("a", first), file("b", 1)]
            }]
        })
        .to_string()
    };
    let catalog = Catalog::parse(&manifest(u64::MAX - 1)).unwrap();
    assert_eq!(catalog.voice[0].bytes(), u64::MAX);
    assert!(Catalog::parse(&manifest(u64::MAX)).is_err());
}

#[cfg(test)]
mod tests;
