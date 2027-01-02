//! The whisper.cpp implementation of [`AsrEngine`].
//!
//! Cancel uses the raw abort callback. `FullParams::set_abort_callback_safe` in whisper-rs
//! 0.16.0 casts its boxed closure to the wrong type, so it reads garbage and `full()` aborts
//! at once. The flag below is an `AtomicBool` that the C callback reads directly.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use hushpen_core::language;
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
    get_lang_id, get_lang_str,
};
use whisper_rs_sys::{whisper_context, whisper_set_language_selector, whisper_state};

use crate::asr::{
    AsrEngine, CancelFlag, EngineError, LoadOptions, PcmSource, Segment, TranscribeOptions,
    Transcript,
};
use crate::windows::{self, Windows};

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
unsafe extern "C" {
    fn hushpen_turbo_headroom() -> bool;
    fn hushpen_turbo_pair(enabled: bool);
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn paired<T>(run: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            // SAFETY: only the calling thread's decoder flag changes.
            unsafe { hushpen_turbo_pair(false) };
        }
    }
    let _reset = Reset;
    // SAFETY: both workers have the same model, job and cancellation flag.
    unsafe { hushpen_turbo_pair(true) };
    run()
}

extern "C" fn abort_requested(user_data: *mut c_void) -> bool {
    // SAFETY: `user_data` is the `AtomicBool` of a `CancelFlag` that outlives the `full()` call.
    unsafe { (*(user_data as *const AtomicBool)).load(Ordering::Relaxed) }
}

// On Whisper Base, English scored at least 6.1% for the accent errors and under 2% for Hindi.
const MIN_PREFERRED_LANGUAGE_PROBABILITY: f32 = 0.05;

fn choose_auto_language(detected: i32, probs: &[f32], preferred: &[i32]) -> i32 {
    if preferred.contains(&detected) {
        return detected;
    }
    preferred
        .iter()
        .rev()
        .filter_map(|&id| probs.get(id as usize).map(|&score| (id, score)))
        .filter(|&(_, score)| score > MIN_PREFERRED_LANGUAGE_PROBABILITY)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(detected, |(id, _)| id)
}

struct LanguageSelection<'a> {
    preferred: &'a [i32],
    installed: bool,
}

extern "C" fn install_language_selector(
    _context: *mut whisper_context,
    state: *mut whisper_state,
    data: *mut c_void,
) -> bool {
    // SAFETY: this callback only runs inside the full() call that borrows this selection.
    let selection = unsafe { &mut *data.cast::<LanguageSelection<'_>>() };
    if !std::mem::replace(&mut selection.installed, true) {
        // SAFETY: Whisper clears the selector before running detection in this call.
        unsafe { whisper_set_language_selector(state, Some(select_language), data) };
    }
    true
}

extern "C" fn select_language(
    detected: i32,
    probs: *const f32,
    len: i32,
    data: *mut c_void,
) -> i32 {
    // SAFETY: Whisper passes its live probability array and the selection installed above.
    let probs = unsafe { std::slice::from_raw_parts(probs, len as usize) };
    let selection = unsafe { &*data.cast::<LanguageSelection<'_>>() };
    choose_auto_language(detected, probs, selection.preferred)
}

extern "C" fn native_log(
    level: whisper_rs_sys::ggml_log_level,
    text: *const std::ffi::c_char,
    _user_data: *mut c_void,
) {
    // Debug builds of whisper.cpp print every decoded token at DEBUG level, which is transcript
    // text. Only warnings and errors may reach stderr, and so engine.log.
    if text.is_null()
        || !(level == whisper_rs_sys::ggml_log_level_GGML_LOG_LEVEL_WARN
            || level == whisper_rs_sys::ggml_log_level_GGML_LOG_LEVEL_ERROR)
    {
        return;
    }
    // SAFETY: whisper.cpp passes a NUL-terminated string that lives for this call.
    let text = unsafe { std::ffi::CStr::from_ptr(text) };
    eprint!("{}", text.to_string_lossy());
}

/// Routes whisper.cpp, Parakeet, and ggml logging through a filter that drops everything below
/// a warning. Call it once in the engine child before any model loads.
pub fn quiet_native_logs() {
    // SAFETY: `native_log` is a plain function that ignores its user data.
    unsafe {
        whisper_rs_sys::whisper_log_set(Some(native_log), std::ptr::null_mut());
        whisper_rs_sys::parakeet_log_set(Some(native_log), std::ptr::null_mut());
        whisper_rs_sys::ggml_log_set(Some(native_log), std::ptr::null_mut());
    }
}

/// The whisper.cpp version string the fork was built from, for example `1.9.4`.
pub fn whisper_cpp_version() -> &'static str {
    whisper_rs::get_whisper_version()
}

pub(crate) fn gpu_backend_present() -> bool {
    // An APU such as Vega 8 registers as an integrated GPU, and whisper.cpp uses it too.
    [
        whisper_rs_sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_GPU,
        whisper_rs_sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_IGPU,
    ]
    .into_iter()
    // SAFETY: a pure lookup in the ggml backend registry.
    .any(|kind| unsafe { !whisper_rs_sys::ggml_backend_dev_by_type(kind).is_null() })
}

/// One model held in memory. Keep it alive between jobs so dictation stays warm.
pub struct WhisperEngine {
    // The state keeps its own `Arc` of the context in whisper-rs; `_context` only names the owner.
    state: Option<WhisperState>,
    _context: WhisperContext,
    threads: usize,
    gpu: bool,
    multilingual: bool,
    turbo: bool,
    vad_model: String,
    /// The mappings that hold the weights, for a page-out. Empty where none is possible.
    weights: Vec<std::ops::Range<usize>>,
}

impl WhisperEngine {
    fn primary_state<'a>(
        context: &WhisperContext,
        slot: &'a mut Option<WhisperState>,
    ) -> Result<&'a mut WhisperState, EngineError> {
        match slot {
            Some(state) => Ok(state),
            slot @ None => Ok(slot.insert(
                context
                    .create_state()
                    .map_err(|err| EngineError::Failed(err.to_string()))?,
            )),
        }
    }

    pub fn load(model: &Path, options: LoadOptions) -> Result<Self, EngineError> {
        Self::load_using_detector(model, options, None)
    }

    pub fn load_with_detector(
        model: &Path,
        options: LoadOptions,
        detector: &Path,
    ) -> Result<Self, EngineError> {
        Self::load_using_detector(model, options, Some(detector))
    }

    fn load_using_detector(
        model: &Path,
        options: LoadOptions,
        detector: Option<&Path>,
    ) -> Result<Self, EngineError> {
        if let Some(feature) = crate::cpu::missing_cpu_feature() {
            return Err(EngineError::UnsupportedCpu(feature));
        }
        let path = model
            .to_str()
            .ok_or_else(|| EngineError::LoadFailed("model path is not valid UTF-8".into()))?;
        let mut params = WhisperContextParameters::default();
        params.use_gpu(options.gpu);
        let (context, weights) =
            crate::pageout::track(model, || WhisperContext::new_with_params(path, params));
        let context = context.map_err(|err| EngineError::LoadFailed(err.to_string()))?;
        let state = context
            .create_state()
            .map_err(|err| EngineError::LoadFailed(err.to_string()))?;
        let vad_model = match detector {
            Some(detector) => crate::vad::explicit_model_path(detector)?,
            None => crate::vad::model_path()?,
        };
        let multilingual = context.is_multilingual();
        Ok(Self {
            state: Some(state),
            multilingual,
            turbo: multilingual && crate::server::model_name(model).contains("turbo"),
            _context: context,
            threads: options.threads.max(1),
            gpu: options.gpu && gpu_backend_present(),
            vad_model,
            weights,
        })
    }
}

impl AsrEngine for WhisperEngine {
    #[cfg(target_os = "macos")]
    fn release_scratch(&mut self) {
        if !self.turbo {
            self.state = None;
        }
    }

    #[cfg(target_os = "macos")]
    fn prepare_live(&mut self) -> Result<(), EngineError> {
        Self::primary_state(&self._context, &mut self.state).map(|_| ())
    }

    fn gpu_in_use(&self) -> bool {
        self.gpu
    }

    fn eager_min_part(&self) -> usize {
        crate::eager::WHISPER_PART
    }

    fn detector(&self) -> Option<&str> {
        Some(&self.vad_model)
    }

    fn page_out(&mut self) -> std::io::Result<u64> {
        crate::pageout::page_out(&self.weights)
    }

    fn transcribe_stream(
        &mut self,
        source: &mut dyn PcmSource,
        options: &TranscribeOptions,
        cancel: &CancelFlag,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Transcript, EngineError> {
        // whisper checks the abort callback only between graph nodes, after the mel spectrogram
        // and the first encoder convolution. That is up to a second on a slow CPU, so a flag
        // that is already set must not reach it.
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let language = options.language.as_deref();
        let preferences = language.and_then(language::auto_preferences);
        let language = language.filter(|&code| code != language::AUTO && preferences.is_none());
        if let Some(code) = language
            // whisper-rs panics on a zero byte, and a paired device can send one.
            && (code.contains('\0') || get_lang_id(code).is_none())
        {
            return Err(EngineError::BadLanguage(code.to_owned()));
        }
        // Turbo and the English-only models were trained without translation.
        if options.translate && (!self.multilingual || self.turbo) {
            return Err(EngineError::TranslateUnsupported);
        }

        // An English-only model always decodes English and reports no usable language id.
        let language = if self.multilingual {
            language
        } else {
            Some("en")
        };
        let preferred: Vec<_> = preferences
            .into_iter()
            .flat_map(|codes| codes.split(','))
            .filter(|code| language::name(code).is_some())
            .filter_map(get_lang_id)
            .collect();

        let primary = Self::primary_state(&self._context, &mut self.state)?;
        let mut segments = windows::Join::default();
        let mut detected = language.map(str::to_owned);
        let mut input = Windows::new(source);
        let mut number = 0;
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let mut second = None;
        while let Some((window, pcm)) = input.next(cancel)? {
            if cancel.is_cancelled() {
                return Err(EngineError::Cancelled);
            }
            number += 1;
            if !(window.start == 0 && window.keep_to == usize::MAX) {
                eprintln!(
                    "engine: window {number} {}..{} s, overlap {} s",
                    window.start / windows::SAMPLE_RATE,
                    window.end / windows::SAMPLE_RATE,
                    windows::OVERLAP / windows::SAMPLE_RATE,
                );
            }
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            if window.keep_to != usize::MAX && detected.is_some() && self.gpu
                && self.turbo
                // SAFETY: reads only host memory statistics.
                && unsafe { hushpen_turbo_headroom() }
            {
                let first = pcm.to_vec();
                // A growing recording reports zero progress. Never wait for a
                // second live window before giving the first one to the decoder.
                let state = if input.fraction_read() == 0.0 {
                    None
                } else {
                    second
                        .get_or_insert_with(|| self._context.create_state().ok())
                        .as_mut()
                };
                let Some(state) = state else {
                    let (found, _) = Self::run_window(
                        primary,
                        (self.threads, &self.vad_model),
                        &first,
                        detected.as_deref(),
                        &preferred,
                        options,
                        cancel,
                    )?;
                    segments.add(&window, found);
                    progress(input.fraction_read());
                    continue;
                };
                let (next_window, next_pcm) = input.next(cancel)?.ok_or(EngineError::NoAudio)?;
                number += 1;
                let lang = detected.as_deref();
                let threads = self.threads;
                let vad = &self.vad_model;
                let pref = &preferred;
                let (a, b) = std::thread::scope(|scope| {
                    let other = scope.spawn(move || {
                        paired(|| {
                            Self::run_window(
                                state,
                                (threads, vad),
                                next_pcm,
                                lang,
                                pref,
                                options,
                                cancel,
                            )
                        })
                    });
                    let a = paired(|| {
                        Self::run_window(
                            primary,
                            (threads, vad),
                            &first,
                            lang,
                            pref,
                            options,
                            cancel,
                        )
                    });
                    (
                        a,
                        other
                            .join()
                            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                    )
                });
                let mut finish = |result: Result<(Vec<Segment>, String), EngineError>,
                                  audio: &[f32]| {
                    if result.is_ok() || cancel.is_cancelled() {
                        return result;
                    }
                    // Retry the same samples with the ordinary single-window graph.
                    Self::run_window(primary, (threads, vad), audio, lang, pref, options, cancel)
                };
                segments.add(&window, finish(a, &first)?.0);
                segments.add(&next_window, finish(b, next_pcm)?.0);
                progress(if next_window.keep_to == usize::MAX {
                    1.0
                } else {
                    input.fraction_read()
                });
                continue;
            }
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            drop(second.take());
            let (found, language_used) = Self::run_window(
                primary,
                (self.threads, &self.vad_model),
                pcm,
                detected.as_deref(),
                &preferred,
                options,
                cancel,
            )?;
            // Later windows reuse the language of the first one instead of detecting again.
            if !found.is_empty() {
                detected.get_or_insert(language_used);
            }
            let last = window.keep_to == usize::MAX;
            segments.add(&window, found);
            progress(if last { 1.0 } else { input.fraction_read() });
        }
        let segments = windows::clip_to_audio(segments.into_segments(), input.audio_len());
        let text = segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<String>()
            .trim()
            .to_owned();
        Ok(Transcript {
            text,
            language: detected.unwrap_or_else(|| "und".to_owned()),
            segments,
        })
    }
}

impl WhisperEngine {
    /// One whisper call. Returns the segments in window time and the language used.
    fn run_window(
        state: &mut WhisperState,
        (threads, vad_model): (usize, &str),
        pcm: &[f32],
        language: Option<&str>,
        preferred: &[i32],
        options: &TranscribeOptions,
        cancel: &CancelFlag,
    ) -> Result<(Vec<Segment>, String), EngineError> {
        let pcm = &crate::vad::even_level(pcm);
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(i32::try_from(threads).unwrap_or(i32::MAX));
        params.set_language(language);
        params.set_translate(options.translate);
        params.set_no_context(true);
        params.set_suppress_nst(true);
        params.set_no_speech_thold(0.6);
        params.set_vad_model_path(Some(vad_model));
        params.set_vad_params(crate::vad::params());
        params.enable_vad(true);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        if let Some(prompt) = options.prompt.as_deref().filter(|p| !p.is_empty()) {
            params.set_initial_prompt(&prompt.replace('\0', " "));
        }
        let mut selection = LanguageSelection {
            preferred,
            installed: false,
        };
        if language.is_none() && !selection.preferred.is_empty() {
            // SAFETY: the synchronous full() call below returns before selection goes out of scope.
            unsafe {
                params.set_start_encoder_callback(Some(install_language_selector));
                params.set_start_encoder_callback_user_data(
                    std::ptr::from_mut(&mut selection).cast(),
                );
            }
        }
        // SAFETY: the pointer is the flag inside `cancel`, which this call borrows until
        // `full()` returns; whisper reads it only during `full()`.
        unsafe {
            params.set_abort_callback(Some(abort_requested));
            params.set_abort_callback_user_data(
                std::sync::Arc::as_ptr(cancel.as_atomic()) as *mut c_void
            );
        }

        let outcome = state.full(params, pcm);
        // An abort surfaces as GenericError(-6) in the encoder or (-9) in the decoder. The
        // flag is the proof that we asked for it, so it decides, whatever code came back.
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        outcome.map_err(|err| EngineError::Failed(err.to_string()))?;

        let mut segments = Vec::new();
        for segment in state.as_iter() {
            let text = segment
                .to_str_lossy()
                .map_err(|err| EngineError::Failed(err.to_string()))?
                .into_owned();
            segments.push(Segment {
                start_ms: centiseconds_to_ms(segment.start_timestamp()),
                end_ms: centiseconds_to_ms(segment.end_timestamp()),
                text,
            });
        }
        let used = match language {
            Some(code) => code.to_owned(),
            None => get_lang_str(state.full_lang_id_from_state())
                .unwrap_or("und")
                .to_owned(),
        };
        Ok((segments, used))
    }
}

fn centiseconds_to_ms(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0).saturating_mul(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    fn load_for_pause(file: &str) -> WhisperEngine {
        let root = std::path::PathBuf::from(std::env::var_os("HUSHPEN_MEM_MODELS").unwrap());
        WhisperEngine::load_with_detector(
            &root.join(file),
            LoadOptions {
                gpu: true,
                threads: 8,
            },
            &root.join("ggml-silero-v5.1.2.bin"),
        )
        .unwrap()
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires HUSHPEN_MEM_MODELS with Whisper Turbo and Small"]
    fn a_pause_keeps_turbo_and_releases_small() {
        let mut turbo = load_for_pause("ggml-large-v3-turbo-q5_0.bin");
        turbo.release_scratch();
        assert!(turbo.state.is_some(), "keep Turbo ready across pauses");
        let translate = TranscribeOptions {
            translate: true,
            ..Default::default()
        };
        assert!(matches!(
            turbo.transcribe(&[], &translate, &CancelFlag::new()),
            Err(EngineError::TranslateUnsupported)
        ));
        drop(turbo);
        let mut small = load_for_pause("ggml-small-q5_1.bin");
        small.release_scratch();
        assert!(small.state.is_none(), "release Small during a long pause");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires HUSHPEN_MEM_MODELS with a Whisper Base model"]
    fn live_restores_released_state_before_the_first_samples() {
        struct ClosedMic;
        impl PcmSource for ClosedMic {
            fn read(&mut self, _: &mut Vec<f32>) -> Result<bool, EngineError> {
                Err(EngineError::Cancelled)
            }
            fn fraction_read(&self) -> f32 {
                0.0
            }
        }

        let mut engine = load_for_pause("ggml-base-q5_1.bin");
        engine.release_scratch();
        assert!(engine.state.is_none());
        let result = engine.transcribe_live(
            &mut ClosedMic,
            &Default::default(),
            &CancelFlag::new(),
            &mut |_| {},
        );
        assert!(matches!(result, Err(EngineError::Cancelled)));
        assert!(
            engine.state.is_some(),
            "restore state before waiting for speech"
        );
    }

    #[cfg(all(target_arch = "aarch64", target_os = "linux"))]
    #[test]
    fn linked_ggml_honors_the_arm_linux_llamafile_setting() {
        // ggml disables this path for custom targets with SVE or i8mm.
        if option_env!("GGML_CPU_ARM_ARCH").is_some() {
            return;
        }
        let expected = match option_env!("GGML_LLAMAFILE") {
            None | Some("ON") => true,
            Some("OFF") => false,
            _ => return, // Other CMake boolean spellings are outside this check.
        };
        // SAFETY: this probe returns a compile-time constant and takes no arguments.
        let enabled = unsafe { whisper_rs_sys::ggml_cpu_has_llamafile() } != 0;
        assert_eq!(enabled, expected, "check the GGML_LLAMAFILE build setting");
    }

    #[test]
    fn auto_prefers_system_languages_when_the_audio_supports_one() {
        let preferred = [0, 1];
        assert_eq!(choose_auto_language(2, &[0.1, 0.2, 0.7], &preferred), 1);
        assert_eq!(choose_auto_language(0, &[0.5, 0.3, 0.2], &preferred), 0);
        assert_eq!(choose_auto_language(2, &[0.03, 0.02, 0.95], &preferred), 2);
        assert_eq!(
            choose_auto_language(2, &[0.005, 0.006, 0.75, 0.239], &preferred),
            2
        );
        assert_eq!(choose_auto_language(2, &[0.1, 0.2, 0.7], &[]), 2);
    }

    #[test]
    fn the_language_picker_list_is_the_list_of_the_linked_whisper() {
        let linked = usize::try_from(whisper_rs::get_lang_max_id() + 1).unwrap();
        assert_eq!(hushpen_core::language::LANGUAGES.len(), linked);
        for (code, _) in hushpen_core::language::LANGUAGES {
            let id = get_lang_id(code).unwrap_or_else(|| panic!("whisper lacks {code}"));
            assert_eq!(get_lang_str(id), Some(code));
        }
    }
}
