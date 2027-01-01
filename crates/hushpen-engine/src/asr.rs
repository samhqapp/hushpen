//! The speech recognition seam: a trait the engine child and the tests share.

use hushpen_core::{catalog, language};
use std::fmt;

pub use hushpen_core::cancel::CancelFlag;
use hushpen_core::error;
pub use hushpen_core::protocol::Segment;

/// The languages this computer or phone prefers, best first.
/// They are read once, so the model for them does not change while Hushpen runs.
pub fn preferred_languages() -> &'static [String] {
    static LANGUAGES: std::sync::LazyLock<Vec<String>> =
        std::sync::LazyLock::new(|| preferred_codes(sys_locale::get_locales()));
    &LANGUAGES
}

/// The speech model for the stored `dictation.modelId` and `dictation.language` on this computer.
pub fn speech_choice(stored: &str, language: &str) -> Option<&'static catalog::ModelEntry> {
    let preferred = preferred_languages().iter().map(String::as_str);
    catalog::embedded().speech_for(stored.trim(), language.trim(), preferred)
}

/// [`speech_choice`] from the settings values.
pub fn speech_choice_in(
    values: &serde_json::Map<String, serde_json::Value>,
) -> Option<&'static catalog::ModelEntry> {
    let text = |key: &str| values.get(key).and_then(|value| value.as_str());
    speech_choice(
        text("dictation.modelId").unwrap_or_default(),
        text("dictation.language").unwrap_or(language::AUTO),
    )
}

/// Attach the recording device's preferred languages to Auto for multilingual Whisper and for
/// the languages of a TinyASR pack.
pub fn dictation_language(model: &str, setting: &str) -> Option<String> {
    select_dictation_language(model, setting, sys_locale::get_locales)
}

fn select_dictation_language<I: Iterator<Item = String>>(
    model: &str,
    setting: &str,
    locales: impl FnOnce() -> I,
) -> Option<String> {
    if setting != language::AUTO {
        return Some(setting.to_owned());
    }
    let entry = catalog::embedded().whisper(model).filter(|entry| {
        entry.languages == catalog::Languages::Multilingual || entry.is_tinyasr()
    })?;
    let mut preferred = preferred_codes(locales());
    preferred.retain(|code| entry.supports_language(code));
    let preferred = preferred.join(",");
    (!preferred.is_empty()).then(|| language::auto_with_preferences(&preferred))
}

/// Nemotron live typing: Auto streams with the one preferred language when there is exactly one.
/// Streaming Auto can drop a whole opening sentence; a fixed language keeps it.
pub fn live_language(setting: &str) -> Option<String> {
    select_live_language(setting, sys_locale::get_locales)
}

/// Nemotron Unified hears no language. Under Auto, one that its live job names is the guess that
/// [`live_language`] took from the system setting, so it counts as unknown.
pub fn live_language_is_a_guess(model: &str, setting: &str) -> bool {
    model == catalog::SPEECH_UNIFIED && setting == language::AUTO
}

fn select_live_language<I: Iterator<Item = String>>(
    setting: &str,
    locales: impl FnOnce() -> I,
) -> Option<String> {
    if setting != language::AUTO {
        return Some(setting.to_owned());
    }
    let mut codes = preferred_codes(locales());
    codes.sort();
    codes.dedup();
    match codes.as_slice() {
        [one] if catalog::PARAKEET_LANGUAGES.contains(&one.as_str()) => Some(one.clone()),
        _ => None,
    }
}

fn preferred_codes(locales: impl Iterator<Item = String>) -> Vec<String> {
    locales
        .filter_map(|locale| language::from_tag(&locale).map(str::to_owned))
        .collect()
}

/// The full result of one job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    /// All segment texts joined, trimmed.
    pub text: String,
    /// Language code whisper used or detected, for example `en`. `und` when the model does not
    /// say, as Parakeet never does.
    pub language: String,
    pub segments: Vec<Segment>,
}

/// How to load a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadOptions {
    /// Ask for the GPU. It is honored only where the build has a GPU backend (Metal on macOS).
    pub gpu: bool,
    pub threads: usize,
}

/// Per-job options.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranscribeOptions {
    /// A language code such as `en`, or Auto with optional preferences.
    /// `None` detects the language without preferences.
    /// Parakeet always detects; it only refuses a code outside its 25 languages.
    pub language: Option<String>,
    /// Text that biases the decoder toward the user's words. Only Whisper reads it.
    pub prompt: Option<String>,
    /// Write the transcript in English, whatever language is spoken. English-only Whisper
    /// models, Whisper Turbo, and Parakeet cannot do this.
    pub translate: bool,
}

/// 16 kHz mono samples that arrive in pieces, such as a file that is decoded while it is
/// transcribed.
pub trait PcmSource {
    /// Length of a closed recording, when known before the first read.
    fn duration_ms(&self) -> Option<u64> {
        None
    }

    /// Appends the next samples to `out`; a call can add none. Returns `Ok(false)` once there
    /// are no more.
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, EngineError>;

    /// How much of the input has been read, from 0 to 1.
    fn fraction_read(&self) -> f32;
}

/// A buffered part, optionally followed by the rest of a growing recording.
pub struct SliceSource<'a> {
    pcm: Option<&'a [f32]>,
    rest: Option<&'a mut dyn PcmSource>,
}

impl<'a> SliceSource<'a> {
    pub fn new(pcm: &'a [f32]) -> Self {
        Self {
            pcm: Some(pcm),
            rest: None,
        }
    }

    pub fn then(mut self, rest: &'a mut dyn PcmSource) -> Self {
        self.rest = Some(rest);
        self
    }
}

impl PcmSource for SliceSource<'_> {
    fn duration_ms(&self) -> Option<u64> {
        if self.rest.is_some() {
            return None;
        }
        Some(self.pcm?.len() as u64 * 1000 / crate::windows::SAMPLE_RATE as u64)
    }

    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, EngineError> {
        if let Some(pcm) = self.pcm.take() {
            out.extend_from_slice(pcm);
            return Ok(self.rest.is_some());
        }
        match self.rest.as_mut() {
            Some(rest) => rest.read(out),
            None => Ok(false),
        }
    }

    fn fraction_read(&self) -> f32 {
        if self.pcm.is_some() {
            return 0.0;
        }
        self.rest.as_ref().map_or(1.0, |rest| rest.fraction_read())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// The model file could not be opened or is not a whisper model.
    LoadFailed(String),
    /// The CPU lacks an instruction set the build needs, for example `AVX2`. This is a load
    /// failure whose reason is `cpu`, so the UI can say the processor is not supported.
    UnsupportedCpu(&'static str),
    /// The job was stopped through its [`CancelFlag`].
    Cancelled,
    /// The language code is not one the model knows.
    BadLanguage(String),
    /// The audio has no samples.
    NoAudio,
    /// Translate was asked of a model without the task: English-only Whisper, Whisper Turbo,
    /// or Parakeet.
    TranslateUnsupported,
    /// The imported file could not be decoded while it was transcribed. `code` is an `IMPORT_`
    /// code and `text` a sentence for the user.
    Decode { code: &'static str, text: String },
    /// whisper failed while running the job.
    Failed(String),
}

impl EngineError {
    /// The stable code the UI matches on. A cancel is not an error and has none.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::LoadFailed(_) | Self::UnsupportedCpu(_) => Some("ENGINE_LOAD_FAILED"),
            Self::Cancelled => None,
            Self::BadLanguage(_) => Some("ENGINE_BAD_LANGUAGE"),
            Self::NoAudio => Some("ENGINE_NO_SPEECH"),
            Self::TranslateUnsupported => Some(error::ENGINE_TRANSLATE_UNSUPPORTED),
            Self::Decode { code, .. } => Some(code),
            Self::Failed(_) => Some("ENGINE_CRASHED"),
        }
    }

    /// A stable word for why the error happened, when the code alone is not enough.
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::UnsupportedCpu(_) => Some(hushpen_core::protocol::REASON_CPU),
            _ => None,
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LoadFailed(detail) => write!(f, "model load failed: {detail}"),
            Self::UnsupportedCpu(feature) => {
                write!(f, "this CPU lacks {feature}, which the speech engine needs")
            }
            Self::Cancelled => f.write_str("job cancelled"),
            Self::BadLanguage(code) => write!(f, "language code the model does not know: {code}"),
            Self::NoAudio => f.write_str("no audio samples"),
            Self::TranslateUnsupported => f.write_str("this model cannot translate"),
            Self::Decode { text, .. } => f.write_str(text),
            Self::Failed(detail) => write!(f, "transcription failed: {detail}"),
        }
    }
}

impl std::error::Error for EngineError {}

/// A speech recognizer that holds one loaded model.
pub trait AsrEngine {
    fn prepare_auto_language(&mut self) {}

    /// Drop temporary workspaces between jobs, retaining the loaded model.
    #[cfg(target_os = "macos")]
    fn release_scratch(&mut self) {}

    /// Restore any released decoder state before waiting for the first samples.
    #[cfg(target_os = "macos")]
    fn prepare_live(&mut self) -> Result<(), EngineError> {
        Ok(())
    }

    /// Called only as new samples arrive from an open microphone.
    fn microphone_tick(&self) -> Option<Box<dyn FnMut()>> {
        None
    }

    /// True when the model runs on the GPU.
    fn gpu_in_use(&self) -> bool;

    /// Decode a growing microphone recording and report its current text after each change.
    /// Models without their own live decoder transcribe it eagerly: each part that ends in a
    /// pause is done while the user still talks (see `eager`).
    fn transcribe_live(
        &mut self,
        source: &mut dyn PcmSource,
        options: &TranscribeOptions,
        cancel: &CancelFlag,
        partial: &mut dyn FnMut(&str),
    ) -> Result<Transcript, EngineError> {
        #[cfg(target_os = "macos")]
        if !cancel.is_cancelled() {
            self.prepare_live()?;
        }
        let (min_part, started) = (self.eager_min_part(), std::time::Instant::now());
        let Some(mut detector) = crate::eager::silero(self.detector()) else {
            return self.transcribe_stream(source, options, cancel, &mut |_| {});
        };
        crate::eager::transcribe(
            source,
            options,
            cancel,
            partial,
            detector.as_mut(),
            &mut |part, options| self.transcribe_stream(part, options, cancel, &mut |_| {}),
            &mut |_| {},
            min_part,
            &|| started.elapsed(),
        )
    }

    /// The speech detector file this engine was loaded with, so eager dictation cuts with the
    /// same one. `None` uses the bundled detector.
    fn detector(&self) -> Option<&str> {
        None
    }

    /// The shortest part eager dictation cuts, in 16 kHz samples.
    fn eager_min_part(&self) -> usize {
        crate::eager::MIN_PART
    }

    /// Transcribe 16 kHz mono `f32` samples as `source` gives them. Setting `cancel` makes this
    /// return [`EngineError::Cancelled`] within milliseconds. `progress` hears how far the job
    /// is, from 0 to 1, each time a window of the input is done.
    fn transcribe_stream(
        &mut self,
        source: &mut dyn PcmSource,
        options: &TranscribeOptions,
        cancel: &CancelFlag,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Transcript, EngineError>;

    /// Hands the pages of the model's weights to the system and returns how many bytes it
    /// advised. The model keeps working: the next job reads the pages back. An engine that
    /// cannot do this advises nothing.
    fn page_out(&mut self) -> std::io::Result<u64> {
        Ok(0)
    }

    /// Reads the weights of an engine that only maps its model file into memory, so the first
    /// dictation does not wait for the storage. An engine that holds them already does nothing.
    fn page_in(&self) {}

    /// Runs a short sound through the whole model, so the driver compiles its shaders at the
    /// load and not in the first dictation. An error means that this device cannot run it.
    fn warm_up(&mut self) -> Result<(), EngineError> {
        self.transcribe(&warm_up_sound(), &Default::default(), &CancelFlag::new())
            .map(|_| ())
    }

    /// [`AsrEngine::transcribe_stream`] over one buffer, such as a dictation.
    fn transcribe(
        &mut self,
        pcm: &[f32],
        options: &TranscribeOptions,
        cancel: &CancelFlag,
    ) -> Result<Transcript, EngineError> {
        self.transcribe_stream(&mut SliceSource::new(pcm), options, cancel, &mut |_| {})
    }
}

/// Two seconds of quiet noise. Pure silence can skip parts of a model.
pub(crate) fn warm_up_sound() -> Vec<f32> {
    let mut seed = 1_u32;
    (0..32_000)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65_536.0 * 0.02 - 0.01
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whisper_dictation_auto_sends_all_supported_preferred_languages() {
        let choose = |model, setting, locales: &[&str]| {
            select_dictation_language(model, setting, || locales.iter().map(|s| s.to_string()))
        };
        let whisper = "base-q5_1";
        assert_eq!(
            choose(whisper, "auto", &["en-IN", "xx-XX", "pt-BR", "nb-NO"]).as_deref(),
            Some("auto:en,pt,no")
        );
        assert_eq!(choose(whisper, "ja", &["en-IN"]).as_deref(), Some("ja"));
        assert_eq!(choose(whisper, "auto", &["xx-XX"]), None);
        let tiny = catalog::SPEECH_TINY;
        assert_eq!(
            choose(tiny, "auto", &["hi-IN", "ru-RU", "en-IN"]).as_deref(),
            Some("auto:ru,en")
        );
        assert_eq!(choose(tiny, "auto", &["hi-IN"]), None);
        assert_eq!(choose(catalog::SPEECH_DEFAULT, "auto", &["en-IN"]), None);
    }

    #[test]
    fn live_auto_fixes_the_language_only_for_one_supported_preference() {
        let choose = |setting, locales: &[&str]| {
            select_live_language(setting, || locales.iter().map(|s| s.to_string()))
        };
        assert_eq!(
            choose("auto", &["en-IN", "en-US", "xx-XX"]).as_deref(),
            Some("en")
        );
        assert_eq!(choose("auto", &["en-IN", "de-DE"]), None);
        assert_eq!(choose("auto", &["ja-JP"]), None);
        assert_eq!(choose("auto", &[]), None);
        assert_eq!(choose("fr", &["en-IN"]).as_deref(), Some("fr"));
    }

    #[test]
    fn cancel_flag_clones_share_state() {
        let flag = CancelFlag::new();
        let other = flag.clone();
        assert!(!other.is_cancelled());
        flag.cancel();
        assert!(other.is_cancelled());
    }

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(EngineError::Cancelled.code(), None);
        assert_eq!(
            EngineError::LoadFailed("x".into()).code(),
            Some("ENGINE_LOAD_FAILED")
        );
        assert_eq!(
            EngineError::BadLanguage("xx".into()).code(),
            Some("ENGINE_BAD_LANGUAGE")
        );
    }
}
