use crate::{DownloadProgress, MobileError, lock};
use hushpen_core::catalog::{self, ModelEntry};
use hushpen_core::tts_protocol::TtsEngine;
use hushpen_core::{kokoro, phonon};
use hushpen_engine::{
    EngineLog, InProcess, Link, Timing, TtsClient, TtsJobHandle, TtsOutcome, TtsReply, TtsSpec,
    TtsWork,
};
use hushpen_store::model_files::{self, Check};
use hushpen_store::net::{download, fetch::UreqFetcher, policy::Policy};
use hushpen_tts::backend::Backend;
use hushpen_tts::server::ServerConfig;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
const PIECE_TIMEOUT: Duration = Duration::from_secs(120);
/// How soon a stop is noticed while the voice still works on a piece.
const STOP_CHECK: Duration = Duration::from_millis(100);
/// The piece that plays and the ones made meanwhile. The whole text at once would fill the memory.
const PIECES_AHEAD: usize = 3;
/// The longest piece. The voice needs 1 GB for 300 bytes and half of that for a usual sentence.
const PIECE_BYTES: usize = 150;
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
    physical_memory_bytes: u64,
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
        Self::with_memory(data_dir, u64::MAX)
    }

    /// Offers only the voice models that fit a phone with this much physical memory.
    #[uniffi::constructor]
    pub fn with_memory(
        data_dir: String,
        physical_memory_bytes: u64,
    ) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data_dir);
        if !data.is_absolute() {
            return Err(MobileError::invalid("data folder must be absolute"));
        }
        std::fs::create_dir_all(data.join("models/tts")).map_err(MobileError::failed)?;
        let log = EngineLog::open_scoped(&data.join("logs/tts.log"), "tts")
            .map_err(MobileError::failed)?;
        let backend = hushpen_tts::kokoro::SherpaBackend::new(hushpen_tts::runtime::library_path());
        Ok(Self::start(
            data,
            physical_memory_bytes,
            log,
            Arc::new(backend),
        ))
    }

    /// The voice models that fit this phone, and any other one that is downloaded already. An
    /// iPhone app cannot carry the library that Kokoro runs on, so it gets Phonon only.
    pub fn models(&self) -> Vec<VoiceModel> {
        let fitting = catalog::phone_voices(self.physical_memory_bytes);
        catalog::embedded()
            .voice
            .iter()
            .filter(|entry| !cfg!(target_os = "ios") || entry.id != kokoro::MODEL_ID)
            .filter(|entry| fitting.iter().any(|fit| fit.id == entry.id) || self.ready(entry))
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
        match TtsEngine::of_model(&model_id) {
            Some(TtsEngine::Kokoro) => kokoro::VOICES
                .iter()
                .map(|voice| VoiceChoice {
                    id: voice.id.to_owned(),
                    name: voice.name(),
                })
                .collect(),
            Some(TtsEngine::Phonon) => phonon::VOICES
                .iter()
                .map(|voice| VoiceChoice {
                    id: voice.id.to_owned(),
                    name: format!("{} ({})", voice.name, voice.group),
                })
                .collect(),
            None => Vec::new(),
        }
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
            let downloader = download::Downloader::new(policy, Box::new(UreqFetcher::new(&policy)));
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
        self.load(entry)?;
        // A voice kept from another model falls back to the default voice of this one.
        let voices = self.voices(model_id);
        let voice = voice.filter(|id| voices.iter().any(|known| known.id == *id));
        self.play(text, voice.as_deref(), speed.clamp(0.5, 2.0), &*sink)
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
    fn start(
        data: PathBuf,
        physical_memory_bytes: u64,
        log: Arc<EngineLog>,
        backend: Arc<dyn Backend>,
    ) -> Arc<Self> {
        let serve = InProcess::new(move |input, output| {
            let config = ServerConfig {
                version: hushpen_core::BUILD_VERSION.into(),
                backend: Arc::clone(&backend),
            };
            hushpen_tts::server::serve(input, output, config);
        });
        let client = TtsClient::start_link(Link::InProcess(serve), Timing::default(), log);
        Arc::new(Self {
            data,
            physical_memory_bytes,
            client,
            loaded: Mutex::new(None),
            speaking: Mutex::new(()),
            stop: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
        })
    }

    /// Speaks a short first piece and makes the next ones while it plays.
    fn play(
        &self,
        text: &str,
        voice: Option<&str>,
        speed: f32,
        sink: &dyn SpeechSink,
    ) -> Result<(), MobileError> {
        let make = |piece: &str| {
            self.client.run(TtsWork {
                text: piece.to_owned(),
                voice: voice.map(str::to_owned),
                speed,
            })
        };
        let mut pieces = hushpen_speech::text::chunks_within(text, PIECE_BYTES).into_iter();
        let mut jobs: VecDeque<_> = pieces.by_ref().take(PIECES_AHEAD).map(make).collect();
        while let Some(job) = jobs.front() {
            let played = self.play_piece(job, sink);
            if !matches!(played, Ok(true)) {
                jobs.iter().for_each(TtsJobHandle::cancel);
                jobs.iter().for_each(drain);
                return played.map(|_| ());
            }
            jobs.pop_front();
            jobs.extend(pieces.next().map(make));
        }
        Ok(())
    }

    /// Hands the audio of one piece to `sink`. False when the person stopped it.
    fn play_piece(&self, job: &TtsJobHandle, sink: &dyn SpeechSink) -> Result<bool, MobileError> {
        let mut deadline = Instant::now() + PIECE_TIMEOUT;
        while !self.stop.load(Ordering::Acquire) {
            match job.next(STOP_CHECK) {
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
                    if !sink.audio(audio.sample_rate, pcm) {
                        return Ok(false);
                    }
                    deadline = Instant::now() + PIECE_TIMEOUT;
                }
                Some(TtsReply::End(TtsOutcome::Done(_) | TtsOutcome::Cancelled)) => {
                    return Ok(true);
                }
                Some(TtsReply::End(TtsOutcome::Failed(failure))) => {
                    *lock(&self.loaded) = None;
                    return Err(MobileError::failed(format!(
                        "{}: {}",
                        failure.code, failure.detail
                    )));
                }
                None if Instant::now() < deadline => {}
                None => return Err(MobileError::failed("The voice sent no audio in time.")),
            }
        }
        Ok(false)
    }

    fn dir(&self, entry: &ModelEntry) -> PathBuf {
        self.data.join("models/tts").join(&entry.id)
    }

    fn ready(&self, entry: &ModelEntry) -> bool {
        let dir = self.dir(entry);
        entry.files.iter().all(|file| {
            model_files::check(&dir.join(&file.file), file.bytes, &file.sha256) == Check::Ready
        })
    }

    fn load(&self, entry: &ModelEntry) -> Result<(), MobileError> {
        let mut loaded = lock(&self.loaded);
        if loaded.as_deref() == Some(entry.id.as_str()) {
            return Ok(());
        }
        let engine = TtsEngine::of_model(&entry.id)
            .ok_or_else(|| MobileError::invalid("this voice is not available"))?;
        let spec = TtsSpec {
            threads: crate::threads::auto_threads(),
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

fn entry(id: &str) -> Result<&'static ModelEntry, MobileError> {
    catalog::embedded()
        .voice(id)
        .ok_or_else(|| MobileError::invalid("this voice is not available"))
}

fn drain(job: &TtsJobHandle) {
    while let Some(TtsReply::Progress(_)) = job.next(PIECE_TIMEOUT) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_speech::text::chunks_within;
    use hushpen_tts::backend::{CancelFlag, JobError, LoadError, LoadSpec, Session};
    use std::path::Path;
    use std::thread;

    struct Silent;
    impl SpeechSink for Silent {
        fn audio(&self, _sample_rate: u32, _pcm: Vec<u8>) -> bool {
            true
        }
    }

    type Said = Arc<Mutex<Vec<String>>>;

    /// Says one sample for each byte. A text with "forever" goes on until it is cancelled.
    struct FakeVoice(Said);

    impl Backend for FakeVoice {
        fn load(&self, _spec: &LoadSpec) -> Result<Box<dyn Session>, LoadError> {
            Ok(Box::new(Self(Arc::clone(&self.0))))
        }
    }

    impl Session for FakeVoice {
        fn sample_rate(&self) -> u32 {
            kokoro::SAMPLE_RATE
        }

        fn speak(
            &mut self,
            text: &str,
            _voice: Option<&str>,
            _speed: f32,
            cancel: &CancelFlag,
            sink: &mut dyn FnMut(&[f32]),
        ) -> Result<(), JobError> {
            lock(&self.0).push(text.to_owned());
            while text.contains("forever") {
                if cancel.is_cancelled() {
                    return Err(JobError::Cancelled);
                }
                thread::sleep(Duration::from_millis(2));
            }
            sink(&vec![0.5; text.len()]);
            Ok(())
        }
    }

    fn fake_speaker(folder: &Path) -> (Arc<Speaker>, Said) {
        let said = Said::default();
        let log = EngineLog::open_scoped(&folder.join("tts.log"), "tts").unwrap();
        let voice = FakeVoice(Arc::clone(&said));
        let speaker = Speaker::start(folder.to_owned(), u64::MAX, log, Arc::new(voice));
        let spec = TtsSpec::new(TtsEngine::Kokoro, folder.to_owned());
        speaker.client.load_model(spec).wait().unwrap();
        (speaker, said)
    }

    /// Goes on only once the voice has made the piece after the one that plays.
    struct Player {
        said: Said,
        pieces: usize,
        heard: Mutex<Vec<usize>>,
    }

    impl SpeechSink for Player {
        fn audio(&self, _sample_rate: u32, pcm: Vec<u8>) -> bool {
            let mut heard = lock(&self.heard);
            heard.push(pcm.len() / 2);
            let wanted = self.pieces.min(heard.len() + 1);
            let deadline = Instant::now() + Duration::from_secs(5);
            while lock(&self.said).len() < wanted && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            lock(&self.said).len() >= wanted
        }
    }

    #[test]
    fn a_text_is_spoken_in_order_while_the_next_piece_is_made() {
        let folder = tempfile::tempdir().unwrap();
        let (speaker, said) = fake_speaker(folder.path());
        let text = "The bus was late again, so we walked along the river. ".repeat(20);
        let pieces = chunks_within(text.trim(), PIECE_BYTES);
        let player = Player {
            said: Arc::clone(&said),
            pieces: pieces.len(),
            heard: Mutex::default(),
        };
        speaker.play(text.trim(), None, 1.0, &player).unwrap();
        assert!(pieces.len() > PIECES_AHEAD);
        assert_eq!(*lock(&said), pieces);
        let lengths: Vec<_> = pieces.iter().map(|piece| piece.len()).collect();
        assert_eq!(*lock(&player.heard), lengths);
        speaker.shutdown();
    }

    #[test]
    fn a_stop_ends_the_piece_in_work_and_drops_the_waiting_ones() {
        let folder = tempfile::tempdir().unwrap();
        let (speaker, said) = fake_speaker(folder.path());
        let text = "forever ".repeat(60);
        thread::scope(|scope| {
            let playing = scope.spawn(|| speaker.play(text.trim(), None, 1.0, &Silent));
            while lock(&said).is_empty() {
                thread::sleep(Duration::from_millis(2));
            }
            speaker.stop();
            playing.join().unwrap().unwrap();
        });
        assert_eq!(lock(&said).len(), 1);
        speaker.shutdown();
    }

    #[test]
    fn a_phone_with_little_memory_is_offered_phonon_but_not_kokoro() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().to_string_lossy().into_owned();
        let ids = |memory| {
            let speaker = Speaker::with_memory(data.clone(), memory).unwrap();
            let ids: Vec<_> = speaker.models().into_iter().map(|model| model.id).collect();
            speaker.shutdown();
            ids
        };
        assert!(!ids(2_000_000_000).contains(&kokoro::MODEL_ID.to_owned()));
        assert!(ids(2_000_000_000).contains(&phonon::MODEL_ID.to_owned()));
        assert!(ids(8_000_000_000).contains(&kokoro::MODEL_ID.to_owned()));
        let speaker = Speaker::new(data.clone()).unwrap();
        let voices = speaker.voices(phonon::MODEL_ID.into());
        assert_eq!(voices.len(), phonon::VOICES.len());
        speaker.shutdown();
    }

    #[test]
    fn lists_the_voice_models_and_refuses_to_speak_before_a_download() {
        let folder = std::env::temp_dir().join(format!("hushpen-voice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let speaker = Speaker::new(folder.to_string_lossy().into_owned()).unwrap();
        let models = speaker.models();
        let model = models
            .iter()
            .find(|model| model.id == kokoro::MODEL_ID)
            .unwrap();
        assert!(!model.ready && model.bytes > 0);
        assert_eq!(
            speaker.voices(kokoro::MODEL_ID.into()).len(),
            kokoro::VOICES.len()
        );
        let refused = speaker
            .speak(
                kokoro::MODEL_ID.into(),
                "Hello.".into(),
                None,
                1.0,
                Arc::new(Silent),
            )
            .unwrap_err();
        assert!(refused.to_string().contains("Download this voice first"));
        assert!(
            speaker
                .speak("nope".into(), "Hello.".into(), None, 1.0, Arc::new(Silent))
                .is_err()
        );
        speaker.delete(kokoro::MODEL_ID.into()).unwrap();
        speaker.shutdown();
        let _ = std::fs::remove_dir_all(&folder);
    }
}
