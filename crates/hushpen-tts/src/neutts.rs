//! NeuTTS Mini 1 on Neuphonic's own library, opened at run time from its own file like the other
//! voice libraries. The word lists it needs and the voices that come with the app are in the
//! worker, which writes them beside the model once.
//!
//! The library can count its use for a daily report. Hushpen never lets it: `telemetry` is 0 for
//! every model, and the part that sends is told not to start.

use crate::backend::{CancelFlag, JobError, LoadError, LoadSpec, Session};
use crate::phonon::stretch;
use crate::sherpa::{c_path, c_text, symbol_error};
use hushpen_core::error::{SPEECH_FAILED, SPEECH_VOICE_MISSING};
use hushpen_core::neutts::{
    BACKBONE_FILE, CLIP_FILE, DECODER_FILE, DEFAULT_VOICE, INFO_FILE, Reference, SAMPLE_RATE,
    VERSION, VOICE_FILE, WORKER_FOLDERS, find_voice,
};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs;
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::ptr::{NonNull, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// The word lists of the languages: `<language>/acronyms.txt` in the data folder.
const ACRONYMS: [(&str, &[u8]); 7] = [
    ("base", include_bytes!("../data/neutts/acronyms/base.txt")),
    (
        "english",
        include_bytes!("../data/neutts/acronyms/english.txt"),
    ),
    (
        "french",
        include_bytes!("../data/neutts/acronyms/french.txt"),
    ),
    (
        "german",
        include_bytes!("../data/neutts/acronyms/german.txt"),
    ),
    (
        "korean",
        include_bytes!("../data/neutts/acronyms/korean.txt"),
    ),
    (
        "portuguese",
        include_bytes!("../data/neutts/acronyms/portuguese.txt"),
    ),
    (
        "spanish",
        include_bytes!("../data/neutts/acronyms/spanish.txt"),
    ),
];
/// How Chinese characters sound, 14 MB unpacked.
const CHINESE: &[u8] = include_bytes!("../data/neutts/zh_g2p.bin.gz");
/// The words and the language of each voice that comes with the app.
const TRANSCRIPTS: &str = include_str!("../data/neutts/voices/voices.json");
const VOICE_FILES: [(&str, &[u8]); 22] = [
    ("amelia", include_bytes!("../data/neutts/voices/amelia.mtv")),
    (
        "beatriz",
        include_bytes!("../data/neutts/voices/beatriz.mtv"),
    ),
    (
        "camille",
        include_bytes!("../data/neutts/voices/camille.mtv"),
    ),
    ("carmen", include_bytes!("../data/neutts/voices/carmen.mtv")),
    ("chloe", include_bytes!("../data/neutts/voices/chloe.mtv")),
    ("diego", include_bytes!("../data/neutts/voices/diego.mtv")),
    ("felix", include_bytes!("../data/neutts/voices/felix.mtv")),
    ("giulia", include_bytes!("../data/neutts/voices/giulia.mtv")),
    ("hao", include_bytes!("../data/neutts/voices/hao.mtv")),
    ("haruka", include_bytes!("../data/neutts/voices/haruka.mtv")),
    ("jonas", include_bytes!("../data/neutts/voices/jonas.mtv")),
    ("junho", include_bytes!("../data/neutts/voices/junho.mtv")),
    ("kenji", include_bytes!("../data/neutts/voices/kenji.mtv")),
    ("lena", include_bytes!("../data/neutts/voices/lena.mtv")),
    ("louis", include_bytes!("../data/neutts/voices/louis.mtv")),
    ("lucia", include_bytes!("../data/neutts/voices/lucia.mtv")),
    ("marco", include_bytes!("../data/neutts/voices/marco.mtv")),
    ("mei", include_bytes!("../data/neutts/voices/mei.mtv")),
    ("minji", include_bytes!("../data/neutts/voices/minji.mtv")),
    ("oscar", include_bytes!("../data/neutts/voices/oscar.mtv")),
    ("rafael", include_bytes!("../data/neutts/voices/rafael.mtv")),
    ("wei", include_bytes!("../data/neutts/voices/wei.mtv")),
];
/// Written last into the data folder, so an unpack that stopped half way runs again.
const STAMP: &str = "version";

const OK: c_int = 0;
const INVALID_ARG: c_int = 1;

#[repr(C)]
struct Options {
    n_threads: c_int,
    data_dir: *const c_char,
    neural_engine: c_int,
    telemetry: c_int,
    reserved: [c_int; 4],
}

type AudioFn = unsafe extern "C" fn(*const f32, usize, *mut c_void) -> c_int;

struct Api {
    last_error: unsafe extern "C" fn() -> *const c_char,
    options: unsafe extern "C" fn() -> Options,
    model_open: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        *const Options,
        *mut *mut c_void,
    ) -> c_int,
    model_close: unsafe extern "C" fn(*mut c_void),
    voice_open: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_char,
        *const c_char,
        *mut *mut c_void,
    ) -> c_int,
    voice_close: unsafe extern "C" fn(*mut c_void),
    #[allow(clippy::type_complexity)]
    voice_create: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const f32,
        usize,
        c_int,
        *const c_char,
        *const c_char,
        *const c_char,
        *mut u32,
    ) -> c_int,
    #[allow(clippy::type_complexity)]
    speak: unsafe extern "C" fn(
        *mut c_void,
        *const c_void,
        *const c_char,
        *const c_char,
        u64,
        AudioFn,
        *mut c_void,
        *mut *mut c_void,
    ) -> c_int,
    cut_short: unsafe extern "C" fn(*const c_void) -> c_int,
    audio_free: unsafe extern "C" fn(*mut c_void),
}

impl Api {
    /// The library at `path`, opened once for the whole process. A failed open is tried again.
    fn get(path: &Path) -> Result<&'static Self, String> {
        static API: OnceLock<Api> = OnceLock::new();
        if let Some(api) = API.get() {
            return Ok(api);
        }
        let opened = Self::open(path)?;
        Ok(API.get_or_init(|| opened))
    }

    /// Opens the library and refuses any version other than [`VERSION`]. It is never closed.
    fn open(path: &Path) -> Result<Self, String> {
        // SAFETY: opening the library runs its initializers. The app ships this library, from a
        // pinned archive or source whose checksum the build verified.
        let library = unsafe { Library::new(path) }
            .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
        let library: &'static Library = Box::leak(Box::new(library));
        // SAFETY: every symbol is read with the signature that neutts.h 2.0.1 gives it. The
        // version is checked first, and its function takes nothing and returns a static string.
        unsafe {
            macro_rules! symbol {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|error| symbol_error(path, $name, &error))?
                };
            }
            let version: unsafe extern "C" fn() -> *const c_char = symbol!("neutts_version");
            let version = CStr::from_ptr(version()).to_string_lossy();
            if version != VERSION {
                return Err(format!(
                    "{} is NeuTTS {version}, Hushpen needs {VERSION}",
                    path.display()
                ));
            }
            let no_reports: unsafe extern "C" fn() = symbol!("neutts_telemetry_caller_sends");
            no_reports();
            Ok(Self {
                last_error: symbol!("neutts_last_error"),
                options: symbol!("neutts_options_default"),
                model_open: symbol!("neutts_model_open"),
                model_close: symbol!("neutts_model_close"),
                voice_open: symbol!("neutts_voice_open"),
                voice_close: symbol!("neutts_voice_close"),
                voice_create: symbol!("neutts_voice_create_ex"),
                speak: symbol!("neutts_synthesize_stream"),
                cut_short: symbol!("neutts_audio_cut_short"),
                audio_free: symbol!("neutts_audio_free"),
            })
        }
    }

    /// Why the last call on this thread failed, in the library's words.
    fn problem(&self) -> String {
        // SAFETY: the function returns null or a string that lives until the next call.
        let text = unsafe {
            let text = (self.last_error)();
            if text.is_null() {
                return "NeuTTS failed".to_owned();
            }
            CStr::from_ptr(text)
        };
        text.to_string_lossy().into_owned()
    }
}

/// Opens the library alone, to see that a package carries it.
pub fn check(library: &Path) -> Result<(), String> {
    Api::get(library).map(drop)
}

pub fn load(library: &Path, spec: &LoadSpec) -> Result<Box<dyn Session>, LoadError> {
    let model =
        Model::open(library, &spec.dir, spec.threads).map_err(|detail| LoadError { detail })?;
    Ok(Box::new(NeuTtsSession { voice: None, model }))
}

/// Makes the voice file in `folder` from the recording and the `voice.json` that are there, with
/// the model in `dir` and the voice encoder at `encoder`. Gives the bits for
/// [`hushpen_core::neutts::warning`].
pub fn make_voice(
    library: &Path,
    dir: &Path,
    encoder: &Path,
    folder: &Path,
    threads: usize,
) -> Result<u32, String> {
    let reference = read_reference(folder)?;
    let clip = folder.join(CLIP_FILE);
    let failed = |error: hound::Error| format!("cannot read {}: {error}", clip.display());
    let mut wav = hound::WavReader::open(&clip).map_err(failed)?;
    let format = wav.spec();
    if format.channels != 1 || format.bits_per_sample != 16 {
        return Err("the recording is not 16-bit mono".into());
    }
    let samples: Vec<f32> = wav
        .samples::<i16>()
        .map(|sample| sample.map(|value| f32::from(value) / 32_768.0))
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    let rate = c_int::try_from(format.sample_rate).map_err(|error| error.to_string())?;
    let model = Model::open(library, dir, threads)?;
    let encoder = c_path(encoder)?;
    let transcript = c_text(&reference.transcript)?;
    let language = c_text(&reference.language)?;
    let out = c_path(&folder.join(VOICE_FILE))?;
    let mut warnings = 0;
    // SAFETY: the model is alive, every string ends in NUL, the pointer and the count belong to
    // `samples`, and all of them outlive the call.
    let status = unsafe {
        (model.api.voice_create)(
            model.raw.as_ptr(),
            encoder.as_ptr(),
            samples.as_ptr(),
            samples.len(),
            rate,
            transcript.as_ptr(),
            language.as_ptr(),
            out.as_ptr(),
            &raw mut warnings,
        )
    };
    if status == OK {
        Ok(warnings)
    } else {
        Err(model.api.problem())
    }
}

fn read_reference(folder: &Path) -> Result<Reference, String> {
    let info = folder.join(INFO_FILE);
    let failed = |why: String| format!("cannot read {}: {why}", info.display());
    let bytes = fs::read(&info).map_err(|error| failed(error.to_string()))?;
    let value = serde_json::from_slice(&bytes).map_err(|error| failed(error.to_string()))?;
    Reference::from_json(&value).ok_or_else(|| failed("it has no words or language".into()))
}

/// The loaded model. Dropping it frees its memory.
struct Model {
    api: &'static Api,
    raw: NonNull<c_void>,
    /// Where the voices that come with the app are.
    voices: PathBuf,
}

// SAFETY: the library takes calls on one model from any thread, one at a time, and `&mut` or
// ownership is needed for each.
unsafe impl Send for Model {}

impl Model {
    fn open(library: &Path, dir: &Path, threads: usize) -> Result<Self, String> {
        if let Some(name) = [BACKBONE_FILE, DECODER_FILE]
            .into_iter()
            .find(|name| !dir.join(name).is_file())
        {
            return Err(format!("{} has no {name}", dir.display()));
        }
        let api = Api::get(library)?;
        let [data, voices] = WORKER_FOLDERS.map(|name| dir.join(name));
        unpack(&data, &voices)
            .map_err(|error| format!("cannot write to {}: {error}", dir.display()))?;
        let backbone = c_path(&dir.join(BACKBONE_FILE))?;
        let decoder = c_path(&dir.join(DECODER_FILE))?;
        let data = c_path(&data)?;
        let mut raw = null_mut();
        // SAFETY: the paths end in NUL and outlive the call, the options are the library's own
        // with three fields changed, and `raw` outlives the call.
        let status = unsafe {
            let mut options = (api.options)();
            options.n_threads = c_int::try_from(threads).unwrap_or(0);
            options.data_dir = data.as_ptr();
            options.telemetry = 0;
            (api.model_open)(
                backbone.as_ptr(),
                decoder.as_ptr(),
                &raw const options,
                &raw mut raw,
            )
        };
        match NonNull::new(raw) {
            Some(raw) if status == OK => Ok(Self { api, raw, voices }),
            _ => Err(api.problem()),
        }
    }

    /// The voice file, its words and its language: of a voice that comes with the app, or of the
    /// folder a recording was made into.
    fn find(&self, id: &str) -> Option<(PathBuf, Reference)> {
        if find_voice(id).is_some() {
            let all: serde_json::Value = serde_json::from_str(TRANSCRIPTS).ok()?;
            let reference = Reference::from_json(all.get(id)?)?;
            return Some((self.voices.join(format!("{id}.mtv")), reference));
        }
        let folder = Path::new(id);
        let file = folder.join(VOICE_FILE);
        (folder.is_absolute() && file.is_file())
            .then(|| read_reference(folder).ok())
            .flatten()
            .map(|reference| (file, reference))
    }

    fn voice(&self, id: &str) -> Result<Voice, JobError> {
        let missing = |detail: String| JobError::Failed {
            code: SPEECH_VOICE_MISSING,
            detail,
        };
        let (file, reference) = self
            .find(id)
            .ok_or_else(|| missing("the voice is not there".to_owned()))?;
        let file = c_path(&file).map_err(failed)?;
        let transcript = c_text(&reference.transcript).map_err(failed)?;
        let language = c_text(&reference.language).map_err(failed)?;
        let mut raw = null_mut();
        // SAFETY: the model is alive, the strings end in NUL, and everything outlives the call.
        let status = unsafe {
            (self.api.voice_open)(
                self.raw.as_ptr(),
                file.as_ptr(),
                transcript.as_ptr(),
                language.as_ptr(),
                &raw mut raw,
            )
        };
        match NonNull::new(raw) {
            Some(raw) if status == OK => Ok(Voice {
                api: self.api,
                raw,
                id: id.to_owned(),
                language,
            }),
            _ => Err(missing(self.api.problem())),
        }
    }

    /// Speaks `text`, in halves when it is longer than the 30 s of one call. False when `heard`
    /// asked to stop.
    fn speak(
        &mut self,
        voice: &Voice,
        text: &str,
        heard: &mut dyn FnMut(&[f32]) -> bool,
    ) -> Result<bool, JobError> {
        let c_text = c_text(text).map_err(failed)?;
        let mut listener = Listener {
            heard: &mut *heard,
            stopped: false,
        };
        let mut audio = null_mut();
        // SAFETY: the model and its voice are alive, the strings end in NUL, and the library calls
        // `listen` only during this call and on this thread, with the pointer it got here.
        let status = unsafe {
            (self.api.speak)(
                self.raw.as_ptr(),
                voice.raw.as_ptr(),
                c_text.as_ptr(),
                voice.language.as_ptr(),
                0,
                listen,
                (&raw mut listener).cast(),
                &raw mut audio,
            )
        };
        let stopped = listener.stopped;
        // Read before the next call into the library, which clears it.
        let problem = if status == OK {
            String::new()
        } else {
            self.api.problem()
        };
        if !audio.is_null() {
            // SAFETY: the library made `audio` in this call, and nothing uses it after the free.
            unsafe {
                if (self.api.cut_short)(audio) != 0 {
                    eprintln!("hushpen-tts: NeuTTS stopped a piece of text after 30 s");
                }
                (self.api.audio_free)(audio);
            }
        }
        if stopped {
            return Ok(false);
        }
        match status {
            OK => Ok(true),
            // Only dashes or stars, for example.
            INVALID_ARG if problem.starts_with("nothing to say") => Ok(true),
            INVALID_ARG if problem.starts_with("the text is too long") => {
                let (first, second) = halves(text).ok_or_else(|| failed(problem))?;
                Ok(self.speak(voice, first, heard)? && self.speak(voice, second, heard)?)
            }
            _ => Err(failed(problem)),
        }
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        // SAFETY: the model is alive, and the session drops its voice first.
        unsafe { (self.api.model_close)(self.raw.as_ptr()) };
    }
}

fn failed(detail: String) -> JobError {
    JobError::Failed {
        code: SPEECH_FAILED,
        detail,
    }
}

struct Voice {
    api: &'static Api,
    raw: NonNull<c_void>,
    id: String,
    language: CString,
}

// SAFETY: as for `Model`, whose session is the only owner.
unsafe impl Send for Voice {}

impl Drop for Voice {
    fn drop(&mut self) {
        // SAFETY: the voice is alive, and its model is dropped after it.
        unsafe { (self.api.voice_close)(self.raw.as_ptr()) };
    }
}

struct Listener<'a> {
    heard: &'a mut dyn FnMut(&[f32]) -> bool,
    stopped: bool,
}

/// The library hands over a piece of audio. 0 stops it.
unsafe extern "C" fn listen(samples: *const f32, count: usize, listener: *mut c_void) -> c_int {
    // SAFETY: `speak` gave this pointer to its own `Listener`, and does not use it during the call.
    let listener = unsafe { &mut *listener.cast::<Listener<'_>>() };
    let samples = if samples.is_null() || count == 0 {
        &[]
    } else {
        // SAFETY: the library gives `count` samples at the pointer for the length of this call.
        unsafe { std::slice::from_raw_parts(samples, count) }
    };
    // A panic must not cross the library.
    let more = catch_unwind(AssertUnwindSafe(|| (listener.heard)(samples))).unwrap_or(false);
    listener.stopped = !more;
    c_int::from(more)
}

struct NeuTtsSession {
    /// The voice of the last job. It is before `model`, so it is dropped first.
    voice: Option<Voice>,
    model: Model,
}

impl Session for NeuTtsSession {
    fn sample_rate(&self) -> u32 {
        SAMPLE_RATE
    }

    fn speak(
        &mut self,
        text: &str,
        voice: Option<&str>,
        speed: f32,
        cancel: &CancelFlag,
        sink: &mut dyn FnMut(&[f32]),
    ) -> Result<(), JobError> {
        let id = voice.unwrap_or(DEFAULT_VOICE);
        if text.trim().is_empty() {
            return Ok(());
        }
        let voice = match self.voice.take() {
            Some(voice) if voice.id == id => voice,
            _ => self.model.voice(id)?,
        };
        let voice = self.voice.insert(voice);
        let mut whole = Vec::new();
        let spoken = self.model.speak(voice, text, &mut |samples| {
            if cancel.is_cancelled() {
                return false;
            }
            if speed == 1.0 {
                sink(samples);
            } else {
                whole.extend_from_slice(samples);
            }
            true
        })?;
        if !spoken || cancel.is_cancelled() {
            return Err(JobError::Cancelled);
        }
        if !whole.is_empty() {
            sink(&stretch(&whole, speed));
        }
        Ok(())
    }
}

/// `text` in two, at the space or the Chinese or Japanese mark nearest to its middle.
fn halves(text: &str) -> Option<(&str, &str)> {
    let middle = text.len() / 2;
    let nearest = |fits: fn(char) -> bool| {
        text.char_indices()
            .filter(|(_, letter)| fits(*letter))
            .map(|(at, letter)| at + letter.len_utf8())
            .filter(|at| *at < text.len())
            .min_by_key(|at| at.abs_diff(middle))
    };
    let at = nearest(|letter| letter.is_whitespace() || "。,、!?;:".contains(letter))
        .or_else(|| nearest(|_| true))?;
    Some(text.split_at(at))
}

/// Writes `bytes` beside `path` and renames them over it. Two workers, or two threads on a
/// phone, may unpack at the same time, and one must not read what the other has half written.
fn put(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let partial = path.with_extension(format!(
        "{}-{}.partial",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&partial, bytes)
        .and_then(|()| fs::rename(&partial, path))
        .or_else(|error| {
            let _ = fs::remove_file(&partial);
            // Windows does not replace a file that the other worker has open. It has the same bytes.
            if fs::read(path).is_ok_and(|there| there == bytes) {
                return Ok(());
            }
            Err(error)
        })
}

/// Writes the word lists into `data` and the voices into `voices`, once for each version.
fn unpack(data: &Path, voices: &Path) -> std::io::Result<()> {
    let stamp = data.join(STAMP);
    if fs::read(&stamp).is_ok_and(|text| text == VERSION.as_bytes()) {
        return Ok(());
    }
    for (language, words) in ACRONYMS {
        let folder = data.join(language);
        fs::create_dir_all(&folder)?;
        put(&folder.join("acronyms.txt"), words)?;
    }
    let mut chinese = Vec::new();
    flate2::read::GzDecoder::new(CHINESE).read_to_end(&mut chinese)?;
    put(&data.join("zh_g2p.bin"), &chinese)?;
    fs::create_dir_all(voices)?;
    for (id, bytes) in VOICE_FILES {
        put(&voices.join(format!("{id}.mtv")), bytes)?;
    }
    put(&stamp, VERSION.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_core::neutts::VOICES;

    #[test]
    fn every_voice_of_the_menu_has_its_file_and_its_words() {
        let dir = tempfile::tempdir().unwrap();
        let [data, voices] = WORKER_FOLDERS.map(|name| dir.path().join(name));
        unpack(&data, &voices).unwrap();
        let all: serde_json::Value = serde_json::from_str(TRANSCRIPTS).unwrap();
        for voice in VOICES {
            assert!(voices.join(format!("{}.mtv", voice.id)).is_file());
            let reference = Reference::from_json(&all[voice.id]).unwrap();
            assert_eq!(reference.language, voice.language, "{}", voice.id);
        }
        assert_eq!(VOICE_FILES.len(), VOICES.len());
        let chinese = fs::metadata(data.join("zh_g2p.bin")).unwrap();
        assert_eq!(chinese.len(), 14_364_384);
        // A second start writes nothing, and a new version writes all of it again.
        fs::write(data.join("zh_g2p.bin"), b"kept").unwrap();
        unpack(&data, &voices).unwrap();
        assert_eq!(fs::read(data.join("zh_g2p.bin")).unwrap(), b"kept");
        fs::write(data.join(STAMP), "1.0.0").unwrap();
        unpack(&data, &voices).unwrap();
        assert_ne!(fs::read(data.join("zh_g2p.bin")).unwrap(), b"kept");
    }

    #[test]
    fn a_reader_never_sees_a_half_written_word_list() {
        let dir = tempfile::tempdir().unwrap();
        let [data, voices] = WORKER_FOLDERS.map(|name| dir.path().join(name));
        let chinese = data.join("zh_g2p.bin");
        std::thread::scope(|scope| {
            let workers = [0; 2].map(|_| scope.spawn(|| unpack(&data, &voices).unwrap()));
            while !workers.iter().all(|worker| worker.is_finished()) {
                if let Ok(there) = fs::metadata(&chinese) {
                    assert_eq!(there.len(), 14_364_384);
                }
            }
        });
        let left = fs::read_dir(&data)
            .unwrap()
            .chain(fs::read_dir(&voices).unwrap());
        for entry in left {
            let name = entry.unwrap().file_name();
            assert!(!name.to_string_lossy().ends_with(".partial"), "{name:?}");
        }
    }

    #[test]
    fn a_long_text_is_split_between_words_or_after_a_chinese_mark() {
        assert_eq!(
            halves("one two three four"),
            Some(("one two ", "three four"))
        );
        assert_eq!(
            halves("今天很好。我们走吧"),
            Some(("今天很好。", "我们走吧"))
        );
        assert_eq!(halves("今天很好"), Some(("今天", "很好")));
        assert_eq!(halves("a"), None);
        assert_eq!(halves(""), None);
    }

    #[test]
    fn a_folder_without_the_model_and_a_missing_library_are_named() {
        let dir = tempfile::tempdir().unwrap();
        let library = Path::new("/none/libneutts.so");
        let error = Model::open(library, dir.path(), 1).err().unwrap();
        assert!(error.contains(BACKBONE_FILE), "{error}");
        fs::write(dir.path().join(BACKBONE_FILE), b"x").unwrap();
        fs::write(dir.path().join(DECODER_FILE), b"x").unwrap();
        let error = Model::open(library, dir.path(), 1).err().unwrap();
        assert!(error.contains("libneutts.so"), "{error}");
    }
}
