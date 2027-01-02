//! Telegram's TinyASR through its own Rust runtime (`vendor/tinyasr`), on the CPU.
//!
//! One model file is a pack for a few languages, and the recognizer works in exactly one of them.
//! A fixed language is used as is. For Auto, the small language detector picks among the languages
//! of the pack, so a pack of one language never runs it.

use crate::asr::{
    AsrEngine, CancelFlag, EngineError, LoadOptions, PcmSource, Segment, TranscribeOptions,
    Transcript,
};
use crate::windows::{self, Windows};
use flate2::read::GzDecoder;
use hushpen_core::language;
use std::cell::{Cell, OnceCell};
use std::io::Read;
use std::path::Path;
use tinyasr::{DEFAULT_BEAM, Files, Models, Transcription, lid};

/// Silero VAD in the ONNX form the runtime reads. The ggml copy the other models use has other
/// tensor names and layouts.
const DETECTOR: &[u8] = include_bytes!("../../../assets/tinyasr/silero_vad.onnx.gz");
const LANGUAGE_DETECTOR: &[u8] = include_bytes!("../../../assets/tinyasr/tinylid.bin.gz");

/// An unpacked model is about 46 MB. A file that grows past this is not one.
const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

/// More threads do not make a dictation faster: the steps of the model are small.
const MAX_THREADS: usize = 4;

/// Silence put before the audio. Without it, the model can miss the first word of a recording that
/// starts with speech, as a dictation often does.
const LEAD_SECONDS: f32 = 0.5;

/// How sure the language detector must be to leave the languages the user prefers.
const SURE: f32 = 0.9;

/// True for the TinyASR packs in the catalog.
pub(crate) fn is_tiny_asr(model: &Path) -> bool {
    model
        .file_name()
        .is_some_and(|name| name.to_string_lossy().ends_with(".tzf.gz"))
}

type Detector = Result<lid::Model, EngineError>;

pub(crate) struct TinyAsr {
    models: Models,
    /// Hushpen's code of each language of the pack, with the code the pack gives it.
    languages: Vec<(String, String)>,
    /// Fixed-language requests and single-language packs never need this.
    detector: OnceCell<Detector>,
    preparing: Cell<Option<std::thread::JoinHandle<Detector>>>,
}

impl TinyAsr {
    pub fn load(path: &Path, options: LoadOptions) -> Result<Self, EngineError> {
        if let Some(feature) = crate::cpu::missing_cpu_feature() {
            return Err(EngineError::UnsupportedCpu(feature));
        }
        let file = std::fs::File::open(path)
            .map_err(|error| EngineError::LoadFailed(error.to_string()))?;
        let mut models = load_models(file)?;
        let threads = options.threads.clamp(1, MAX_THREADS);
        models.set_threads(threads);
        let languages = languages(&models.langs());
        Ok(Self {
            models,
            languages,
            detector: OnceCell::new(),
            preparing: Cell::new(None),
        })
    }

    fn load_detector() -> Result<lid::Model, EngineError> {
        lid::Model::from_bytes(&unpack(LANGUAGE_DETECTOR)?)
            .map_err(|error| EngineError::LoadFailed(error.to_owned()))
    }

    fn detector(&self) -> Result<&lid::Model, EngineError> {
        self.detector
            .get_or_init(|| {
                let mut detector = self
                    .preparing
                    .take()
                    .and_then(|job| job.join().ok())
                    .unwrap_or_else(Self::load_detector)?;
                detector.share_resources(&self.models);
                Ok(detector)
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// The language to recognize `pcm` in, as Hushpen's code and the pack's. `None`: no speech.
    fn choose(&self, pcm: &[f32], setting: &str) -> Result<Option<&(String, String)>, EngineError> {
        let preferred = match language::auto_preferences(setting) {
            Some(codes) => codes,
            None if setting == language::AUTO => "",
            None => {
                return self
                    .languages
                    .iter()
                    .find(|(code, _)| code == setting)
                    .map(Some)
                    .ok_or_else(|| EngineError::BadLanguage(setting.to_owned()));
            }
        };
        if self.languages.len() == 1 {
            return Ok(self.languages.first());
        }
        let detector = self.detector()?;
        let among = |candidates: &[&str]| {
            let (heard, sure) = detector.detect(pcm, candidates)?;
            let entry = self.languages.iter().find(|(_, own)| *own == heard)?;
            Some((entry, sure))
        };
        let all: Vec<&str> = self.languages.iter().map(|(_, own)| own.as_str()).collect();
        let Some((heard, sure)) = among(&all) else {
            return Ok(None);
        };
        let preferred: Vec<&str> = self
            .languages
            .iter()
            .filter(|(code, _)| preferred.split(',').any(|wanted| wanted == code))
            .map(|(_, own)| own.as_str())
            .collect();
        if preferred.is_empty() || preferred.contains(&heard.1.as_str()) || sure >= SURE {
            return Ok(Some(heard));
        }
        Ok(among(&preferred).map(|(entry, _)| entry))
    }

    fn recognize(
        &self,
        pcm: &[f32],
        language: &str,
        cancel: &CancelFlag,
    ) -> Result<Vec<Segment>, EngineError> {
        let mut job = Transcription::new(&self.models, language, DEFAULT_BEAM)
            .map_err(EngineError::Failed)?;
        job.push(&[0.0; (LEAD_SECONDS * 16_000.0) as usize]);
        // A complete 120 s window preserves the leading silence and the
        // end-of-turn context across sentence boundaries.
        job.push(pcm);
        job.finish();
        let mut words = Vec::new();
        loop {
            if cancel.is_cancelled() {
                return Err(EngineError::Cancelled);
            }
            // Each step decodes one sentence, at most 20 s of audio.
            let Some(piece) = job.next() else {
                return Ok(words);
            };
            words.extend(piece.into_iter().map(|word| Segment {
                start_ms: milliseconds(word.start - LEAD_SECONDS),
                end_ms: milliseconds(word.end - LEAD_SECONDS),
                // Chinese characters and Khmer syllables follow each other without a space.
                text: if word.join {
                    word.text
                } else {
                    format!(" {}", word.text)
                },
            }));
        }
    }
}

impl AsrEngine for TinyAsr {
    fn prepare_auto_language(&mut self) {
        if self.languages.len() > 1
            && self.detector.get().is_none()
            && self.preparing.get_mut().is_none()
        {
            *self.preparing.get_mut() = std::thread::Builder::new()
                .name("tinyasr-language".into())
                .spawn(Self::load_detector)
                .ok();
        }
    }

    fn gpu_in_use(&self) -> bool {
        false
    }

    fn transcribe_stream(
        &mut self,
        source: &mut dyn PcmSource,
        options: &TranscribeOptions,
        cancel: &CancelFlag,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Transcript, EngineError> {
        if options.translate {
            return Err(EngineError::TranslateUnsupported);
        }
        let setting = options.language.as_deref().unwrap_or(language::AUTO);
        let mut input = Windows::new(source);
        let mut segments = windows::Join::default();
        let mut spoken: Option<&str> = None;
        let mut leveler = crate::vad::Leveler::default();
        while let Some((window, pcm)) = input.next(cancel)? {
            let pcm = leveler.apply(pcm);
            if let Some((code, own)) = self.choose(pcm, setting)? {
                spoken.get_or_insert(code);
                segments.add(&window, self.recognize(pcm, own, cancel)?);
            }
            let last = window.keep_to == usize::MAX;
            progress(if last { 1.0 } else { input.fraction_read() });
        }
        let segments = windows::clip_to_audio(segments.into_segments(), input.audio_len());
        let text = segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<String>()
            .trim()
            .to_owned();
        Ok(Transcript {
            text,
            language: spoken.unwrap_or("und").to_owned(),
            segments,
        })
    }
}

fn milliseconds(seconds: f32) -> u64 {
    (seconds.max(0.0) * 1000.0).round() as u64
}

fn load_models(file: std::fs::File) -> Result<Models, EngineError> {
    // The pack is gzip. Inflate directly into a demand-paged mapping on
    // macOS so dropping it releases the unpacked bytes after packing.
    #[cfg(target_os = "macos")]
    let mut mapping = memmap2::MmapMut::map_anon(MAX_UNPACKED as usize + 1)
        .map_err(|e| EngineError::LoadFailed(e.to_string()))?;
    #[cfg(target_os = "macos")]
    let asr = {
        let n = inflate(file, &mut &mut mapping[..])?;
        &mapping[..n]
    };
    #[cfg(not(target_os = "macos"))]
    let asr = &unpack(file)?;
    Models::load(Files {
        asr,
        vad: &unpack(DETECTOR)?,
    })
    .map_err(|error| EngineError::LoadFailed(error.to_owned()))
}

fn unpack(input: impl Read) -> Result<Vec<u8>, EngineError> {
    let mut bytes = Vec::new();
    inflate(input, &mut bytes)?;
    Ok(bytes)
}

fn inflate(input: impl Read, output: &mut impl std::io::Write) -> Result<usize, EngineError> {
    let n = std::io::copy(&mut GzDecoder::new(input).take(MAX_UNPACKED + 1), output)
        .map_err(|error| EngineError::LoadFailed(error.to_string()))?;
    if n > MAX_UNPACKED {
        return Err(EngineError::LoadFailed(
            "the model file is too large".into(),
        ));
    }
    Ok(n as usize)
}

/// Pairs each language of a pack with Hushpen's code. A language with several spellings, such as
/// Latin and Cyrillic Uzbek, counts once, in the spelling the pack lists first.
fn languages(own: &[&str]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for own in own {
        let base = own.split(['-', '_']).next().unwrap_or(own);
        let code = match own.to_ascii_lowercase().as_str() {
            "no-nynorsk" => "nn".to_owned(),
            _ => base.to_ascii_lowercase(),
        };
        if language::name(&code).is_some() && pairs.iter().all(|(known, _)| *known != code) {
            pairs.push((code, (*own).to_owned()));
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires HUSHPEN_MEM_MODEL pointing to the English TinyASR pack"]
    fn only_multilingual_auto_prepares_one_detector() {
        let file = std::env::var_os("HUSHPEN_MEM_MODEL").unwrap();
        let mut engine = TinyAsr::load(
            Path::new(&file),
            LoadOptions {
                gpu: false,
                threads: 4,
            },
        )
        .unwrap();
        assert!(engine.choose(&[], "en").unwrap().is_some());
        assert!(engine.detector.get().is_none());
        assert!(engine.preparing.get_mut().is_none());
        let languages = engine.languages.clone();
        engine.languages.truncate(1);
        engine.prepare_auto_language();
        assert!(engine.preparing.get_mut().is_none());
        engine.languages = languages;
        engine.prepare_auto_language();
        let id = engine.preparing.get_mut().as_ref().unwrap().thread().id();
        engine.prepare_auto_language();
        assert_eq!(
            engine.preparing.get_mut().as_ref().unwrap().thread().id(),
            id
        );
        assert!(engine.detector().unwrap().has_vad());
        engine.prepare_auto_language();
        assert!(engine.preparing.get_mut().is_none());
    }

    #[test]
    fn only_tinyasr_files_use_this_engine() {
        assert!(is_tiny_asr(Path::new("/m/en-ru-uk.tzf.gz")));
        assert!(!is_tiny_asr(Path::new("/m/ggml-base-q5_1.bin")));
    }

    #[test]
    fn pack_codes_become_hushpen_codes_once_each() {
        let pair = |code: &str, own: &str| (code.to_owned(), own.to_owned());
        assert_eq!(
            languages(&["no-Bokmål", "no-Nynorsk", "uz-Latn", "uz-Cyrl", "ku-Sorani"]),
            [
                pair("no", "no-Bokmål"),
                pair("nn", "no-Nynorsk"),
                pair("uz", "uz-Latn")
            ]
        );
    }

    #[test]
    fn a_damaged_file_is_a_load_failure() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("en-ru-uk.tzf.gz");
        std::fs::write(&path, b"not gzip").unwrap();
        let options = LoadOptions {
            gpu: false,
            threads: 2,
        };
        assert!(matches!(
            TinyAsr::load(&path, options),
            Err(EngineError::LoadFailed(_))
        ));
    }

    /// `HUSHPEN_TINYASR_DIR` is a folder with every pack of the catalog.
    #[test]
    #[ignore = "needs the 1.2 GB of TinyASR packs"]
    fn every_catalog_pack_loads_and_has_the_languages_the_catalog_lists() {
        let folder = std::path::PathBuf::from(std::env::var_os("HUSHPEN_TINYASR_DIR").unwrap());
        let mut problems = Vec::new();
        for entry in &hushpen_core::catalog::embedded().whisper {
            let hushpen_core::catalog::Languages::TinyAsr(codes) = entry.languages else {
                continue;
            };
            let options = LoadOptions {
                gpu: false,
                threads: 4,
            };
            let engine = TinyAsr::load(&folder.join(&entry.files[0].file), options).unwrap();
            let own = engine.models.langs();
            for code in codes {
                let Some((_, tag)) = engine.languages.iter().find(|(known, _)| known == code)
                else {
                    problems.push(format!("{}: {code} is not in {own:?}", entry.id));
                    continue;
                };
                let base = |tag: &str| tag.split(['-', '_']).next().unwrap().to_lowercase();
                if engine.languages.len() > 1 && {
                    let detector = engine.detector().unwrap();
                    let heard = detector.languages();
                    !heard.iter().any(|heard| base(heard) == base(tag))
                } {
                    problems.push(format!("{}: the detector does not know {tag}", entry.id));
                }
            }
            println!("{} {own:?}", entry.id);
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
