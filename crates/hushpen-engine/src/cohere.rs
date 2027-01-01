//! Cohere Transcribe 2 and 2 Nano through CrispASR's cohere_v2 runtime on Hushpen's ggml.

use crate::asr::{
    AsrEngine, CancelFlag, EngineError, LoadOptions, PcmSource, Segment, TranscribeOptions,
    Transcript,
};
use crate::windows::{self, Windows};
use std::ffi::{CStr, CString};
use std::ops::Range;
use std::path::Path;
use std::ptr::NonNull;
use whisper_rs_sys as ffi;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod nano;

/// True for the Cohere Transcribe 2 GGUF files in the catalog.
pub(crate) fn is_cohere(model: &Path) -> bool {
    model
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("cohere-transcribe-2"))
}

pub(crate) enum Cohere {
    Standard(Standard),
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    Nano(nano::Nano),
}

pub(crate) struct Standard {
    model: NonNull<ffi::hushpen_cohere_model>,
    weights: Vec<Range<usize>>,
}

impl Cohere {
    pub fn load(path: &Path, options: LoadOptions) -> Result<Self, EngineError> {
        if let Some(feature) = crate::cpu::missing_cpu_feature() {
            return Err(EngineError::UnsupportedCpu(feature));
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if nano::eligible(path, options.gpu) {
            match nano::Nano::load(path, options) {
                Ok(engine) => return Ok(Self::Nano(engine)),
                Err(err) => {
                    eprintln!("engine: Nano Metal load failed ({err}), using standard engine")
                }
            }
        }
        Standard::load(path, options).map(Self::Standard)
    }
}

impl Standard {
    fn load(path: &Path, options: LoadOptions) -> Result<Self, EngineError> {
        let name = path
            .to_str()
            .and_then(|s| CString::new(s).ok())
            .ok_or_else(|| EngineError::LoadFailed("invalid model path".into()))?;
        let threads = i32::try_from(options.threads.max(1)).unwrap_or(i32::MAX);
        // SAFETY: the path lives through load. Only this struct owns the returned model.
        let (ptr, weights) = crate::pageout::track(path, || unsafe {
            ffi::hushpen_cohere_load(name.as_ptr(), options.gpu, threads)
        });
        let model = NonNull::new(ptr).ok_or_else(|| EngineError::LoadFailed(last_error()))?;
        let engine = Self { model, weights };
        if !engine.gpu() {
            crate::pageout::read_ahead(path);
        }
        Ok(engine)
    }

    fn gpu(&self) -> bool {
        // SAFETY: the handle is live for the duration of this call.
        unsafe { ffi::hushpen_cohere_gpu(self.model.as_ptr()) }
    }
}

impl Cohere {
    fn language(&self, options: &TranscribeOptions) -> Result<CString, EngineError> {
        if options.translate {
            return Err(EngineError::TranslateUnsupported);
        }
        let code = options.language.as_deref().unwrap_or("auto");
        let lang = CString::new(code).map_err(|_| EngineError::BadLanguage(code.into()))?;
        let supported = match self {
            // SAFETY: the model and the language string are live for the call.
            Self::Standard(engine) => unsafe {
                ffi::hushpen_cohere_supports(engine.model.as_ptr(), lang.as_ptr())
            },
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::Nano(_) => {
                matches!(code, "" | "auto")
                    || hushpen_core::catalog::COHERE_LANGUAGES.contains(&code)
            }
        };
        if !supported {
            return Err(EngineError::BadLanguage(code.into()));
        }
        Ok(lang)
    }
}

impl Drop for Standard {
    fn drop(&mut self) {
        // SAFETY: all calls finish before this owner is dropped.
        unsafe { ffi::hushpen_cohere_free(self.model.as_ptr()) };
    }
}

fn last_error() -> String {
    // SAFETY: the runtime owns this thread's nul-terminated error until the next native call.
    let ptr = unsafe { ffi::hushpen_cohere_error() };
    if ptr.is_null() {
        return "Cohere Transcribe returned no error detail".into();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

/// The text and the timed words of one window, from the runtime's JSON.
fn parse(json: &str, samples: usize) -> Result<(String, Vec<Segment>), EngineError> {
    let data: serde_json::Value =
        serde_json::from_str(json).map_err(|e| EngineError::Failed(e.to_string()))?;
    let malformed = || EngineError::Failed("invalid transcript from Cohere Transcribe".into());
    let text = data["text"]
        .as_str()
        .ok_or_else(malformed)?
        .trim()
        .to_owned();
    let mut words = Vec::new();
    let space = if data["compact"] == true { "" } else { " " };
    for word in data["words"].as_array().ok_or_else(malformed)? {
        let start = word["start"].as_f64().ok_or_else(malformed)?;
        let end = word["end"].as_f64().ok_or_else(malformed)?;
        let word = word["word"]
            .as_str()
            .or_else(|| word["chunk"].as_str())
            .ok_or_else(malformed)?;
        words.push(Segment {
            start_ms: (start * 1000.0).round() as u64,
            end_ms: (end * 1000.0).round() as u64,
            text: format!("{space}{}", word.trim()),
        });
    }
    // Older helpers may have returned text without any alignment at all.
    if words.is_empty() && !text.is_empty() {
        words.push(Segment {
            start_ms: 0,
            end_ms: (samples * 1000 / windows::SAMPLE_RATE) as u64,
            text: format!("{space}{text}"),
        });
    }
    Ok((text, words))
}

fn validate_samples(pcm: &[f32]) -> Result<(), EngineError> {
    if pcm.iter().any(|sample| !sample.is_finite()) {
        return Err(EngineError::Failed("non-finite Cohere audio sample".into()));
    }
    Ok(())
}

impl AsrEngine for Cohere {
    #[cfg(target_os = "macos")]
    fn release_scratch(&mut self) {
        match self {
            Self::Standard(engine) => {
                // SAFETY: the last call has ended and this model has one owner.
                unsafe { ffi::hushpen_cohere_release_scratch(engine.model.as_ptr()) };
            }
            #[cfg(target_arch = "aarch64")]
            Self::Nano(_) => {}
        }
    }

    fn microphone_tick(&self) -> Option<Box<dyn FnMut()>> {
        match self {
            Self::Standard(_) => None,
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::Nano(engine) => Some(engine.tick()),
        }
    }

    fn gpu_in_use(&self) -> bool {
        match self {
            Self::Standard(engine) => engine.gpu(),
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::Nano(_) => true,
        }
    }

    fn page_out(&mut self) -> std::io::Result<u64> {
        match self {
            Self::Standard(engine) => crate::pageout::page_out(&engine.weights),
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::Nano(_) => Ok(0), // macOS has no MADV_PAGEOUT.
        }
    }

    fn page_in(&self) {
        match self {
            Self::Standard(engine) => crate::pageout::page_in(&engine.weights),
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::Nano(_) => {}
        }
    }

    fn transcribe_stream(
        &mut self,
        source: &mut dyn PcmSource,
        options: &TranscribeOptions,
        cancel: &CancelFlag,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Transcript, EngineError> {
        let lang = self.language(options)?;
        // 2 minute windows keep cancel, progress and memory low (280 s windows that fill the
        // model's 8-piece GPU batch were 9% faster but peaked 340 MB higher). The model splits each
        // window at quiet points into pieces of up to 35 s; the overlap keeps an edge word whole.
        let mut input = match self {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            // Nano returns individual word times for the join at each edge.
            Self::Nano(_) => Windows::sized(source, windows::WINDOW, 4 * windows::SAMPLE_RATE),
            Self::Standard(_) => Windows::new(source),
        };
        let mut segments = windows::Join::default();
        let mut texts = Vec::new();
        while let Some((window, pcm)) = input.next(cancel)? {
            validate_samples(pcm)?;
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            if let Self::Nano(engine) = self {
                match engine.decode(pcm, &lang, cancel) {
                    Ok((text, words)) => {
                        texts.push(text);
                        segments.add(&window, words);
                        progress(input.fraction_read());
                        continue;
                    }
                    Err(_) if cancel.is_cancelled() => return Err(EngineError::Cancelled),
                    Err(err) => {
                        eprintln!(
                            "engine: Nano Metal failed ({err}), retrying window with standard engine"
                        );
                        engine.stop();
                        *self = Self::Standard(Standard::load(&engine.path, engine.options)?);
                    }
                }
            }
            let model = match self {
                Self::Standard(engine) => engine.model,
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                Self::Nano(_) => unreachable!("successful Nano windows continue above"),
            };
            // SAFETY: the bounded window, language, cancel flag, and exclusive model are live
            // throughout.
            let ptr = unsafe {
                ffi::hushpen_cohere_transcribe(
                    model.as_ptr(),
                    pcm.as_ptr(),
                    pcm.len() as i32,
                    lang.as_ptr(),
                    Some(crate::parakeet::abort_requested),
                    std::sync::Arc::as_ptr(cancel.as_atomic()).cast_mut().cast(),
                )
            };
            // A cancel ends the call with no result.
            if cancel.is_cancelled() {
                return Err(EngineError::Cancelled);
            }
            if ptr.is_null() {
                return Err(EngineError::Failed(last_error()));
            }
            // SAFETY: the result is nul-terminated and owned by the model until the next call.
            let json = unsafe { CStr::from_ptr(ptr) }.to_string_lossy();
            let (text, words) = parse(&json, pcm.len())?;
            texts.push(text);
            segments.add(&window, words);
            progress(input.fraction_read());
        }
        if texts.is_empty() {
            return Err(EngineError::NoAudio);
        }
        let segments = windows::clip_to_audio(segments.into_segments(), input.audio_len());
        // One window keeps the model's own text with its punctuation; longer audio joins the
        // words each window owns, so the overlap is not written twice.
        let text = if texts.len() == 1 {
            texts.remove(0)
        } else {
            segments
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>()
                .trim()
                .to_owned()
        };
        Ok(Transcript {
            text,
            language: options
                .language
                .clone()
                .filter(|s| s != "auto")
                .unwrap_or_else(|| "und".into()),
            segments,
        })
    }
}

#[cfg(test)]
#[path = "../nano/staging.rs"]
mod staging;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_cohere_files_by_name() {
        assert!(is_cohere(Path::new(
            "/m/cohere-transcribe-2-nano-q8_0.gguf"
        )));
        assert!(is_cohere(Path::new("cohere-transcribe-2-q4_k.gguf")));
        assert!(!is_cohere(Path::new("ggml-parakeet-tdt-0.6b-v3-q4_k.bin")));
    }

    #[test]
    fn parses_text_and_timed_words() {
        let (text, words) = parse(
            r#"{"text":" Hi there.","words":[{"word":"Hi","start":0.1,"end":0.3}]}"#,
            16000,
        )
        .unwrap();
        assert_eq!(text, "Hi there.");
        assert_eq!(words[0].start_ms, 100);
        assert_eq!(words[0].text, " Hi");
        assert!(parse(r#"{"text":1}"#, 16000).is_err());
    }

    #[test]
    fn rejects_nonfinite_audio_before_either_decoder() {
        for sample in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(validate_samples(&[0.0, sample]).is_err());
        }
        assert!(validate_samples(&[-1.0, 0.0, 1.0]).is_ok());
    }

    #[test]
    fn standard_and_nano_keep_untimed_chunks_between_timed_windows() {
        let mut join = windows::Join::default();
        let rate = windows::SAMPLE_RATE;
        let responses = [
            r#"{"text":"first","words":[{"word":"first","start":1,"end":2}]}"#,
            r#"{"text":"middle stays here","words":[{"word":"middle","start":7,"end":8},{"chunk":"stays here","start":8,"end":33}]}"#,
            r#"{"text":"whole window","words":[]}"#,
            r#"{"text":"last","words":[{"word":"last","start":10,"end":11}]}"#,
        ];
        for (i, json) in responses.iter().enumerate() {
            let start = i * 110 * rate;
            let window = windows::Window {
                start,
                end: start + 120 * rate,
                keep_from: start + 5 * rate,
                keep_to: start + 115 * rate,
            };
            join.add(&window, parse(json, 120 * rate).unwrap().1);
        }
        let segments = join.into_segments();
        assert_eq!(
            segments.iter().map(|s| s.text.as_str()).collect::<String>(),
            " first middle stays here whole window last"
        );
        assert_eq!(segments[2].start_ms, 118_000);
    }
}
