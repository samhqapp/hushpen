use crate::{DownloadProgress, MobileError, lock};
use hushpen_core::catalog::{self, ModelEntry};
use hushpen_core::kokoro;
use hushpen_core::tts_protocol::TtsEngine;
use hushpen_engine::{
    EngineLog, InProcess, Link, Timing, TtsClient, TtsJobHandle, TtsOutcome, TtsReply, TtsSpec,
    TtsWork,
};
use hushpen_store::model_files::{self, Check};
use hushpen_store::net::{download, fetch::UreqFetcher, policy::Policy};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
const PIECE_TIMEOUT: Duration = Duration::from_secs(120);
const TEXT_MAX: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VoiceModel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub bytes: u64,
    pub ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VoiceChoice {
    pub id: String,
    pub name: String,
}

#[uniffi::export(with_foreign)]
pub trait SpeechSink: Send + Sync {
    fn audio(&self, sample_rate: u32, pcm: Vec<u8>) -> bool;
}

#[derive(uniffi::Object)]
pub struct Speaker {
    data: PathBuf,
    client: TtsClient,
    loaded: Mutex<Option<String>>,
    speaking: Mutex<()>,
    stop: AtomicBool,
    busy: AtomicBool,
    cancel: AtomicBool,
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[uniffi::export]
impl Speaker {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data_dir);
        if !data.is_absolute() {
            return Err(MobileError::invalid("data folder must be absolute"));
        }
        std::fs::create_dir_all(data.join("models/tts")).map_err(MobileError::failed)?;
        let log = EngineLog::open_scoped(&data.join("logs/tts.log"), "tts")
            .map_err(MobileError::failed)?;
        let client = TtsClient::start_link(
            Link::InProcess(InProcess::new(|input, output| {
                hushpen_tts::server::serve(
                    input,
                    output,
                    hushpen_tts::server::ServerConfig {
                        version: hushpen_core::BUILD_VERSION.into(),
                        backend: Arc::new(hushpen_tts::entry::Engines::new()),
                    },
                );
            })),
            Timing::default(),
            log,
        );
        Ok(Arc::new(Self {
            data,
            client,
            loaded: Mutex::new(None),
            speaking: Mutex::new(()),
            stop: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
        }))
    }

    pub fn models(&self) -> Vec<VoiceModel> {
        voice_models()
            .map(|entry| VoiceModel {
                id: entry.id.clone(),
                name: entry.name.clone(),
                description: entry
                    .info
                    .as_ref()
                    .map(|info| info.description.clone())
                    .unwrap_or_default(),
                bytes: entry.files.iter().map(|file| file.bytes).sum(),
                ready: self.ready(entry),
            })
            .collect()
    }

    pub fn voices(&self, model_id: String) -> Vec<VoiceChoice> {
        if model_id != kokoro::MODEL_ID {
            return Vec::new();
        }
        kokoro::VOICES
            .iter()
            .map(|voice| VoiceChoice {
                id: voice.id.to_owned(),
                name: voice.name(),
            })
            .collect()
    }

    pub fn download(
        &self,
        id: String,
        progress: Option<Arc<dyn DownloadProgress>>,
    ) -> Result<bool, MobileError> {
        let entry = entry(&id)?;
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(MobileError::failed("a voice download is already running"));
        }
        let _busy = Busy(&self.busy);
        self.cancel.store(false, Ordering::Release);
        let dir = self.dir(entry);
        std::fs::create_dir_all(&dir).map_err(MobileError::failed)?;
        std::fs::create_dir_all(self.data.join("cache/downloads")).map_err(MobileError::failed)?;
        let total: u64 = entry.files.iter().map(|file| file.bytes).sum();
        let missing: Vec<_> = entry
            .files
            .iter()
            .filter(|file| {
                model_files::check(&dir.join(&file.file), file.bytes, &file.sha256) != Check::Ready
            })
            .collect();
        let needed: u64 = missing.iter().map(|file| file.bytes).sum();
        let free = model_files::free_bytes(&self.data).map_err(MobileError::failed)?;
        if !model_files::has_room(free, needed) {
            return Err(MobileError::failed(hushpen_core::error::MODEL_NO_SPACE));
        }
        let mut before = total - needed;
        let policy = Policy::model_download();
        for file in missing {
            let downloader =
                download::Downloader::new(policy, Box::new(UreqFetcher::new(&policy)));
            let outcome = downloader
                .run(
                    &download::Spec {
                        url: file.url.clone(),
                        bytes: file.bytes,
                        sha256: file.sha256.clone(),
                        partial: self.data.join("cache/downloads").join(format!(
                            "{}-{}.download",
                            entry.id,
                            file.file.replace('/', "_")
                        )),
                        dest: dir.join(&file.file),
                    },
                    &self.cancel,
                    &mut |event| {
                        if let Some(progress) = &progress {
                            match event {
                                download::Progress::Bytes { done, .. } => {
                                    progress.bytes(before + done, total);
                                }
                                download::Progress::Verifying => progress.verifying(),
                            }
                        }
                    },
                )
                .map_err(|failure| {
                    MobileError::failed(format!("{}: {}", failure.code, failure.detail))
                })?;
            if outcome != download::Outcome::Done {
                return Ok(false);
            }
            before += file.bytes;
        }
        Ok(true)
    }

    pub fn cancel_download(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn delete(&self, id: String) -> Result<(), MobileError> {
        let entry = entry(&id)?;
        if self.busy.load(Ordering::Acquire) {
            return Err(MobileError::failed("a voice download is running"));
        }
        let _speaking = self
            .speaking
            .try_lock()
            .map_err(|_| MobileError::failed("this voice is speaking"))?;
        self.unload();
        match std::fs::remove_dir_all(self.dir(entry)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(MobileError::failed(error))
            }
            _ => Ok(()),
        }
    }

    pub fn speak(
        &self,
        model_id: String,
        text: String,
        voice: Option<String>,
        speed: f32,
        sink: Arc<dyn SpeechSink>,
    ) -> Result<(), MobileError> {
        let text = text.trim();
        if text.is_empty() || text.len() > TEXT_MAX {
            return Err(MobileError::invalid(
                "Read aloud takes 1 to 20000 characters.",
            ));
        }
        let entry = entry(&model_id)?;
        let _speaking = self
            .speaking
            .try_lock()
            .map_err(|_| MobileError::failed("Read aloud is already speaking."))?;
        self.stop.store(false, Ordering::Release);
        if !self.ready(entry) {
            return Err(MobileError::failed("Download this voice first."));
        }
        let kokoro = model_id == kokoro::MODEL_ID;
        self.load(entry, kokoro)?;
        let job = self.client.run(TtsWork {
            text: text.to_owned(),
            voice: voice.filter(|id| kokoro && kokoro::find_voice(id).is_some()),
            speed: speed.clamp(0.5, 2.0),
        });
        loop {
            match job.next(PIECE_TIMEOUT) {
                Some(TtsReply::Progress(audio)) => {
                    let pcm = audio
                        .samples
                        .iter()
                        .flat_map(|sample| {
                            #[allow(clippy::cast_possible_truncation)]
                            let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                            value.to_le_bytes()
                        })
                        .collect();
                    if self.stop.load(Ordering::Acquire) || !sink.audio(audio.sample_rate, pcm) {
                        job.cancel();
                        drain(&job);
                        return Ok(());
                    }
                }
                Some(TtsReply::End(TtsOutcome::Done(_) | TtsOutcome::Cancelled)) => return Ok(()),
                Some(TtsReply::End(TtsOutcome::Failed(failure))) => {
                    *lock(&self.loaded) = None;
                    return Err(MobileError::failed(format!(
                        "{}: {}",
                        failure.code, failure.detail
                    )));
                }
                None => {
                    job.cancel();
                    return Err(MobileError::failed("The voice sent no audio in time."));
                }
            }
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn unload(&self) {
        if lock(&self.loaded).take().is_some() {
            self.client.unload();
        }
    }

    pub fn shutdown(&self) {
        self.client.shutdown();
    }
}

impl Speaker {
    fn dir(&self, entry: &ModelEntry) -> PathBuf {
        self.data.join("models/tts").join(&entry.id)
    }

    fn ready(&self, entry: &ModelEntry) -> bool {
        let dir = self.dir(entry);
        entry.files.iter().all(|file| {
            model_files::check(&dir.join(&file.file), file.bytes, &file.sha256) == Check::Ready
        })
    }

    fn load(&self, entry: &ModelEntry, kokoro: bool) -> Result<(), MobileError> {
        let mut loaded = lock(&self.loaded);
        if loaded.as_deref() == Some(entry.id.as_str()) {
            return Ok(());
        }
        let engine = if kokoro {
            TtsEngine::Kokoro
        } else {
            TtsEngine::Chatterbox
        };
        let spec = TtsSpec {
            threads: hushpen_core::threads::auto_threads(
                std::thread::available_parallelism().map_or(2, usize::from),
            ),
            ..TtsSpec::new(engine, self.dir(entry))
        };
        match self.client.load_model(spec).wait_timeout(LOAD_TIMEOUT) {
            Some(Ok(_)) => {
                *loaded = Some(entry.id.clone());
                Ok(())
            }
            Some(Err(failure)) => Err(MobileError::failed(format!(
                "{}: {}",
                failure.code, failure.detail
            ))),
            None => Err(MobileError::failed("The voice took too long to load.")),
        }
    }
}

fn voice_models() -> impl Iterator<Item = &'static ModelEntry> {
    static MOBILE: std::sync::OnceLock<Vec<ModelEntry>> = std::sync::OnceLock::new();
    let extra = MOBILE.get_or_init(|| {
        catalog::Catalog::parse(include_str!("voices.json"))
            .map(|catalog| catalog.voice)
            .unwrap_or_default()
    });
    catalog::embedded().voice.iter().chain(extra)
}

fn entry(id: &str) -> Result<&'static ModelEntry, MobileError> {
    voice_models()
        .find(|model| model.id == id)
        .ok_or_else(|| MobileError::invalid("this voice is not available"))
}

fn drain(job: &TtsJobHandle) {
    while let Some(TtsReply::Progress(_)) = job.next(PIECE_TIMEOUT) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Silent;
    impl SpeechSink for Silent {
        fn audio(&self, _sample_rate: u32, _pcm: Vec<u8>) -> bool {
            true
        }
    }

    #[test]
    fn lists_the_voice_models_and_refuses_to_speak_before_a_download() {
        let folder = std::env::temp_dir().join(format!("hushpen-voice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let speaker = Speaker::new(folder.to_string_lossy().into_owned()).unwrap();
        let models = speaker.models();
        for id in ["kokoro-82m-int8", "chatterbox-nano", "chatterbox-turbo"] {
            let model = models.iter().find(|model| model.id == id).unwrap();
            assert!(!model.ready && model.bytes > 0);
        }
        assert_eq!(speaker.voices(kokoro::MODEL_ID.into()).len(), kokoro::VOICES.len());
        assert!(speaker.voices("chatterbox-nano".into()).is_empty());
        let refused = speaker
            .speak(kokoro::MODEL_ID.into(), "Hello.".into(), None, 1.0, Arc::new(Silent))
            .unwrap_err();
        assert!(refused.to_string().contains("Download this voice first"));
        assert!(speaker.speak("nope".into(), "Hello.".into(), None, 1.0, Arc::new(Silent)).is_err());
        speaker.delete(kokoro::MODEL_ID.into()).unwrap();
        speaker.shutdown();
        let _ = std::fs::remove_dir_all(&folder);
    }
}
