//! Who speaks when in a recording. NVIDIA's Nemotron 3 Diarization hears it as a stream, so an hour
//! takes no more memory than a minute, and a voice keeps its number to the end. The model runs in
//! transcribe.cpp. Like the voices, that library is opened at run time from its own file: whisper.cpp
//! brings another copy of ggml, and one program cannot link both.

use crate::sherpa::{c_path, symbol_error};
use libloading::Library;
use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

/// The only transcribe.cpp version whose struct layout this module knows.
pub const VERSION: &str = "0.6.0";
pub const SAMPLE_RATE: usize = 16_000;
/// The model tells no more voices apart.
pub const PEOPLE_MAX: usize = 8;
/// What goes to the model at once. The model waits until it has enough for a step of its own.
const PIECE: usize = SAMPLE_RATE;
/// How often a cancel is looked for while the model computes.
const LOOK_EVERY: Duration = Duration::from_millis(200);

const OK: i32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Counts from 0 in the order in which people first speak.
    pub speaker: u32,
}

/// Appends the next samples (mono, [`SAMPLE_RATE`]). False once there are no more.
pub type Read<'a> = dyn FnMut(&mut Vec<f32>) -> Result<bool, String> + 'a;

// The structs copy transcribe.h and transcribe/diarize.h of transcribe.cpp 0.6.0 field for field.
#[repr(C)]
struct SessionParams {
    struct_size: u64,
    n_threads: i32,
}

#[repr(C)]
struct Segment {
    struct_size: u64,
    t0_ms: i64,
    t1_ms: i64,
    speaker_id: i32,
    p: f32,
}

type AbortFn = unsafe extern "C" fn(*mut c_void) -> bool;

struct Api {
    status_string: unsafe extern "C" fn(i32) -> *const c_char,
    load: unsafe extern "C" fn(*const c_char, *const c_void, *mut *mut c_void) -> i32,
    free: unsafe extern "C" fn(*mut c_void),
    params_init: unsafe extern "C" fn(*mut SessionParams),
    session: unsafe extern "C" fn(*mut c_void, *const SessionParams, *mut *mut c_void) -> i32,
    session_free: unsafe extern "C" fn(*mut c_void),
    on_abort: unsafe extern "C" fn(*mut c_void, Option<AbortFn>, *mut c_void),
    begin: unsafe extern "C" fn(*mut c_void, *const c_void) -> i32,
    feed: unsafe extern "C" fn(*mut c_void, *const f32, i32) -> i32,
    flush: unsafe extern "C" fn(*mut c_void) -> i32,
    reset: unsafe extern "C" fn(*mut c_void),
    count: unsafe extern "C" fn(*const c_void) -> i32,
    segment_init: unsafe extern "C" fn(*mut Segment),
    segment: unsafe extern "C" fn(*const c_void, i32, *mut Segment) -> i32,
}

impl Api {
    /// Opens the library and refuses any version other than [`VERSION`]. It is never closed.
    fn open(path: &Path) -> Result<Self, String> {
        // SAFETY: opening the library runs its initializers. The app ships this library, built
        // from a pinned archive whose checksum the build verified.
        let library = unsafe { Library::new(path) }
            .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
        let library: &'static Library = Box::leak(Box::new(library));
        // SAFETY: every symbol is read with the signature that the headers of transcribe.cpp 0.6.0
        // give it. The version is checked first, and its function takes nothing and returns a
        // static string in every version.
        unsafe {
            macro_rules! symbol {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|error| symbol_error(path, $name, &error))?
                };
            }
            let version: unsafe extern "C" fn() -> *const c_char = symbol!("transcribe_version");
            let version = CStr::from_ptr(version()).to_string_lossy();
            if version != VERSION {
                return Err(format!(
                    "{} is transcribe.cpp {version}, Hushpen needs {VERSION}",
                    path.display()
                ));
            }
            // Left alone, the library writes to stderr; its errors come back as statuses.
            let log_set: unsafe extern "C" fn(Option<unsafe extern "C" fn()>, *mut c_void) =
                symbol!("transcribe_log_set");
            log_set(None, std::ptr::null_mut());
            // The desktop release keeps its code for each processor in files beside the library.
            // This loads them; where they are built in, as on a phone, it does nothing.
            let init: unsafe extern "C" fn() -> i32 = symbol!("transcribe_init_backends_default");
            let ready = init();
            let api = Self {
                status_string: symbol!("transcribe_status_string"),
                load: symbol!("transcribe_model_load_file"),
                free: symbol!("transcribe_model_free"),
                params_init: symbol!("transcribe_diarize_session_params_init"),
                session: symbol!("transcribe_diarize_session_init"),
                session_free: symbol!("transcribe_diarize_session_free"),
                on_abort: symbol!("transcribe_diarize_set_abort_callback"),
                begin: symbol!("transcribe_diarize_stream_begin"),
                feed: symbol!("transcribe_diarize_stream_feed"),
                flush: symbol!("transcribe_diarize_stream_flush"),
                reset: symbol!("transcribe_diarize_stream_reset"),
                count: symbol!("transcribe_diarize_n_segments"),
                segment_init: symbol!("transcribe_speaker_segment_init"),
                segment: symbol!("transcribe_diarize_get_segment"),
            };
            // It also fails when no processor code is beside the library.
            api.check("the speaker library did not start", ready)?;
            Ok(api)
        }
    }

    fn check(&self, what: &str, status: i32) -> Result<(), String> {
        if status == OK {
            return Ok(());
        }
        // SAFETY: the function takes any number and returns a static string.
        let reason = unsafe { CStr::from_ptr((self.status_string)(status)) };
        Err(format!("{what}: {}", reason.to_string_lossy()))
    }
}

/// The loaded model. Dropping it frees its memory.
pub struct Diarizer {
    api: Api,
    model: NonNull<c_void>,
    session: NonNull<c_void>,
}

impl Diarizer {
    /// Opens the library alone, to see that a package carries all of it.
    pub fn check(library: &Path) -> Result<(), String> {
        Api::open(library).map(drop)
    }

    pub fn open(library: &Path, model: &Path, threads: i32) -> Result<Self, String> {
        let api = Api::open(library)?;
        let path = c_path(model)?;
        let mut loaded = std::ptr::null_mut();
        // SAFETY: the path ends in NUL, null params mean the defaults, and `loaded` outlives the
        // call.
        let status = unsafe { (api.load)(path.as_ptr(), std::ptr::null(), &raw mut loaded) };
        api.check("the speaker model did not load", status)?;
        let model = NonNull::new(loaded).ok_or("the speaker model did not load")?;
        let mut params = SessionParams {
            struct_size: 0,
            n_threads: 0,
        };
        let mut session = std::ptr::null_mut();
        // SAFETY: the library fills in `params`, whose layout is its own, and `model` is alive.
        let status = unsafe {
            (api.params_init)(&raw mut params);
            params.n_threads = threads;
            (api.session)(model.as_ptr(), &raw const params, &raw mut session)
        };
        let opened = api
            .check("the speaker model did not start", status)
            .and_then(|()| {
                NonNull::new(session).ok_or_else(|| "the speaker model did not start".to_owned())
            });
        match opened {
            Ok(session) => Ok(Self {
                api,
                model,
                session,
            }),
            Err(error) => {
                // SAFETY: no session was made from the model, and nothing uses it after this.
                unsafe { (api.free)(model.as_ptr()) };
                Err(error)
            }
        }
    }

    /// The turns of a whole recording by start time. `length` is its number of samples. `step` gets
    /// the part that is done, from 0 to 1, and returns false to cancel; the result is then none.
    pub fn turns(
        &mut self,
        read: &mut Read<'_>,
        length: u64,
        step: &mut dyn FnMut(f32) -> bool,
    ) -> Result<Option<Vec<Turn>>, String> {
        let mut watch = Watch {
            step,
            part: 0.0,
            looked: Instant::now(),
            stopped: false,
        };
        let watch: *mut Watch<'_> = &raw mut watch;
        let session = self.session.as_ptr();
        // SAFETY: `watch` lives until this function returns, and `Live` takes it out of the library
        // before that. The library calls `aborted` on this thread, inside `feed` and `flush`.
        let live = unsafe {
            (self.api.on_abort)(session, Some(aborted), watch.cast());
            Live {
                api: &self.api,
                session,
            }
        };
        // SAFETY: the session is alive, and null params mean the defaults.
        let status = unsafe { (self.api.begin)(session, std::ptr::null()) };
        self.api.check("the speaker model did not start", status)?;
        let mut waiting = Vec::new();
        let mut done = 0_u64;
        let mut more = true;
        while more {
            while more && waiting.len() < PIECE {
                more = read(&mut waiting)?;
            }
            // SAFETY: no call into the library is running, so nothing else uses `watch`.
            if !unsafe { (*watch).look(done as f32 / length.max(1) as f32) } {
                return Ok(None);
            }
            let count = i32::try_from(waiting.len()).map_err(|error| error.to_string())?;
            // SAFETY: the pointer and the count belong to `waiting`, which the library copies.
            let status = unsafe { (self.api.feed)(session, waiting.as_ptr(), count) };
            // SAFETY: as above.
            if unsafe { (*watch).stopped } {
                return Ok(None);
            }
            self.api.check("the speaker model failed", status)?;
            done += waiting.len() as u64;
            waiting.clear();
        }
        // SAFETY: the stream is live.
        let status = unsafe { (self.api.flush)(session) };
        // SAFETY: as above.
        if unsafe { (*watch).stopped || !(*watch).look(1.0) } {
            return Ok(None);
        }
        self.api.check("the speaker model failed", status)?;
        let turns = self.heard();
        drop(live);
        turns.map(Some)
    }

    fn heard(&self) -> Result<Vec<Turn>, String> {
        let session = self.session.as_ptr();
        // SAFETY: the session is alive. The library fills in `segment`, whose layout is its own.
        let segments = unsafe {
            (0..(self.api.count)(session))
                .map(|index| {
                    let mut segment = Segment {
                        struct_size: 0,
                        t0_ms: 0,
                        t1_ms: 0,
                        speaker_id: 0,
                        p: 0.0,
                    };
                    (self.api.segment_init)(&raw mut segment);
                    let status = (self.api.segment)(session, index, &raw mut segment);
                    self.api.check("the speakers cannot be read", status)?;
                    Ok(segment)
                })
                .collect::<Result<Vec<_>, String>>()?
        };
        Ok(in_order(&segments))
    }
}

impl Drop for Diarizer {
    fn drop(&mut self) {
        // SAFETY: both are alive, and the session goes before the model it was made from.
        unsafe {
            (self.api.session_free)(self.session.as_ptr());
            (self.api.free)(self.model.as_ptr());
        }
    }
}

/// Ends the stream, and the library forgets the callback.
struct Live<'a> {
    api: &'a Api,
    session: *mut c_void,
}

impl Drop for Live<'_> {
    fn drop(&mut self) {
        // SAFETY: the session outlives this, and both calls allow a stream that has ended.
        unsafe {
            (self.api.on_abort)(self.session, None, std::ptr::null_mut());
            (self.api.reset)(self.session);
        }
    }
}

struct Watch<'a> {
    step: &'a mut dyn FnMut(f32) -> bool,
    part: f32,
    looked: Instant,
    stopped: bool,
}

impl Watch<'_> {
    /// False once the work must stop.
    fn look(&mut self, part: f32) -> bool {
        self.part = part.min(1.0);
        self.looked = Instant::now();
        self.stopped = self.stopped || !(self.step)(self.part);
        !self.stopped
    }
}

/// The library asks this between the steps of its work.
unsafe extern "C" fn aborted(watch: *mut c_void) -> bool {
    // SAFETY: `turns` gave this pointer to its own `Watch`, and does not use it during the call.
    let watch = unsafe { &mut *watch.cast::<Watch<'_>>() };
    if !watch.stopped && watch.looked.elapsed() >= LOOK_EVERY {
        let part = watch.part;
        // A panic must not cross the library.
        if catch_unwind(AssertUnwindSafe(|| watch.look(part))).is_err() {
            watch.stopped = true;
        }
    }
    watch.stopped
}

/// The library groups the turns by person. A person with the number 0 is no turn.
fn in_order(segments: &[Segment]) -> Vec<Turn> {
    let mut turns: Vec<Turn> = segments
        .iter()
        .filter_map(|segment| {
            let turn = Turn {
                start_ms: u64::try_from(segment.t0_ms).ok()?,
                end_ms: u64::try_from(segment.t1_ms).ok()?,
                speaker: u32::try_from(segment.speaker_id).ok()?.checked_sub(1)?,
            };
            (turn.end_ms > turn.start_ms).then_some(turn)
        })
        .collect();
    turns.sort_by_key(|turn| (turn.start_ms, turn.speaker));
    turns
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(t0_ms: i64, t1_ms: i64, speaker_id: i32) -> Segment {
        Segment {
            struct_size: 32,
            t0_ms,
            t1_ms,
            speaker_id,
            p: 0.0,
        }
    }

    #[test]
    fn turns_come_by_time_and_empty_rows_are_none() {
        let turns = in_order(&[
            segment(0, 900, 1),
            segment(4_000, 5_000, 1),
            segment(800, 3_000, 2),
            segment(0, 0, 0),
            segment(6_000, 6_000, 2),
        ]);
        let short: Vec<_> = turns
            .iter()
            .map(|turn| (turn.start_ms, turn.speaker))
            .collect();
        assert_eq!(short, [(0, 0), (800, 1), (4_000, 0)]);
    }

    #[test]
    fn a_cancel_is_asked_for_now_and_then_and_stays() {
        let mut asked = 0;
        let mut step = |_: f32| {
            asked += 1;
            false
        };
        let mut watch = Watch {
            step: &mut step,
            part: 0.5,
            looked: Instant::now(),
            stopped: false,
        };
        let pointer: *mut Watch<'_> = &raw mut watch;
        // SAFETY: the pointer is to a live `Watch` that nothing else uses.
        unsafe {
            assert!(!aborted(pointer.cast()), "not again so soon");
            (*pointer).looked = Instant::now().checked_sub(LOOK_EVERY).unwrap();
            assert!(aborted(pointer.cast()));
            assert!(aborted(pointer.cast()));
        }
        assert_eq!(asked, 1);
    }

    #[test]
    fn a_missing_library_is_named() {
        let error = Diarizer::open(Path::new("/none/libtranscribe.so"), Path::new("/none"), 1)
            .err()
            .unwrap();
        assert!(error.contains("libtranscribe.so"), "{error}");
    }
}
