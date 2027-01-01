use crate::{MobileError, lock};
use hushpen_core::catalog;
use hushpen_core::idle::Idle;
use hushpen_core::language::AUTO;
use hushpen_engine::{
    EngineClient, EngineLog, ImportSpec, InProcess, JobHandle, JobOutcome, Link, LoadSpec, Timing,
    TranscribeSpec,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const JOB_TIMEOUT: Duration = Duration::from_secs(300);
const IMPORT_TIMEOUT: Duration = Duration::from_secs(2 * 3600);

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Transcript {
    pub text: String,
    pub language: String,
    pub audio_ms: u64,
}

#[uniffi::export(with_foreign)]
pub trait LivePartial: Send + Sync {
    fn text(&self, text: String);
}

enum Job {
    /// The flag says that the language of the result was only guessed, so nobody heard it.
    Live(JobHandle, bool),
    Active(u64),
}

#[derive(uniffi::Object)]
pub struct Engine {
    data: PathBuf,
    client: EngineClient,
    job: Mutex<Option<Job>>,
    model: Mutex<Option<String>>,
    threads: AtomicU32,
    operation: Mutex<()>,
}

#[uniffi::export]
impl Engine {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data_dir);
        if !data.is_absolute() {
            return Err(MobileError::invalid("data folder must be absolute"));
        }
        std::fs::create_dir_all(&data).map_err(MobileError::failed)?;
        let detector = data.join("cache/resources").join(catalog::VAD_FILE);
        hushpen_store::model_files::install_bundled(
            &detector,
            include_bytes!("../../../assets/ggml-silero-v5.1.2.bin"),
            catalog::VAD_SHA256,
        )
        .map_err(MobileError::failed)?;
        let log = EngineLog::open(&data.join("logs/engine.log")).map_err(MobileError::failed)?;
        Ok(Arc::new(Self {
            data,
            client: EngineClient::start_link(
                Link::InProcess(InProcess::speech_with_detector(detector)),
                Timing::default(),
                log,
            ),
            job: Mutex::new(None),
            model: Mutex::new(None),
            threads: AtomicU32::new(0),
            operation: Mutex::new(()),
        }))
    }

    pub fn set_threads(&self, threads: u32) -> Result<(), MobileError> {
        let _operation = self.begin()?;
        if self.threads.swap(threads, Ordering::AcqRel) != threads {
            self.client.unload();
        }
        Ok(())
    }

    pub fn load(&self, model_id: String) -> Result<(), MobileError> {
        let _operation = self.begin()?;
        let entry = crate::models::phone_model(&model_id)?;
        let file = entry
            .files
            .first()
            .ok_or_else(|| MobileError::failed("model has no file"))?;
        let path = self.data.join("models/whisper").join(&file.file);
        if hushpen_store::model_files::check(&path, file.bytes, &file.sha256)
            != hushpen_store::model_files::Check::Ready
        {
            return Err(MobileError::failed("download and verify the model first"));
        }
        self.client
            .load_model(LoadSpec {
                path,
                gpu: hushpen_engine::gpu_for_load(),
                threads: thread_count(
                    self.threads.load(Ordering::Acquire),
                    std::thread::available_parallelism().map_or(2, usize::from),
                    crate::threads::auto_threads(),
                ),
                idle: Idle::KEEP,
                keep: false,
            })
            .wait_timeout(Duration::from_secs(120))
            .ok_or_else(|| MobileError::failed("speech model load timed out"))?
            .map_err(|failure| MobileError::coded(&failure.code, &failure.detail))?;
        *lock(&self.model) = Some(model_id);
        Ok(())
    }

    pub fn transcribe(
        &self,
        wav_path: String,
        language: Option<String>,
    ) -> Result<Transcript, MobileError> {
        let _operation = self.begin()?;
        self.run(recording(&wav_path)?, language, None)
    }

    pub fn transcribe_with(
        &self,
        wav_path: String,
        language: Option<String>,
        prompt: Option<String>,
    ) -> Result<Transcript, MobileError> {
        let _operation = self.begin()?;
        let language = self.language(language.as_deref(), false);
        self.run(recording(&wav_path)?, language, prompt)
    }

    pub fn import_file(
        &self,
        path: String,
        language: Option<String>,
        prompt: Option<String>,
    ) -> Result<Transcript, MobileError> {
        let _operation = self.begin()?;
        let spec = ImportSpec {
            path: recording(&path)?,
            language: self.language(language.as_deref(), false),
            prompt,
            translate: false,
        };
        let job = self.start_job(|| self.client.import(spec, None));
        let outcome = outcome_within(&job, IMPORT_TIMEOUT);
        *lock(&self.job) = None;
        outcome
    }

    pub fn start_live(
        &self,
        wav_path: String,
        language: Option<String>,
        prompt: Option<String>,
        partial: Arc<dyn LivePartial>,
    ) -> Result<u64, MobileError> {
        let _operation = self.begin()?;
        let spec = TranscribeSpec {
            wav_path: recording(&wav_path)?,
            language: self.language(language.as_deref(), true),
            prompt,
        };
        let (model, setting) = self.model_and_setting(language.as_deref());
        let guessed = hushpen_engine::live_language_is_a_guess(&model, setting);
        let mut current = lock(&self.job);
        let job = self
            .client
            .transcribe_live(spec, Arc::new(move |text| partial.text(text)));
        let id = job.id();
        *current = Some(Job::Live(job, guessed));
        Ok(id)
    }

    pub fn finish_live(&self, job: u64) -> Result<Transcript, MobileError> {
        let _operation = lock(&self.operation);
        // Keep the same job visible to cancel throughout the handoff.
        let mut current = lock(&self.job);
        let Some(Job::Live(job, guessed)) =
            current.take_if(|state| matches!(state, Job::Live(live, _) if live.id() == job))
        else {
            return Err(MobileError::failed("dictation cancelled"));
        };
        *current = Some(Job::Active(job.id()));
        drop(current);
        job.finish_live();
        let mut outcome = outcome(&job);
        *lock(&self.job) = None;
        if guessed && let Ok(transcript) = &mut outcome {
            transcript.language = "und".into();
        }
        outcome
    }

    pub fn cancel(&self) {
        let current = lock(&self.job).take();
        match current {
            Some(Job::Active(id)) => self.client.cancel(id),
            Some(Job::Live(job, _)) => job.cancel(),
            None => {}
        }
        // A model that waits for its next step sees the cancel only after the wait.
        hushpen_core::pace::skip();
    }

    pub fn unload(&self) -> Result<(), MobileError> {
        let _operation = self.begin()?;
        self.client.unload();
        Ok(())
    }

    pub fn shutdown(&self) {
        self.client.shutdown();
    }
}

impl Engine {
    fn begin(&self) -> Result<MutexGuard<'_, ()>, MobileError> {
        let busy = || MobileError::failed("speech engine is busy");
        let operation = self.operation.try_lock().map_err(|_| busy())?;
        if lock(&self.job).is_some() {
            return Err(busy());
        }
        Ok(operation)
    }

    fn start_job(&self, start: impl FnOnce() -> JobHandle) -> JobHandle {
        let mut current = lock(&self.job);
        let job = start();
        *current = Some(Job::Active(job.id()));
        job
    }

    /// The loaded model, and `setting` when that model knows the language, else Auto.
    fn model_and_setting<'a>(&self, setting: Option<&'a str>) -> (String, &'a str) {
        let model = lock(&self.model).clone().unwrap_or_default();
        let setting = setting
            .filter(|code| {
                catalog::embedded()
                    .whisper(&model)
                    .is_some_and(|entry| entry.supports_language(code))
            })
            .unwrap_or(AUTO);
        (model, setting)
    }

    fn language(&self, setting: Option<&str>, live: bool) -> Option<String> {
        let (model, setting) = self.model_and_setting(setting);
        if live && model == catalog::SPEECH_UNIFIED {
            hushpen_engine::live_language(setting)
        } else {
            hushpen_engine::dictation_language(&model, setting)
        }
    }

    fn run(
        &self,
        wav_path: PathBuf,
        language: Option<String>,
        prompt: Option<String>,
    ) -> Result<Transcript, MobileError> {
        let job = self.start_job(|| {
            self.client.transcribe(TranscribeSpec {
                wav_path,
                language,
                prompt,
            })
        });
        let outcome = outcome(&job);
        *lock(&self.job) = None;
        outcome
    }
}

fn thread_count(setting: u32, cpus: usize, auto: usize) -> usize {
    match setting {
        0 => auto.min(crate::threads::MOST),
        count => (count as usize).min(cpus.max(1)),
    }
}

fn recording(wav_path: &str) -> Result<PathBuf, MobileError> {
    let path = Path::new(wav_path);
    if !path.is_absolute() || !path.is_file() {
        return Err(MobileError::invalid(
            "recording must be an absolute file path",
        ));
    }
    Ok(path.into())
}

fn outcome(job: &JobHandle) -> Result<Transcript, MobileError> {
    outcome_within(job, JOB_TIMEOUT)
}

fn outcome_within(job: &JobHandle, timeout: Duration) -> Result<Transcript, MobileError> {
    match job.wait_timeout(timeout) {
        Some(JobOutcome::Done(done)) => Ok(Transcript {
            text: done.text,
            language: done.language,
            audio_ms: done.audio_ms,
        }),
        Some(JobOutcome::Cancelled) => Err(MobileError::failed("dictation cancelled")),
        Some(JobOutcome::Failed(failure)) => {
            Err(MobileError::coded(&failure.code, &failure.detail))
        }
        None => {
            job.cancel();
            Err(MobileError::failed("dictation timed out"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_data_contains_the_pinned_detector_and_repairs_a_damaged_copy() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_string_lossy().into_owned();
        let engine = Engine::new(root.clone()).unwrap();
        let path = folder
            .path()
            .join("cache/resources")
            .join(catalog::VAD_FILE);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), catalog::VAD_BYTES);
        assert_eq!(
            hushpen_store::model_files::hash_file(&path, |_| true).unwrap(),
            catalog::VAD_SHA256
        );
        assert_eq!(
            hushpen_store::model_files::check(&path, catalog::VAD_BYTES, catalog::VAD_SHA256),
            hushpen_store::model_files::Check::Ready
        );
        engine.shutdown();
        std::fs::write(&path, b"damaged").unwrap();
        let engine = Engine::new(root).unwrap();
        assert_eq!(
            hushpen_store::model_files::hash_file(&path, |_| true).unwrap(),
            catalog::VAD_SHA256
        );
        engine.shutdown();
    }

    #[test]
    fn api_rejects_unknown_or_unverified_models_without_loading_native_code() {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::new(folder.path().to_string_lossy().into()).unwrap();
        assert!(engine.load("unknown".into()).is_err());
        assert!(engine.load("parakeet-v3-q4_k".into()).is_err());
        assert!(engine.transcribe("relative.wav".into(), None).is_err());
        assert!(
            engine
                .transcribe_with("relative.wav".into(), Some("en".into()), None)
                .is_err()
        );
        assert!(engine.finish_live(1).is_err());
        engine.set_threads(6).unwrap();
        engine.shutdown();
        assert!(Engine::new("relative".into()).is_err());
    }

    #[test]
    fn threads_follow_the_setting_and_auto_stays_at_or_under_four() {
        assert_eq!(thread_count(0, 2, 2), 2);
        assert_eq!(thread_count(0, 4, 3), 3);
        assert_eq!(thread_count(0, 8, 7), 4);
        assert_eq!(thread_count(2, 8, 4), 2);
        assert_eq!(thread_count(6, 8, 4), 6);
        assert_eq!(thread_count(6, 4, 3), 4);
    }

    #[test]
    fn language_falls_back_to_auto_when_no_model_or_the_model_does_not_know_it() {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::new(folder.path().to_string_lossy().into()).unwrap();
        assert_eq!(engine.language(Some("en"), false), None);
        *lock(&engine.model) = Some("tdt_ctc-110m-q8_0".into());
        assert_eq!(engine.language(Some("en"), false).as_deref(), Some("en"));
        assert_eq!(engine.language(Some("hi"), false), None);
        assert_eq!(engine.language(None, true), None);
        *lock(&engine.model) = Some("base-q5_1".into());
        assert_eq!(engine.language(Some("hi"), true).as_deref(), Some("hi"));
        *lock(&engine.model) = Some(catalog::SPEECH_UNIFIED.into());
        assert_eq!(engine.language(Some("de"), true).as_deref(), Some("de"));
        engine.shutdown();
    }

    #[test]
    fn a_live_job_reads_a_growing_recording_and_blocks_other_work_until_it_ends() {
        struct Heard;
        impl LivePartial for Heard {
            fn text(&self, _: String) {}
        }
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::new(folder.path().to_string_lossy().into()).unwrap();
        let wav = folder.path().join("take.wav");
        std::fs::write(&wav, phone_wav_header()).unwrap();
        let path = wav.to_string_lossy().into_owned();
        let job = engine
            .start_live(path.clone(), None, None, Arc::new(Heard))
            .unwrap();
        assert!(engine.unload().is_err());
        assert!(
            engine
                .start_live(path.clone(), None, None, Arc::new(Heard))
                .is_err()
        );
        assert!(engine.finish_live(job + 1).is_err());
        assert!(matches!(&*lock(&engine.job), Some(Job::Live(live, _)) if live.id() == job));
        let failure = engine.finish_live(job).unwrap_err();
        assert_eq!(failure.to_string(), "ENGINE_NO_MODEL: no model is loaded");
        assert!(engine.unload().is_ok());
        let job = engine
            .start_live(path, None, None, Arc::new(Heard))
            .unwrap();
        engine.cancel();
        assert!(lock(&engine.job).is_none());
        assert!(engine.finish_live(job).is_err());
        assert!(engine.unload().is_ok());
        engine.shutdown();
    }

    #[test]
    fn the_live_reader_accepts_the_android_recorder_header_before_any_audio() {
        let folder = tempfile::tempdir().unwrap();
        let wav = folder.path().join("take.wav");
        std::fs::write(&wav, phone_wav_header()).unwrap();
        let mut reader = hushpen_audio::session::SessionReader::open(&wav).unwrap();
        let mut samples = Vec::new();
        assert_eq!(reader.read_chunk(&mut samples).unwrap(), 0);
        let mut file = std::fs::OpenOptions::new().append(true).open(&wav).unwrap();
        std::io::Write::write_all(&mut file, &[0, 64, 0, 192, 7]).unwrap();
        assert_eq!(reader.read_chunk(&mut samples).unwrap(), 2);
        assert_eq!(samples, [0.5, -0.5]);
        std::io::Write::write_all(&mut file, &[0]).unwrap();
        assert_eq!(reader.read_chunk(&mut samples).unwrap(), 1);
    }

    fn phone_wav_header() -> Vec<u8> {
        let mut header = Vec::new();
        header.extend(b"RIFF");
        header.extend(36u32.to_le_bytes());
        header.extend(b"WAVEfmt ");
        header.extend(16u32.to_le_bytes());
        header.extend(1u16.to_le_bytes());
        header.extend(1u16.to_le_bytes());
        header.extend(16_000u32.to_le_bytes());
        header.extend(32_000u32.to_le_bytes());
        header.extend(2u16.to_le_bytes());
        header.extend(16u16.to_le_bytes());
        header.extend(b"data");
        header.extend(0u32.to_le_bytes());
        header
    }
}
