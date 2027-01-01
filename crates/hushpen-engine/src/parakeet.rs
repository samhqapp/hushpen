//! Parakeet TDT through the Parakeet library in the vendored whisper.cpp tree.
//!
//! Parakeet always detects its language among its 25. It takes no prompt and has no translate
//! task. Its C segment spans the whole input, so the transcript is made of its timed words.
//!
//! The CPU encoder checks cancellation between graph nodes. GPU work already submitted
//! can still run to completion, so speech is split at pauses into spans up to [`MAX_SPAN`].

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_void};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use whisper_rs::{WhisperVadContext, WhisperVadContextParams};
use whisper_rs_sys as ffi;

use crate::asr::{
    AsrEngine, CancelFlag, EngineError, LoadOptions, PcmSource, Segment, TranscribeOptions,
    Transcript,
};
use crate::windows::{self, SAMPLE_RATE, Window, Windows};

/// The longest audio one native call decodes.
const MAX_SPAN: usize = 20 * SAMPLE_RATE;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
unsafe extern "C" {
    fn hushpen_ane_start(
        context: *mut ffi::parakeet_context,
        path: *const std::ffi::c_char,
    ) -> *mut ffi::parakeet_state;
    fn hushpen_ane_end(context: *mut ffi::parakeet_context);
}

/// Audio decoded on each side of a cut inside speech, so that a word on the cut is heard whole.
const CUT_CONTEXT: usize = SAMPLE_RATE;

/// Silero v5 gives one speech probability for each 512 samples at 16 kHz.
const VAD_FRAME: usize = 512;

/// A part of a window to decode, and the part whose words it keeps, both in window samples.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    decode: Range<usize>,
    keep: Range<usize>,
}

pub(crate) extern "C" fn abort_requested(user_data: *mut c_void) -> bool {
    // SAFETY: `user_data` is the `AtomicBool` of a `CancelFlag` that outlives the native call.
    unsafe { (*user_data.cast::<AtomicBool>()).load(Ordering::Relaxed) }
}

/// Spans decoded at once with a GPU. Each decoder step is a short GPU round trip, so a second
/// state keeps the GPU busy while the first waits. Each state adds its own compute buffers.
const GPU_DECODERS: usize = 2;

/// One native decoder state over the shared model.
struct Decoder {
    context: NonNull<ffi::parakeet_context>,
    state: NonNull<ffi::parakeet_state>,
    threads: i32,
}

// SAFETY: a decoder owns its state and is used by one thread at a time. The context it shares
// with the other decoders is only read during a run, and each state has its own backends.
unsafe impl Send for Decoder {}

/// One Parakeet model held in memory, with the speech detector that picks what it decodes.
pub struct ParakeetEngine {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    model_path: std::path::PathBuf,
    context: NonNull<ffi::parakeet_context>,
    decoders: Vec<Decoder>,
    gpu: bool,
    vad: WhisperVadContext,
    detector: String,
    /// The mappings that hold the weights, for a page-out. Empty where none is possible.
    weights: Vec<Range<usize>>,
}

impl ParakeetEngine {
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
        let path =
            CString::new(path).map_err(|error| EngineError::LoadFailed(error.to_string()))?;
        let threads = i32::try_from(options.threads.max(1)).unwrap_or(i32::MAX);
        let mut vad_params = WhisperVadContextParams::default();
        // The detector runs a tiny graph per 32 ms chunk; extra threads only add sync cost (3x slower at 8).
        vad_params.set_n_threads(1);
        let detector = match detector {
            Some(detector) => crate::vad::explicit_model_path(detector)?,
            None => crate::vad::model_path()?,
        };
        let vad = WhisperVadContext::new(&detector, vad_params)
            .map_err(|error| EngineError::LoadFailed(error.to_string()))?;
        // SAFETY: the library returns a fully initialized value.
        let mut params = unsafe { ffi::parakeet_context_default_params() };
        params.use_gpu = options.gpu;
        let gpu = options.gpu && crate::whisper::gpu_backend_present();
        // Each decoder step is a round trip to the GPU, 6 to 13 ms on Windows (RX 570), and the CPU
        // is quicker. Its weights stay F32, see hushpen-parakeet-decoder.h. Not measured with
        // Vulkan on Linux.
        params.decode_on_cpu = gpu && cfg!(all(windows, feature = "vulkan"));
        // The state holds compute buffers sized for the whole audio context, more than the
        // weights. It is made outside `track`, or the page-out finds too much and advises nothing.
        let (context, weights) = crate::pageout::track(model, || {
            // SAFETY: `path` lives through the load. The context returned has one owner.
            unsafe { ffi::parakeet_init_from_file_with_params_no_state(path.as_ptr(), params) }
        });
        let context = NonNull::new(context)
            .ok_or_else(|| EngineError::LoadFailed("could not load the Parakeet model".into()))?;
        // On the CPU, a second state would only compete for the same cores.
        let count = if gpu { GPU_DECODERS } else { 1 };
        let mut engine = Self {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            model_path: model.to_owned(),
            context,
            decoders: Vec::with_capacity(count),
            gpu,
            vad,
            detector,
            weights,
        };
        for _ in 0..count {
            // SAFETY: `context` is a loaded model; the state returned has one owner.
            let state = unsafe { ffi::parakeet_init_state(context.as_ptr()) };
            // A failure drops `engine`, which frees the context and the states made so far.
            let state = NonNull::new(state).ok_or_else(|| {
                EngineError::LoadFailed("could not set up the Parakeet model".into())
            })?;
            engine.decoders.push(Decoder {
                context,
                state,
                threads,
            });
        }
        Ok(engine)
    }
}

/// The leveled audio of a window and the spans of it to decode, none without speech.
fn find_speech(
    max_span: usize,
    vad: &mut WhisperVadContext,
    pcm: &[f32],
) -> Result<(Vec<f32>, Vec<Span>), EngineError> {
    let pcm = crate::vad::even_level(pcm);
    let speech = vad
        .segments_from_samples(crate::vad::params(), &pcm)
        .map_err(|error| EngineError::Failed(error.to_string()))?;
    let found: Vec<_> = (0..speech.num_segments())
        .filter_map(|index| speech.get_segment(index))
        .map(|segment| {
            (
                centiseconds_to_samples(segment.start),
                centiseconds_to_samples(segment.end),
            )
        })
        .collect();
    let spans = if max_span < MAX_SPAN && !found.is_empty() {
        energy_spans(&pcm, max_span)
    } else {
        spans(&found, vad.probabilities(), pcm.len(), max_span)
    };
    Ok((pcm, spans))
}

/// A span of a window for the next free decoder.
struct Task {
    /// The window it belongs to, counted from the start of the job.
    window: usize,
    pcm: Arc<Vec<f32>>,
    span: Span,
    preview: Option<mpsc::Sender<Decoded>>,
}

/// Work for the current live window only. Later audio can change the level,
/// speech boundaries or overlap, so the final pass checks all three.
#[derive(Default)]
struct Prepared {
    next: usize,
    spans: Vec<(Span, Vec<f32>, Vec<Segment>)>,
}

impl Prepared {
    fn prepare(
        &mut self,
        pcm: &[f32],
        vad: &mut WhisperVadContext,
        mut run: impl FnMut(Task) -> Option<Vec<Segment>>,
    ) {
        // The leveler's two centred filters need 15 s of future samples.
        const CONTEXT: usize = 16 * SAMPLE_RATE;
        if pcm.len() < self.next.max(MAX_SPAN + CONTEXT) || pcm.len() >= windows::WINDOW {
            return;
        }
        self.next = pcm.len() + 10 * SAMPLE_RATE;
        let Ok((pcm, spans)) = find_speech(MAX_SPAN, vad, pcm) else {
            return;
        };
        let pcm = Arc::new(pcm);
        for span in spans {
            if span.decode.end + CONTEXT > pcm.len()
                || self.spans.iter().any(|(old, _, _)| *old == span)
            {
                continue;
            }
            let task = Task {
                window: 0,
                pcm: pcm.clone(),
                span: span.clone(),
                preview: None,
            };
            let Some(words) = run(task) else { break };
            self.spans
                .push((span.clone(), pcm[span.decode].to_vec(), words));
        }
    }

    fn take(&mut self, task: &Task) -> Option<Vec<Segment>> {
        let i = self.spans.iter().position(|(span, audio, _)| {
            span == &task.span && audio[..] == task.pcm[span.decode.clone()]
        })?;
        Some(self.spans.swap_remove(i).2)
    }
}

/// The words of one span in window time, or the panic of its decoder.
type Decoded = std::thread::Result<Result<Vec<Segment>, EngineError>>;

/// A window whose spans are with the decoders.
struct Pending {
    window: Window,
    fraction: f32,
    /// The spans not decoded yet.
    left: usize,
    /// The start of each decoded span with its words.
    words: Vec<(usize, Vec<Segment>)>,
}

impl Task {
    fn run(&self, decoder: &mut Decoder, cancel: &CancelFlag) -> Result<Vec<Segment>, EngineError> {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let Span { decode, keep } = &self.span;
        let offset_ms = (decode.start * 1000 / SAMPLE_RATE) as u64;
        let words = decoder.decode(&self.pcm[decode.clone()], cancel)?;
        Ok(words
            .into_iter()
            .map(|word| Segment {
                start_ms: word.start_ms + offset_ms,
                end_ms: word.end_ms + offset_ms,
                text: word.text,
            })
            .filter(|word| {
                let middle = (word.start_ms + word.end_ms) / 2;
                keep.contains(&(middle as usize * SAMPLE_RATE / 1000))
            })
            .collect())
    }
}

/// Transcribes `input`. This thread reads the audio and finds the speech of the next window while
/// the decoders still work on the one before, so they do not wait between windows.
fn run_windows(
    max_span: usize,
    decoders: &mut [Decoder],
    vad: &mut WhisperVadContext,
    input: &mut Windows<'_>,
    cancel: &CancelFlag,
    progress: &mut dyn FnMut(f32),
    mut live: Option<Prepared>,
) -> Result<Vec<Segment>, EngineError> {
    let (tasks, queue) = mpsc::channel::<Task>();
    let queue = Mutex::new(queue);
    std::thread::scope(|scope| {
        // Dropped on every way out of this closure, which ends the decoder threads.
        let tasks = tasks;
        let (done, decoded) = mpsc::channel::<(usize, usize, Decoded)>();
        for decoder in decoders {
            let (done, queue) = (done.clone(), &queue);
            scope.spawn(move || {
                loop {
                    let task = queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
                    let Ok(task) = task else { break };
                    let result = catch_unwind(AssertUnwindSafe(|| task.run(decoder, cancel)));
                    if let Some(reply) = task.preview {
                        let _ = reply.send(result);
                        continue;
                    }
                    let start = task.span.decode.start;
                    if done.send((task.window, start, result)).is_err() {
                        break;
                    }
                }
            });
        }
        let mut segments = windows::Join::default();
        let mut pending: VecDeque<Pending> = VecDeque::new();
        let mut finished = 0;
        let mut ended = false;
        while !ended || !pending.is_empty() {
            let next = input.next_with(cancel, &mut |pcm| {
                if let Some(cache) = &mut live {
                    cache.prepare(pcm, vad, |mut task| {
                        let (reply, result) = mpsc::channel();
                        task.preview = Some(reply);
                        tasks.send(task).ok()?;
                        result
                            .recv()
                            .ok()?
                            .unwrap_or_else(|panic| resume_unwind(panic))
                            .ok()
                    });
                }
            })?;
            if let Some((window, pcm)) = next {
                let (pcm, spans) = find_speech(max_span, vad, pcm)?;
                let last = window.keep_to == usize::MAX;
                let index = finished + pending.len();
                pending.push_back(Pending {
                    window,
                    fraction: if last { 1.0 } else { input.fraction_read() },
                    left: spans.len(),
                    words: Vec::new(),
                });
                let pcm = Arc::new(pcm);
                for span in spans {
                    let task = Task {
                        window: index,
                        pcm: Arc::clone(&pcm),
                        span,
                        preview: None,
                    };
                    if let Some(words) = live.as_mut().and_then(|cache| cache.take(&task)) {
                        let _ = done.send((index, task.span.decode.start, Ok(Ok(words))));
                        continue;
                    }
                    // The queue lives as long as this function.
                    let _ = tasks.send(task);
                }
                if let Some(cache) = &mut live {
                    *cache = Prepared::default();
                }
                ended = last;
            }
            // One window ahead is enough: its speech is found long before the decoders need it.
            while pending.len() > usize::from(!ended) {
                while pending[0].left > 0 {
                    let (window, start, result) =
                        decoded.recv().expect("the decoder threads wait for tasks");
                    let words = result.unwrap_or_else(|panic| resume_unwind(panic))?;
                    let owner = &mut pending[window - finished];
                    owner.words.push((start, words));
                    owner.left -= 1;
                }
                let Some(mut done) = pending.pop_front() else {
                    break;
                };
                finished += 1;
                done.words.sort_by_key(|(start, _)| *start);
                let words = done.words.into_iter().flat_map(|(_, words)| words);
                segments.add(&done.window, words.collect());
                progress(done.fraction);
            }
        }
        Ok(segments.into_segments())
    })
}

impl Decoder {
    /// One native call over `pcm`. Returns its words in `pcm` time.
    fn decode(&mut self, pcm: &[f32], cancel: &CancelFlag) -> Result<Vec<Segment>, EngineError> {
        let context = self.context.as_ptr();
        let state = self.state.as_ptr();
        // SAFETY: the library initializes every field and leaves the callbacks null.
        let mut params = unsafe {
            ffi::parakeet_full_default_params(
                ffi::parakeet_sampling_strategy_PARAKEET_SAMPLING_GREEDY,
            )
        };
        params.n_threads = self.threads;
        params.no_context = true;
        params.abort_callback = Some(abort_requested);
        params.abort_callback_user_data =
            std::sync::Arc::as_ptr(cancel.as_atomic()).cast_mut().cast();
        let samples = i32::try_from(pcm.len())
            .map_err(|_| EngineError::Failed("audio span is too long".into()))?;
        // SAFETY: `self` holds the state exclusively and the context is only read; `pcm` and
        // `cancel` outlive the call.
        let code =
            unsafe { ffi::parakeet_full_with_state(context, state, params, pcm.as_ptr(), samples) };
        // An abort returns -6 after the encoder or -7 in the decoder. The flag decides.
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        if code != 0 {
            return Err(EngineError::Failed(format!("Parakeet returned {code}")));
        }
        let mut words = Vec::new();
        // SAFETY: the call succeeded, so the state holds its result; every index is in range.
        unsafe {
            for segment in 0..ffi::parakeet_full_n_segments_from_state(state) {
                for token in 0..ffi::parakeet_full_n_tokens_from_state(state, segment) {
                    let data = ffi::parakeet_full_get_token_data_from_state(state, segment, token);
                    let text = ffi::parakeet_full_get_token_text_from_state(
                        context, state, segment, token,
                    );
                    if text.is_null() {
                        return Err(EngineError::Failed("Parakeet returned a null token".into()));
                    }
                    let text = CStr::from_ptr(text).to_string_lossy();
                    append_piece(&mut words, &text, data.is_word_start, data.t0, data.t1);
                }
            }
        }
        Ok(words)
    }
}

impl Drop for ParakeetEngine {
    fn drop(&mut self) {
        // SAFETY: this value owns the states and the context, and no native call can still use
        // them. The context has no state of its own to free.
        unsafe {
            for decoder in &self.decoders {
                ffi::parakeet_free_state(decoder.state.as_ptr());
            }
            ffi::parakeet_free(self.context.as_ptr());
        }
    }
}

impl AsrEngine for ParakeetEngine {
    #[cfg(target_os = "macos")]
    fn release_scratch(&mut self) {
        for decoder in &mut self.decoders {
            // SAFETY: decoder threads have joined and this state has one owner.
            unsafe { ffi::parakeet_release_scratch(decoder.state.as_ptr()) };
        }
    }

    fn gpu_in_use(&self) -> bool {
        self.gpu
    }

    fn detector(&self) -> Option<&str> {
        Some(&self.detector)
    }

    /// Past the speech detector, which finds no words in the sound, and on each decoder.
    fn warm_up(&mut self) -> Result<(), EngineError> {
        let sound = crate::asr::warm_up_sound();
        for decoder in &mut self.decoders {
            decoder.decode(&sound, &CancelFlag::new())?;
        }
        Ok(())
    }

    fn page_out(&mut self) -> std::io::Result<u64> {
        crate::pageout::page_out(&self.weights)
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn transcribe_live(
        &mut self,
        source: &mut dyn PcmSource,
        options: &TranscribeOptions,
        cancel: &CancelFlag,
        partial: &mut dyn FnMut(&str),
    ) -> Result<Transcript, EngineError> {
        let Some(mut detector) = crate::eager::silero(self.detector()) else {
            return self.transcribe_stream(source, options, cancel, &mut |_| {});
        };
        let started = std::time::Instant::now();
        // The reader invokes these callbacks serially. Never carry prepared
        // words into another dictation or past the first natural pause.
        let cache = self.gpu.then(Prepared::default);
        let live = std::cell::RefCell::new((self, cache));
        crate::eager::transcribe(
            source,
            options,
            cancel,
            partial,
            detector.as_mut(),
            &mut |part, options| {
                let (engine, cache) = &mut *live.borrow_mut();
                engine.transcribe_prepared(part, options, cancel, &mut |_| {}, cache.take())
            },
            &mut |pcm| {
                let (engine, cache) = &mut *live.borrow_mut();
                if let Some(cache) = cache {
                    cache.prepare(pcm, &mut engine.vad, |task| {
                        task.run(&mut engine.decoders[0], cancel).ok()
                    });
                }
            },
            crate::eager::MIN_PART,
            &|| started.elapsed(),
        )
    }

    fn transcribe_stream(
        &mut self,
        source: &mut dyn PcmSource,
        options: &TranscribeOptions,
        cancel: &CancelFlag,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Transcript, EngineError> {
        self.transcribe_prepared(source, options, cancel, progress, None)
    }
}

impl ParakeetEngine {
    fn transcribe_prepared(
        &mut self,
        source: &mut dyn PcmSource,
        options: &TranscribeOptions,
        cancel: &CancelFlag,
        progress: &mut dyn FnMut(f32),
        live: Option<Prepared>,
    ) -> Result<Transcript, EngineError> {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        if let Some(code) = options.language.as_deref()
            && code != "auto"
            && !hushpen_core::catalog::PARAKEET_LANGUAGES.contains(&code)
        {
            return Err(EngineError::BadLanguage(code.to_owned()));
        }
        if options.translate {
            return Err(EngineError::TranslateUnsupported);
        }
        // Set to print the native time split (mel, encoder, joint, predictor) of each job to stderr.
        let timings = std::env::var_os("HUSHPEN_PARAKEET_TIMINGS").is_some();
        if timings {
            for decoder in &self.decoders {
                // SAFETY: `self` owns the context and the states.
                unsafe {
                    ffi::parakeet_reset_timings_with_state(
                        self.context.as_ptr(),
                        decoder.state.as_ptr(),
                    );
                }
            }
        }
        // A third worker keeps Metal busy while the other two share Core ML.
        // A live stream or file without a duration keeps the ordinary path.
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if self.gpu && source.duration_ms().is_some_and(|ms| ms >= 300_000)
            && let Some(bundle) = hushpen_store::parakeet_encoder::installed(&self.model_path)
            && let Ok(path) = CString::new(bundle.as_os_str().as_encoded_bytes())
            // SAFETY: exclusive access before workers start. The loader copies the path.
            && let Some(state) = NonNull::new(unsafe { hushpen_ane_start(self.context.as_ptr(), path.as_ptr()) })
        {
            self.decoders.push(Decoder {
                context: self.context,
                state,
                threads: self.decoders[0].threads,
            });
        }
        let max_span = if self.decoders.len() > GPU_DECODERS {
            149 * SAMPLE_RATE / 10
        } else {
            MAX_SPAN
        };
        let mut input = Windows::new(source);
        let segments = run_windows(
            max_span,
            &mut self.decoders,
            &mut self.vad,
            &mut input,
            cancel,
            progress,
            live,
        );
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if self.decoders.len() > GPU_DECODERS {
            // SAFETY: all scoped workers have joined, including on cancellation.
            unsafe {
                ffi::parakeet_free_state(self.decoders.pop().unwrap().state.as_ptr());
                hushpen_ane_end(self.context.as_ptr());
            }
        }
        let segments = segments?;
        if timings {
            // SAFETY: as above. The default logger prints the info lines the quiet one drops.
            unsafe {
                ffi::parakeet_log_set(None, std::ptr::null_mut());
                for decoder in &self.decoders {
                    ffi::parakeet_print_timings_with_state(
                        self.context.as_ptr(),
                        decoder.state.as_ptr(),
                    );
                }
            }
            crate::whisper::quiet_native_logs();
        }
        let segments = windows::clip_to_audio(segments, input.audio_len());
        let text = segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<String>()
            .trim()
            .to_owned();
        Ok(Transcript {
            text,
            // The model detects among its languages, but the C API does not say which it heard.
            language: "und".into(),
            segments,
        })
    }
}

fn energy_spans(pcm: &[f32], max: usize) -> Vec<Span> {
    // Split at the center of the quietest 100 ms in the last six seconds.
    let half = SAMPLE_RATE / 20;
    let mut start = 0;
    let mut parts = Vec::new();
    while start < pcm.len() {
        let limit = (start + max).min(pcm.len());
        let end = if limit == pcm.len() {
            limit
        } else {
            (limit - 6 * SAMPLE_RATE..=limit - 2 * half)
                .step_by(half / 2)
                .map(|i| {
                    let power: f64 = pcm[i..i + 2 * half].iter().map(|&x| f64::from(x * x)).sum();
                    (i + half, power)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(limit, |p| p.0)
        };
        parts.push(Span {
            decode: start..end,
            keep: 0..usize::MAX,
        });
        start = end;
    }
    parts
}

fn centiseconds_to_samples(value: f32) -> usize {
    (value.max(0.0) * (SAMPLE_RATE / 100) as f32) as usize
}

/// The parts of a window of `len` samples to decode, each at most `max` samples long: the speech
/// `found`, in time order, joined while a part stays within `max`. The silence between parts is
/// not decoded. Speech that runs on longer is cut at its quietest frame in `probs`, and each side
/// of a cut also decodes [`CUT_CONTEXT`] past it but keeps only the words on its own side.
fn spans(found: &[(usize, usize)], probs: &[f32], len: usize, max: usize) -> Vec<Span> {
    let mut joined: Vec<Range<usize>> = Vec::new();
    for &(start, end) in found {
        let (start, end) = (start.min(len), end.min(len));
        if start >= end {
            continue;
        }
        match joined.last_mut() {
            Some(last) if end.saturating_sub(last.start) <= max => last.end = last.end.max(end),
            _ => joined.push(start..end),
        }
    }
    let room = max - 2 * CUT_CONTEXT;
    let mut spans = Vec::new();
    for part in joined {
        let mut start = part.start;
        loop {
            let from = if start == part.start {
                start
            } else {
                start - CUT_CONTEXT
            };
            let keep_from = if start == part.start { 0 } else { start };
            if part.end - from <= max {
                spans.push(Span {
                    decode: from..part.end,
                    keep: keep_from..usize::MAX,
                });
                break;
            }
            let cut = quietest(probs, start + room / 2..start + room);
            spans.push(Span {
                decode: from..cut + CUT_CONTEXT,
                keep: keep_from..cut,
            });
            start = cut;
        }
    }
    spans
}

/// The sample in `range` at the middle of the frame least likely to hold speech, or the end of
/// `range` when `probs` does not cover it.
fn quietest(probs: &[f32], range: Range<usize>) -> usize {
    (range.start / VAD_FRAME..range.end / VAD_FRAME)
        .filter_map(|frame| probs.get(frame).map(|prob| (frame, *prob)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(range.end, |(frame, _)| {
            (frame * VAD_FRAME + VAD_FRAME / 2).clamp(range.start, range.end)
        })
}

/// Adds one timed subword. Times are in centiseconds. A piece that starts no word joins the
/// word before it, and every word starts with a space, so the words join into the text.
fn append_piece(words: &mut Vec<Segment>, piece: &str, word_start: bool, t0: i64, t1: i64) {
    if matches!(piece, "<unk>" | "<s>" | "</s>" | "[BLANK]") {
        return;
    }
    let text = piece.replace('\u{2581}', " ");
    let start_ms = u64::try_from(t0).unwrap_or(0).saturating_mul(10);
    let end_ms = u64::try_from(t1).unwrap_or(0).saturating_mul(10);
    match words.last_mut() {
        Some(word) if !word_start => {
            word.text.push_str(&text);
            word.end_ms = word.end_ms.max(end_ms);
        }
        _ => words.push(Segment {
            start_ms,
            end_ms: end_ms.max(start_ms.saturating_add(10)),
            text: if text.starts_with(' ') {
                text
            } else {
                format!(" {text}")
            },
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_words_require_the_same_samples_and_cut_and_are_used_once() {
        let mut cache = Prepared::default();
        cache
            .spans
            .push((whole(1..3), vec![0.5, 0.25], vec![word(0, 1, "kept")]));
        let mut task = Task {
            window: 0,
            pcm: Arc::new(vec![0.0, 0.5, 0.0]),
            span: whole(1..3),
            preview: None,
        };
        assert!(cache.take(&task).is_none());
        task.pcm = Arc::new(vec![1.0, 0.5, 0.25]);
        task.span.keep = 1..2;
        assert!(cache.take(&task).is_none());
        task.span = whole(1..3);
        assert_eq!(cache.take(&task).unwrap()[0].text, "kept");
        assert!(cache.take(&task).is_none());
    }

    #[test]
    fn short_encoder_cuts_at_quiet_audio_and_covers_each_sample_once() {
        let max = 149 * SAMPLE_RATE / 10;
        let mut pcm = vec![1.0; 3 * max + 1];
        let quiet = 12 * SAMPLE_RATE;
        pcm[quiet..quiet + SAMPLE_RATE / 10].fill(0.0);
        let parts = energy_spans(&pcm, max);
        assert_eq!(parts[0].decode.end, quiet + SAMPLE_RATE / 20);
        let mut next = 0;
        for part in parts {
            assert_eq!(part.decode.start, next);
            assert!((1..=max).contains(&part.decode.len()));
            next = part.decode.end;
        }
        assert_eq!(next, pcm.len());
    }

    fn word(start_ms: u64, end_ms: u64, text: &str) -> Segment {
        Segment {
            start_ms,
            end_ms,
            text: text.into(),
        }
    }

    #[test]
    fn timed_pieces_form_words_and_attach_punctuation() {
        let mut words = Vec::new();
        append_piece(&mut words, "\u{2581}Hello", true, 8, 16);
        append_piece(&mut words, ",", false, 16, 16);
        append_piece(&mut words, "\u{2581}trans", true, 24, 32);
        append_piece(&mut words, "cription", false, 32, 40);
        append_piece(&mut words, ".", false, 40, 40);
        append_piece(&mut words, "<unk>", true, 40, 48);
        assert_eq!(
            words,
            [word(80, 160, " Hello,"), word(240, 400, " transcription.")]
        );
    }

    #[test]
    fn every_word_has_a_valid_span_and_a_leading_space() {
        let mut words = Vec::new();
        append_piece(&mut words, "A", false, 0, 0);
        append_piece(&mut words, "B", true, 5, 3);
        assert_eq!(words, [word(0, 10, " A"), word(50, 60, " B")]);
    }

    fn whole(decode: Range<usize>) -> Span {
        Span {
            decode,
            keep: 0..usize::MAX,
        }
    }

    #[test]
    fn speech_is_joined_into_spans_that_stay_within_the_limit() {
        let second = SAMPLE_RATE;
        let found = [
            (0, 3 * second),
            (5 * second, 12 * second),
            (13 * second, 21 * second),
            (30 * second, 31 * second),
        ];
        assert_eq!(
            spans(&found, &[], 60 * second, MAX_SPAN),
            [whole(0..12 * second), whole(13 * second..31 * second)]
        );
    }

    #[test]
    fn speech_without_a_long_pause_is_cut_at_its_quietest_frames() {
        let second = SAMPLE_RATE;
        let end = 50 * second;
        let mut probs = vec![0.9; end / VAD_FRAME];
        probs[15 * second / VAD_FRAME] = 0.1;
        probs[32 * second / VAD_FRAME] = 0.2;
        let a = 15 * second / VAD_FRAME * VAD_FRAME + VAD_FRAME / 2;
        let b = 32 * second / VAD_FRAME * VAD_FRAME + VAD_FRAME / 2;
        let kept = spans(&[(0, end)], &probs, end, MAX_SPAN);
        let context = CUT_CONTEXT;
        assert_eq!(
            kept,
            [
                Span {
                    decode: 0..a + context,
                    keep: 0..a,
                },
                Span {
                    decode: a - context..b + context,
                    keep: a..b,
                },
                Span {
                    decode: b - context..end,
                    keep: b..usize::MAX,
                },
            ]
        );
        let blind = spans(&[(0, end)], &[], end, MAX_SPAN);
        assert_eq!(blind.len(), 3);
        for span in kept.iter().chain(&blind) {
            assert!(span.decode.len() <= MAX_SPAN, "{span:?}");
        }
        for pair in blind.windows(2) {
            assert_eq!(pair[0].keep.end, pair[1].keep.start);
        }
    }

    #[test]
    fn spans_stay_inside_the_window_and_silence_has_none() {
        let len = 4 * SAMPLE_RATE;
        assert!(spans(&[], &[], len, MAX_SPAN).is_empty());
        let found = [(len, len + 10), (2, 1), (len - 100, len + 500)];
        assert_eq!(spans(&found, &[], len, MAX_SPAN), [whole(len - 100..len)]);
    }

    #[test]
    fn detector_times_are_centiseconds() {
        assert_eq!(centiseconds_to_samples(150.0), 24_000);
        assert_eq!(centiseconds_to_samples(-1.0), 0);
    }
}
