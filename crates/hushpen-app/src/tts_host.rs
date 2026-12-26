//! The app's side of the voice worker: starts the `hushpen-tts` child through the supervisor at
//! the first read aloud, and only when every file of the voice model is there and verified. A
//! user who never reads aloud never starts the process. The worker drops the model after the
//! idle time of `engine.idlePolicy` only when that policy is Unload.
//!
//! [`TtsHost::engine`] gives the model as a [`SpeechEngine`], so Read aloud streams and cancels
//! it. A worker crash or hang ends the chunk in a `SPEECH_*` error, never a wait without end.

use crate::worker_bin::worker_path;
use hushpen_core::catalog::ModelEntry;
use hushpen_core::error;
use hushpen_core::threads::auto_threads;
use hushpen_core::tts_protocol::TtsEngine;
use hushpen_core::{kokoro, neutts, phonon};
use hushpen_engine::{
    ChildSpec, EngineLog, Failure, Timing, TtsClient, TtsJobHandle, TtsOutcome, TtsReply, TtsSpec,
    TtsStatus, TtsWork,
};
use hushpen_speech::{Pcm, SpeechEngine, SpeechError, Voice, VoiceQuality};
use hushpen_store::data_dir::DataDir;
use hushpen_store::model_files;
use hushpen_store::voices::Library;
use serde_json::{Map, Value};
use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

/// The longest wait for the next piece of audio: a cold model load and one long sentence on a
/// slow CPU, with room to spare.
const PIECE_TIMEOUT: Duration = Duration::from_secs(30);

/// The voice model the worker runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceModel {
    Kokoro,
    Phonon,
    NeuTts,
}

impl VoiceModel {
    pub const ALL: [Self; 3] = [Self::Kokoro, Self::Phonon, Self::NeuTts];

    /// The catalog id, also the model's folder in `models/tts/`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Kokoro => kokoro::MODEL_ID,
            Self::Phonon => phonon::MODEL_ID,
            Self::NeuTts => neutts::MODEL_ID,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Kokoro => "Kokoro",
            Self::Phonon => "Phonon",
            Self::NeuTts => "NeuTTS",
        }
    }

    /// The value of the voice model setting, and the model of a read in History.
    pub fn key(self) -> &'static str {
        self.engine().as_str()
    }

    fn engine(self) -> TtsEngine {
        match self {
            Self::Kokoro => TtsEngine::Kokoro,
            Self::Phonon => TtsEngine::Phonon,
            Self::NeuTts => TtsEngine::NeuTts,
        }
    }

    /// The voices that come with the model and can speak with the parts that are downloaded.
    fn voices(self, models_dir: &Path) -> Vec<Voice> {
        let voice = |id: &str, name: String, language: &str| Voice {
            id: id.to_owned(),
            name,
            language: language.to_owned(),
            quality: VoiceQuality::Premium,
        };
        match self {
            Self::Kokoro => kokoro::VOICES
                .iter()
                .map(|each| voice(each.id, each.name(), each.language()))
                .collect(),
            Self::Phonon => phonon::VOICES
                .iter()
                .map(|each| voice(each.id, each.name.to_owned(), each.language()))
                .collect(),
            Self::NeuTts => {
                let japanese = extras(models_dir).contains(&neutts::JAPANESE_ID);
                neutts::VOICES
                    .iter()
                    .filter(|each| japanese || each.language != "ja")
                    .map(|each| voice(each.id, each.name.to_owned(), each.language))
                    .collect()
            }
        }
    }
}

struct State {
    updates: std::collections::HashSet<String>,
    client: Option<TtsClient>,
    /// The add-ons of NeuTTS that were there when the worker started. Its library looks for them
    /// only as it loads, so the worker starts again when they change.
    extras: Vec<&'static str>,
    /// The load the running worker was last given. `None` after a failed one, so the next read
    /// asks for the model again.
    applied: Option<TtsSpec>,
    idle_secs: u64,
    local_models_allowed: bool,
}

pub struct TtsHost {
    models_dir: PathBuf,
    /// The voices the user made.
    library: Library,
    log_path: PathBuf,
    program: PathBuf,
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl TtsHost {
    /// Starts nothing. The first [`SpeechEngine::speak`] of a model starts the worker.
    pub fn new(data: &DataDir) -> Self {
        Self::with_program(data, worker_path("hushpen-tts", "HUSHPEN_TTS_BIN"))
    }

    pub(crate) fn with_program(data: &DataDir, program: PathBuf) -> Self {
        Self {
            models_dir: data.tts_models_dir(),
            library: Library::new(data.voices_dir()),
            log_path: data.tts_log_path(),
            program,
            state: Arc::new(Mutex::new(State {
                updates: Default::default(),
                local_models_allowed: true,
                client: None,
                extras: Vec::new(),
                applied: None,
                idle_secs: hushpen_core::tts_protocol::DEFAULT_IDLE_SECS,
            })),
        }
    }

    /// `model` as an engine of Read aloud.
    pub fn engine(self: &Arc<Self>, model: VoiceModel) -> Arc<dyn SpeechEngine> {
        Arc::new(ModelVoice {
            host: Arc::clone(self),
            model,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    pub(crate) fn set_updating(&self, id: &str, active: bool) {
        let mut state = self.lock();
        if active {
            state.updates.insert(id.to_owned());
        } else {
            state.updates.remove(id);
        }
    }

    pub(crate) fn updating(&self, model: VoiceModel) -> bool {
        self.lock().updates.contains(model.id())
    }

    /// A successful retry replaces the fallback at the same path. The worker
    /// would otherwise treat the next load as an idle timeout change.
    pub(crate) fn replaced(&self, dir: &Path) {
        let mut state = self.lock();
        if state.applied.as_ref().is_some_and(|spec| spec.dir == dir) {
            state.applied = None;
            if let Some(client) = &state.client {
                client.unload();
            }
        }
    }

    fn not_installed(&self, model: VoiceModel) -> SpeechError {
        let detail = if self.updating(model) {
            format!("the {} voice model {UPDATING}", model.name())
        } else {
            format!("the {} voice model is not downloaded", model.name())
        };
        SpeechError::new(error::SPEECH_UNAVAILABLE, detail)
    }

    /// Exercise the candidate in a separate worker so even a native crash leaves
    /// the installed model and any active reader alone.
    pub(crate) fn check_kokoro(&self, dir: &Path) -> Result<(), String> {
        let mut spec = TtsSpec::new(TtsEngine::Kokoro, dir.to_owned());
        spec.threads = auto_threads(std::thread::available_parallelism().map_or(2, usize::from));
        let client = self.start_client();
        let result = client.load_model(spec).wait_timeout(PIECE_TIMEOUT);
        client.shutdown();
        result
            .ok_or("Kokoro load timed out")?
            .map(|_| ())
            .map_err(|failure| failure.detail)
    }

    /// The worker's status, or `None` while none runs.
    pub fn status(&self) -> Option<TtsStatus> {
        self.lock().client.as_ref().map(TtsClient::status)
    }

    /// Updates a loaded model's idle timer without starting an unused voice worker.
    pub fn apply_settings(&self, settings: &Map<String, Value>) {
        {
            let mut state = self.lock();
            state.local_models_allowed = crate::remote_jobs::local_models_allowed(settings);
            if !state.local_models_allowed {
                state.applied = None;
                if let Some(client) = state.client.take() {
                    std::thread::spawn(move || client.shutdown());
                }
                return;
            }
        }
        let secs = hushpen_core::idle::for_worker(
            settings,
            hushpen_core::idle::Worker::Voice,
            hushpen_core::os::Os::current().capabilities(false, false),
        )
        .secs;
        let update = {
            let mut state = self.lock();
            if state.idle_secs == secs {
                return;
            }
            state.idle_secs = secs;
            match (state.client.clone(), state.applied.clone()) {
                (Some(client), Some(mut spec)) if client.status().model.is_some() => {
                    spec.idle_secs = secs;
                    state.applied = Some(spec.clone());
                    Some((client, spec))
                }
                _ => None,
            }
        };
        if let Some((client, spec)) = update {
            let handle = client.load_model(spec);
            std::thread::spawn(move || {
                if let Err(failure) = handle.wait() {
                    log::warn!("TTS_IDLE_FAILED {} {}", failure.code, failure.detail);
                }
            });
        }
    }

    /// The running worker with `model` loaded or loading. Starts the worker on first use.
    fn client(&self, model: VoiceModel) -> Result<TtsClient, SpeechError> {
        let cpus = std::thread::available_parallelism().map_or(2, usize::from);
        let mut wanted =
            wanted_load(&self.models_dir, model, cpus).ok_or_else(|| self.not_installed(model))?;
        let mut state = self.lock();
        if !state.local_models_allowed {
            return Err(SpeechError::new(
                hushpen_core::error::SPEECH_UNAVAILABLE,
                "Models are turned off on this computer.",
            ));
        }
        wanted.idle_secs = state.idle_secs;
        if model == VoiceModel::NeuTts {
            let extras = extras(&self.models_dir);
            if state.extras != extras {
                state.extras = extras;
                state.applied = None;
                if let Some(client) = state.client.take() {
                    std::thread::spawn(move || client.shutdown());
                }
            }
        }
        let client = state
            .client
            .get_or_insert_with(|| self.start_client())
            .clone();
        if state.applied.as_ref() != Some(&wanted) {
            state.applied = Some(wanted.clone());
            let handle = client.load_model(wanted.clone());
            let shared = Arc::clone(&self.state);
            // The wait must not block the caller; the outcome needs a log line.
            std::thread::spawn(move || match handle.wait() {
                Ok(done) => log::info!("TTS_MODEL_LOADED model={} ms={}", done.model, done.ms),
                Err(failure) => {
                    log::warn!("TTS_MODEL_FAILED {} {}", failure.code, failure.detail);
                    let mut state = lock(&shared);
                    if state.applied.as_ref() == Some(&wanted) {
                        state.applied = None;
                    }
                }
            });
        }
        Ok(client)
    }

    fn start_client(&self) -> TtsClient {
        let log = EngineLog::open_scoped(&self.log_path, "tts").unwrap_or_else(|error| {
            log::warn!("TTS_LOG_OFF could not open tts.log: {error}");
            EngineLog::discard()
        });
        let spec = ChildSpec {
            program: self.program.clone(),
            args: Vec::<OsString>::new(),
        };
        TtsClient::start(spec, Timing::default(), log)
    }

    /// Stops the worker. Safe to call twice.
    pub fn shutdown(&self) {
        let client = {
            let mut state = self.lock();
            state.applied = None;
            state.client.take()
        };
        if let Some(client) = client {
            client.shutdown();
        }
    }
}

/// One voice model of the worker, as Read aloud sees it.
struct ModelVoice {
    host: Arc<TtsHost>,
    model: VoiceModel,
}

impl SpeechEngine for ModelVoice {
    fn available(&self) -> bool {
        downloaded(&self.host.models_dir, self.model)
    }

    fn voices(&self) -> Result<Vec<Voice>, SpeechError> {
        if !downloaded(&self.host.models_dir, self.model) {
            return Err(self.host.not_installed(self.model));
        }
        Ok(self.model.voices(&self.host.models_dir))
    }

    fn speak(&self, text: &str, voice: Option<&str>, speed: f32) -> Result<Pcm, SpeechError> {
        let mut pcm = Pcm {
            rate: kokoro::SAMPLE_RATE,
            samples: Vec::new(),
        };
        self.speak_into(text, voice, speed, &mut |piece| {
            pcm.rate = piece.rate;
            pcm.samples.extend(piece.samples);
            true
        })?;
        Ok(pcm)
    }

    fn speak_into(
        &self,
        text: &str,
        voice: Option<&str>,
        speed: f32,
        sink: &mut dyn FnMut(Pcm) -> bool,
    ) -> Result<(), SpeechError> {
        let job = self.host.client(self.model)?.run(TtsWork {
            text: text.to_owned(),
            voice: voice.map(|id| self.worker_voice(id)),
            speed,
        });
        loop {
            match job.next(PIECE_TIMEOUT) {
                Some(TtsReply::Progress(audio)) => {
                    let piece = Pcm {
                        rate: audio.sample_rate,
                        samples: audio.samples,
                    };
                    if !sink(piece) {
                        job.cancel();
                        drain(&job);
                        return Ok(());
                    }
                }
                Some(TtsReply::End(TtsOutcome::Done(_))) => return Ok(()),
                Some(TtsReply::End(TtsOutcome::Cancelled)) => {
                    return Err(SpeechError::failed("the voice worker cancelled the chunk"));
                }
                Some(TtsReply::End(TtsOutcome::Failed(failure))) => {
                    return Err(speech_error(&failure));
                }
                None => {
                    job.cancel();
                    return Err(SpeechError::failed(
                        "the voice worker sent no audio in time",
                    ));
                }
            }
        }
    }
}

impl ModelVoice {
    /// What the worker takes for voice `id`: the folder of a voice the user made, else the id.
    fn worker_voice(&self, id: &str) -> String {
        if self.model == VoiceModel::NeuTts
            && neutts::find_voice(id).is_none()
            && let Some(folder) = self.host.library.folder(id)
        {
            return folder.to_string_lossy().into_owned();
        }
        id.to_owned()
    }
}

/// The ids of the downloaded add-ons of NeuTTS.
fn extras(models_dir: &Path) -> Vec<&'static str> {
    let extras = hushpen_core::catalog::embedded().voice_extras.iter();
    extras
        .filter(|entry| entry_ready(models_dir, entry))
        .map(|entry| entry.id.as_str())
        .collect()
}

/// The longest a voice takes to be made on a slow computer, with room to spare.
const MAKE_TIMEOUT: Duration = Duration::from_secs(180);

/// Makes the voice of the recording in `folder` in a worker process of its own, so the encoder's
/// memory is free again after. Returns the library's warnings ([`neutts::warning`]) or why there
/// is no voice. Blocks for some seconds.
pub fn make_voice(models_dir: &Path, folder: &Path) -> Result<u32, String> {
    let program = worker_path("hushpen-tts", "HUSHPEN_TTS_BIN");
    make_voice_with(&program, models_dir, folder, MAKE_TIMEOUT)
}

fn make_voice_with(
    program: &Path,
    models_dir: &Path,
    folder: &Path,
    timeout: Duration,
) -> Result<u32, String> {
    let model = models_dir.join(neutts::MODEL_ID);
    let mut command = Command::new(program);
    command
        .arg("--make-voice")
        .arg(&model)
        .arg(model.join(neutts::ENCODER_FILE))
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: a worker of the windowless app opens no console window.
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("the voice worker did not start: {error}"))?;
    let (send, answer) = mpsc::channel();
    if let Some(mut output) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = output.read_to_string(&mut text);
            let _ = send.send(text);
        });
    }
    let answer = answer.recv_timeout(timeout);
    // After an answer the process is ending by itself; without one it is stuck.
    if answer.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let answer = answer.map_err(|_| "the voice worker did not answer in time".to_owned())?;
    let last = answer.lines().last().unwrap_or_default();
    match (last.strip_prefix("done "), last.strip_prefix("error ")) {
        (Some(warnings), _) => Ok(warnings.trim().parse().unwrap_or(0)),
        (_, Some(why)) => Err(why.to_owned()),
        _ => Err("the voice worker stopped early".to_owned()),
    }
}

/// Waits for a cancelled job to end, so the next chunk never meets its last audio.
fn drain(job: &TtsJobHandle) {
    while let Some(TtsReply::Progress(_)) = job.next(PIECE_TIMEOUT) {}
}

/// The end of the detail of an unavailable voice model whose files are an earlier version that
/// Models is replacing. Read aloud tells it from a model that is not downloaded.
pub const UPDATING: &str = "is updating";

/// The worker's code as a Read aloud code. The worker's own code stays in the detail. Never
/// `SPEECH_UNAVAILABLE`, which asks for a download: a job runs only with the model on disk.
fn speech_error(failure: &Failure) -> SpeechError {
    let code = match failure.code.as_str() {
        error::SPEECH_VOICE_MISSING => error::SPEECH_VOICE_MISSING,
        error::SPEECH_NO_TEXT => error::SPEECH_NO_TEXT,
        _ => error::SPEECH_FAILED,
    };
    SpeechError::new(code, format!("{} {}", failure.code, failure.detail))
}

/// Whether every file of `model` is there with a matching `.verified` stamp.
pub fn downloaded(models_dir: &Path, model: VoiceModel) -> bool {
    hushpen_core::catalog::embedded()
        .voice(model.id())
        .is_some_and(|entry| {
            entry_ready(models_dir, entry)
                || crate::models::files::fallback_ready(&models_dir.join(model.id()), entry)
        })
}

fn entry_ready(models_dir: &Path, entry: &ModelEntry) -> bool {
    let dir = models_dir.join(entry.voice_folder());
    entry.files.iter().all(|file| {
        model_files::check(&dir.join(&file.file), file.bytes, &file.sha256)
            == model_files::Check::Ready
    })
}

/// The load for `model`, or `None` while it is not [`downloaded`].
pub fn wanted_load(models_dir: &Path, model: VoiceModel, cpus: usize) -> Option<TtsSpec> {
    downloaded(models_dir, model).then(|| TtsSpec {
        threads: auto_threads(cpus),
        ..TtsSpec::new(model.engine(), models_dir.join(model.id()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_only_settings_refuse_a_downloaded_voice_without_starting_a_worker() {
        let directory = tempfile::tempdir().unwrap();
        let data = DataDir::open(directory.path().join("data")).unwrap();
        stamped_model(&data.tts_models_dir(), VoiceModel::Kokoro);
        let host = TtsHost::with_program(&data, directory.path().join("missing-worker"));
        let values = serde_json::json!({"remote.enabled":true,"remote.noLocalModels":true});
        host.apply_settings(values.as_object().unwrap());
        let problem = host
            .client(VoiceModel::Kokoro)
            .err()
            .expect("local models are off");
        assert_eq!(problem.code, hushpen_core::error::SPEECH_UNAVAILABLE);
        assert!(host.status().is_none());
    }

    fn stamped_model(models_dir: &Path, model: VoiceModel) -> PathBuf {
        let dir = models_dir.join(model.id());
        std::fs::create_dir_all(&dir).unwrap();
        let entry = hushpen_core::catalog::embedded().voice(model.id()).unwrap();
        for file in &entry.files {
            let path = dir.join(&file.file);
            std::fs::File::create(&path)
                .unwrap()
                .set_len(file.bytes)
                .unwrap();
            model_files::write_stamp(&path, &file.sha256).unwrap();
        }
        dir
    }

    #[test]
    fn japanese_voices_need_their_dictionary_and_an_own_voice_is_its_folder() {
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::open(root.path()).unwrap();
        let dir = stamped_model(&data.tts_models_dir(), VoiceModel::NeuTts);
        let host = host(&data);
        let japanese = || {
            let voices = host.engine(VoiceModel::NeuTts).voices().unwrap();
            voices.iter().any(|voice| voice.language == "ja")
        };
        assert!(!japanese());
        let entry = hushpen_core::catalog::embedded()
            .voice_extra(neutts::JAPANESE_ID)
            .unwrap();
        for file in &entry.files {
            let path = dir.join(&file.file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let file_on_disk = std::fs::File::create(&path).unwrap();
            file_on_disk.set_len(file.bytes).unwrap();
            model_files::write_stamp(&path, &file.sha256).unwrap();
        }
        assert!(japanese());

        let voice = ModelVoice {
            host: Arc::clone(&host),
            model: VoiceModel::NeuTts,
        };
        assert_eq!(voice.worker_voice("amelia"), "amelia");
        let own = data.voices_dir().join("v12");
        assert_eq!(voice.worker_voice("v12"), own.to_string_lossy());
        assert_eq!(voice.worker_voice("../v12"), "../v12", "never a path");
    }

    #[cfg(unix)]
    #[test]
    fn the_voice_maker_gives_warnings_or_a_reason_and_never_hangs() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let run = |name: &str, body: &str, timeout: Duration| {
            let program = dir.path().join(name);
            std::fs::write(&program, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            make_voice_with(&program, dir.path(), dir.path(), timeout)
        };
        let long = Duration::from_secs(20);
        assert_eq!(run("good", "echo 'done 17'", long), Ok(17));
        assert_eq!(
            run("bad", "echo 'error too short'; exit 1", long),
            Err("too short".into())
        );
        assert!(run("dies", "exit 9", long).unwrap_err().contains("early"));
        let stuck = run("stuck", "exec sleep 30", Duration::from_millis(200));
        assert!(stuck.unwrap_err().contains("in time"));
    }

    #[test]
    fn a_stamp_from_an_older_kokoro_revision_does_not_enable_the_voice() {
        let models = tempfile::tempdir().unwrap();
        let dir = stamped_model(models.path(), VoiceModel::Kokoro);
        let path = dir.join(kokoro::MODEL_FILE);
        model_files::write_stamp(
            &path,
            "4b86207ef680e394d8343bee22dfc4c512e5c707c6d9578e3f35ab09bffd6b36",
        )
        .unwrap();
        assert!(model_files::is_verified(&path), "the old stamp is intact");
        assert!(!downloaded(models.path(), VoiceModel::Kokoro));
        assert_eq!(wanted_load(models.path(), VoiceModel::Kokoro, 2), None);
    }

    #[test]
    fn old_weights_only_read_as_updating_during_an_active_transfer() {
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::open(root.path()).unwrap();
        let host = host(&data);
        let models = data.tts_models_dir();
        let dir = stamped_model(&models, VoiceModel::Kokoro);
        let path = dir.join(kokoro::MODEL_FILE);
        let old = hushpen_core::catalog::embedded()
            .voice(kokoro::MODEL_ID)
            .unwrap()
            .files[0]
            .replaces[0]
            .clone();
        let detail = || host.not_installed(VoiceModel::Kokoro).detail;

        std::fs::File::create(&path)
            .unwrap()
            .set_len(old.bytes)
            .unwrap();
        model_files::write_stamp(&path, &old.sha256).unwrap();
        assert!(!downloaded(&models, VoiceModel::Kokoro));
        assert!(detail().ends_with("is not downloaded"));
        host.set_updating(kokoro::MODEL_ID, true);
        assert!(detail().ends_with(UPDATING));
        host.set_updating(kokoro::MODEL_ID, false);
        assert!(detail().ends_with("is not downloaded"));

        let entry = hushpen_core::catalog::embedded()
            .voice(kokoro::MODEL_ID)
            .unwrap();
        crate::models::files::reject(&dir, entry);
        let fallback = wanted_load(&models, VoiceModel::Kokoro, 2).unwrap();
        host.lock().applied = Some(fallback);
        host.replaced(&models.join(VoiceModel::Phonon.id()));
        assert!(host.lock().applied.is_some());
        host.replaced(&dir);
        assert!(host.lock().applied.is_none());
        std::fs::File::create(&path).unwrap().set_len(10).unwrap();
        assert!(wanted_load(&models, VoiceModel::Kokoro, 2).is_none());
        assert!(detail().ends_with("is not downloaded"));
    }

    fn host(data: &DataDir) -> Arc<TtsHost> {
        Arc::new(TtsHost::with_program(data, PathBuf::from("/bin/sh")))
    }

    #[test]
    fn idle_settings_never_start_an_unused_voice_worker() {
        let data_dir = tempfile::tempdir().unwrap();
        let data = DataDir::open(data_dir.path()).unwrap();
        let host = host(&data);
        for (policy, secs) in [("keep", 0), ("pageout", 0), ("unload", 1800)] {
            let values = serde_json::json!({"engine.idlePolicy": policy, "engine.idleMinutes": 30});
            host.apply_settings(values.as_object().unwrap());
            assert_eq!(host.lock().idle_secs, secs);
            assert!(host.status().is_none());
        }
    }

    #[test]
    fn a_verified_model_gives_its_folder_its_engine_and_the_threads() {
        let models = tempfile::tempdir().unwrap();
        let dir = stamped_model(models.path(), VoiceModel::Kokoro);
        let wanted = wanted_load(models.path(), VoiceModel::Kokoro, 16).unwrap();
        assert_eq!(wanted.dir, dir);
        assert_eq!(wanted.engine, TtsEngine::Kokoro);
        assert_eq!(wanted.threads, 8);
        assert_eq!(wanted.idle_secs, 300);
        assert_eq!(
            wanted_load(models.path(), VoiceModel::Kokoro, 2)
                .unwrap()
                .threads,
            2
        );
    }

    #[test]
    fn one_missing_or_changed_file_wants_no_worker() {
        let models = tempfile::tempdir().unwrap();
        assert_eq!(wanted_load(models.path(), VoiceModel::Kokoro, 4), None);
        let dir = stamped_model(models.path(), VoiceModel::Kokoro);
        std::fs::write(dir.join(kokoro::TOKENS_FILE), b"changed tokens").unwrap();
        assert_eq!(wanted_load(models.path(), VoiceModel::Kokoro, 4), None);
        stamped_model(models.path(), VoiceModel::Kokoro);
        std::fs::remove_file(dir.join(kokoro::VOICES_FILE)).unwrap();
        assert_eq!(wanted_load(models.path(), VoiceModel::Kokoro, 4), None);
    }

    #[test]
    fn an_install_with_the_retired_lexicon_stays_downloaded() {
        let models = tempfile::tempdir().unwrap();
        let dir = stamped_model(models.path(), VoiceModel::Kokoro);
        for name in kokoro::RETIRED_FILES {
            std::fs::write(dir.join(name), b"old sherpa lexicon").unwrap();
        }
        assert!(wanted_load(models.path(), VoiceModel::Kokoro, 4).is_some());
    }

    #[test]
    fn without_the_model_there_are_no_voices_and_no_worker() {
        let data_dir = tempfile::tempdir().unwrap();
        let data = DataDir::open(data_dir.path()).unwrap();
        let host = host(&data);
        let engine = host.engine(VoiceModel::Kokoro);
        assert_eq!(engine.voices().unwrap_err().code, error::SPEECH_UNAVAILABLE);
        let refused = engine.speak("Hello.", None, 1.0).unwrap_err();
        assert_eq!(refused.code, error::SPEECH_UNAVAILABLE);
        assert!(refused.detail.contains("Kokoro"), "{}", refused.detail);
        assert!(host.status().is_none(), "nothing starts without the model");
    }

    #[test]
    fn with_the_model_the_english_voices_are_listed() {
        let data_dir = tempfile::tempdir().unwrap();
        let data = DataDir::open(data_dir.path()).unwrap();
        stamped_model(&data.tts_models_dir(), VoiceModel::Kokoro);
        let host = host(&data);
        assert!(host.engine(VoiceModel::Phonon).voices().is_err());
        stamped_model(&data.tts_models_dir(), VoiceModel::Phonon);
        let voices = host.engine(VoiceModel::Phonon).voices().unwrap();
        assert_eq!(voices.len(), phonon::VOICES.len());
        let voices = host.engine(VoiceModel::Kokoro).voices().unwrap();
        assert_eq!(voices.len(), kokoro::VOICES.len());
        let heart = voices
            .iter()
            .find(|v| v.id == kokoro::DEFAULT_VOICE)
            .unwrap();
        assert_eq!(
            (heart.name.as_str(), heart.language.as_str()),
            ("Heart", "en-US")
        );
        assert!(host.status().is_none(), "listing voices starts no worker");
    }

    /// A paragraph of 150 words, for the time to the first audio.
    const PARAGRAPH: &str = "When you select a long email and press the read aloud shortcut, \
        Hushpen should start talking almost at once, because nobody wants to sit in silence \
        while a whole page of text turns into speech before the first word plays. The voice \
        model runs on this computer, so every sentence costs real work on the processor. That \
        is why the reader splits the text into short pieces and speaks the first one while the \
        rest is still being made. A short opening piece comes out fast, and the longer pieces \
        that follow have time to finish before the sound reaches them. If the processor is \
        busy with something else, the reader still keeps a few sentences ready ahead of the \
        voice, so there are no gaps at all between them. Pressing Escape or the shortcut again stops \
        the voice straight away, without a click, and the small reading pill closes.";

    /// Measures the time from a read to its first audio with the real Kokoro model, through the
    /// worker and the chunking of Read aloud. `HUSHPEN_TEST_TTS_DIR` is the model folder,
    /// `HUSHPEN_TTS_BIN` the worker (debug builds also need `HUSHPEN_TTS_RUNTIME_DIR`).
    #[test]
    #[ignore = "needs the Kokoro model and the worker"]
    fn first_audio_of_a_long_paragraph() {
        use hushpen_speech::{SpeechEvent, synthesize};
        use std::time::Instant;
        let model = PathBuf::from(std::env::var_os("HUSHPEN_TEST_TTS_DIR").unwrap());
        let program = PathBuf::from(std::env::var_os("HUSHPEN_TTS_BIN").unwrap());
        let root = tempfile::tempdir().unwrap();
        let data = DataDir::open(root.path()).unwrap();
        std::fs::create_dir_all(data.tts_models_dir()).unwrap();
        #[cfg(unix)]
        use std::os::unix::fs::symlink as symlink_dir;
        #[cfg(windows)]
        use std::os::windows::fs::symlink_dir;
        symlink_dir(&model, data.tts_models_dir().join(VoiceModel::Kokoro.id())).unwrap();
        let host = Arc::new(TtsHost::with_program(&data, program));
        let engine = host.engine(VoiceModel::Kokoro);
        assert_eq!(PARAGRAPH.split_whitespace().count(), 150);
        let mut warm = Vec::new();
        for run in 0..6 {
            let started = Instant::now();
            let synthesis = synthesize(Arc::clone(&engine), PARAGRAPH.into(), None, 1.0);
            let (mut first, mut audio) = (None, 0usize);
            // Playback as the player does it: a piece that comes after the sound ran out
            // leaves a gap of silence.
            let (mut played_to, mut gaps) = (0.0f64, 0.0f64);
            loop {
                match synthesis.events().recv().unwrap() {
                    SpeechEvent::Audio { samples, .. } => {
                        let now = started.elapsed().as_secs_f64();
                        if first.is_some() && now > played_to {
                            gaps += now - played_to;
                        }
                        first.get_or_insert_with(|| started.elapsed());
                        played_to = played_to.max(now)
                            + samples.len() as f64 / f64::from(hushpen_speech::SAMPLE_RATE);
                        audio += samples.len();
                    }
                    SpeechEvent::Done => break,
                    other => panic!("{other:?}"),
                }
            }
            let first = first.unwrap().as_millis();
            let total = started.elapsed().as_millis();
            let seconds = audio as f64 / f64::from(hushpen_speech::SAMPLE_RATE);
            let gap_ms = (gaps * 1000.0) as u64;
            println!(
                "run {run}: first_audio_ms={first} all_ms={total} audio_s={seconds:.1} gap_ms={gap_ms}"
            );
            if run > 0 {
                warm.push(first);
            }
        }
        warm.sort_unstable();
        println!("warm median first_audio_ms={}", warm[warm.len() / 2]);
        host.shutdown();
    }

    /// A worker that dies while it loads the model. The supervisor starts it again without a
    /// model, so the next read must ask for the model once more.
    #[cfg(unix)]
    #[test]
    fn a_crash_while_the_model_loads_does_not_stop_the_next_load() {
        use std::os::unix::fs::PermissionsExt;
        let data_dir = tempfile::tempdir().unwrap();
        let data = DataDir::open(data_dir.path()).unwrap();
        stamped_model(&data.tts_models_dir(), VoiceModel::Kokoro);
        let ready = data_dir.path().join("ready");
        let message = serde_json::json!({"type": "ready", "version": "test",
            "protocol": hushpen_core::tts_protocol::TTS_PROTOCOL_VERSION});
        let mut file = std::fs::File::create(&ready).unwrap();
        hushpen_core::protocol::write_json(&mut file, &message).unwrap();
        let program = data_dir.path().join("dies-while-loading");
        let script = format!("#!/bin/sh\ncat '{}'\nsleep 0.3\nexit 1\n", ready.display());
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();

        let host = Arc::new(TtsHost::with_program(&data, program));
        let refused = host
            .engine(VoiceModel::Kokoro)
            .speak("Hello.", None, 1.0)
            .unwrap_err();
        assert_eq!(refused.code, error::SPEECH_FAILED);
        assert!(
            refused.detail.starts_with(error::TTS_CRASHED),
            "{refused:?}"
        );
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while host.lock().applied.is_some() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(host.lock().applied.is_none(), "the next read loads again");
        host.shutdown();
    }

    #[test]
    fn worker_codes_become_read_aloud_codes() {
        let cases = [
            (error::SPEECH_VOICE_MISSING, error::SPEECH_VOICE_MISSING),
            (error::SPEECH_NO_TEXT, error::SPEECH_NO_TEXT),
            (error::TTS_LOAD_FAILED, error::SPEECH_FAILED),
            (error::TTS_UNAVAILABLE, error::SPEECH_FAILED),
            (error::TTS_NO_MODEL, error::SPEECH_FAILED),
            (error::TTS_CRASHED, error::SPEECH_FAILED),
        ];
        for (worker, speech) in cases {
            let failure = Failure::new(worker, "why");
            let mapped = speech_error(&failure);
            assert_eq!(mapped.code, speech);
            assert!(mapped.detail.starts_with(worker), "{}", mapped.detail);
        }
    }
}
