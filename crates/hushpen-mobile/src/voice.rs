use crate::cancels::{Cancels, Watch};
use crate::downloads::{self, Downloads};
use crate::{DownloadProgress, MobileError, lock};
use hushpen_audio::voice_clip::Clip;
use hushpen_core::catalog::{self, ModelEntry, ModelKind};
use hushpen_core::endpoint::key_is_valid;
use hushpen_core::error::MODEL_ACCESS_NEEDED;
use hushpen_core::neutts::Reference;
use hushpen_core::tts_protocol::TtsEngine;
use hushpen_core::{kokoro, language, neutts, phonon};
use hushpen_engine::{
    EngineLog, InProcess, Link, Timing, TtsClient, TtsJobHandle, TtsOutcome, TtsReply, TtsSpec,
    TtsWork,
};
use hushpen_store::model_files;
use hushpen_store::voices::{Library, VoiceEntry};
use hushpen_tts::backend::Backend;
use hushpen_tts::server::ServerConfig;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
    /// The download needs a Hugging Face token of an account that accepted the terms on
    /// `source_page`.
    pub gated: bool,
    pub source_page: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VoiceChoice {
    pub id: String,
    pub name: String,
    /// The BCP 47 code of the language it speaks, such as `en-GB`. The system's own voice lists
    /// ask for it.
    #[uniffi(default = "")]
    pub language: String,
}

/// A recording that a voice can be made from. Its file is 24 kHz; the speech engine takes only
/// 16 kHz, so the app transcribes a copy at that rate.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VoiceClip {
    pub duration_ms: u64,
    /// The speech was longer than a voice needs, so only its start is kept.
    pub cut: bool,
}

/// A voice that the person made from a recording. It is only on this phone.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClonedVoice {
    /// Also the id in [`Speaker::voices`] of NeuTTS and the voice for [`Speaker::speak`].
    pub id: String,
    pub name: String,
    /// The name of the language, such as `English`.
    pub language: String,
    /// The recording it was made from, a WAV file.
    pub clip_path: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NewVoice {
    pub voice: ClonedVoice,
    /// What could be better about the recording, in words for the person. The voice works anyway.
    pub warning: Option<String>,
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
    stops: Cancels,
    downloads: Downloads,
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
    /// iPhone app cannot carry the library that Kokoro runs on, so it does not get Kokoro.
    pub fn models(&self) -> Vec<VoiceModel> {
        let fitting = catalog::phone_voices(self.physical_memory_bytes);
        catalog::embedded()
            .voice
            .iter()
            .filter(|entry| !cfg!(target_os = "ios") || entry.id != kokoro::MODEL_ID)
            .filter(|entry| fitting.iter().any(|fit| fit.id == entry.id) || self.ready(entry))
            .map(|entry| self.model(entry))
            .collect()
    }

    /// The parts of a voice model that only some people need, such as the one that makes voices
    /// and the Japanese dictionary. They download and delete like a model.
    pub fn extras(&self, model_id: String) -> Vec<VoiceModel> {
        catalog::embedded()
            .voice_extras
            .iter()
            .filter(|entry| entry.voice_folder() == model_id)
            .map(|entry| self.model(entry))
            .collect()
    }

    /// What must be downloaded before a voice can be made from a recording: NeuTTS, its voice
    /// encoder, or nothing.
    pub fn missing_for_cloning(&self) -> Vec<VoiceModel> {
        [neutts::MODEL_ID, neutts::ENCODER_ID]
            .into_iter()
            .filter_map(|id| entry(id).ok())
            .filter(|entry| !self.ready(entry))
            .map(|entry| self.model(entry))
            .collect()
    }

    /// The languages a recording can be in, by code and English name.
    pub fn voice_languages(&self) -> Vec<VoiceChoice> {
        neutts::LANGUAGES
            .iter()
            .map(|code| VoiceChoice {
                id: (*code).to_owned(),
                name: language_name(code),
                language: (*code).to_owned(),
            })
            .collect()
    }

    /// Reads a take of the microphone or an audio file, removes the quiet around the speech, and
    /// writes at most 8 s of it to `clip_path` as a WAV file. The error is for the person.
    pub fn make_clip(
        &self,
        source_path: String,
        clip_path: String,
    ) -> Result<VoiceClip, MobileError> {
        let (source, dest) = (Path::new(&source_path), Path::new(&clip_path));
        if !source.is_absolute() || !dest.is_absolute() {
            return Err(MobileError::invalid("the paths must be absolute"));
        }
        let clip = Clip::read(source).map_err(MobileError::failed)?;
        clip.write(dest).map_err(MobileError::failed)?;
        Ok(VoiceClip {
            duration_ms: clip.duration_ms(),
            cut: clip.cut,
        })
    }

    /// Makes a voice from a clip of [`Speaker::make_clip`]. `transcript` is every word in it and
    /// `language` a code of [`Speaker::voice_languages`]. It takes a few seconds, and everything
    /// stays on the phone. The error is for the person.
    pub fn make_voice(
        &self,
        name: String,
        transcript: String,
        language: String,
        clip_path: String,
    ) -> Result<NewVoice, MobileError> {
        let reference = Reference::new(&transcript, &language).map_err(MobileError::invalid)?;
        let library = self.library();
        library
            .check_name(&name, None)
            .map_err(|problem| MobileError::invalid(problem.text()))?;
        if let Some(missing) = self.missing_for_cloning().first() {
            return Err(MobileError::failed(format!(
                "Download {} first.",
                missing.name
            )));
        }
        let clip = Clip::read(Path::new(&clip_path)).map_err(MobileError::failed)?;
        let _speaking = self
            .speaking
            .try_lock()
            .map_err(|_| MobileError::failed("Stop reading aloud first."))?;
        // The model loads again for this, and a phone has no room for two.
        self.unload();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| u64::try_from(time.as_millis()).unwrap_or(0));
        let draft = library
            .begin(&name, reference, clip.duration_ms(), now)
            .map_err(MobileError::failed)?;
        clip.write(&draft.folder().join(neutts::CLIP_FILE))
            .map_err(MobileError::failed)?;
        let dir = self.data.join("models/tts").join(neutts::MODEL_ID);
        let warnings = hushpen_tts::neutts::make_voice(
            &hushpen_tts::runtime::neutts_path(),
            &dir,
            &dir.join(neutts::ENCODER_FILE),
            draft.folder(),
            crate::threads::auto_threads(),
        )
        .map_err(MobileError::failed)?;
        let voice = draft.finish().map_err(MobileError::failed)?;
        Ok(NewVoice {
            voice: self.cloned(voice),
            warning: neutts::warning(warnings).map(str::to_owned),
        })
    }

    /// The voices the person made, oldest first.
    pub fn cloned_voices(&self) -> Vec<ClonedVoice> {
        let voices = self.library().list().into_iter();
        voices.map(|voice| self.cloned(voice)).collect()
    }

    pub fn rename_voice(&self, id: String, name: String) -> Result<ClonedVoice, MobileError> {
        let library = self.library();
        library
            .check_name(&name, Some(&id))
            .map_err(|problem| MobileError::invalid(problem.text()))?;
        let voice = library.rename(&id, &name).map_err(MobileError::failed)?;
        Ok(self.cloned(voice))
    }

    /// Deletes a voice with its recording.
    pub fn delete_voice(&self, id: String) -> Result<(), MobileError> {
        let _speaking = self
            .speaking
            .try_lock()
            .map_err(|_| MobileError::failed("Stop reading aloud first."))?;
        self.library().delete(&id).map_err(MobileError::failed)
    }

    pub fn voices(&self, model_id: String) -> Vec<VoiceChoice> {
        match TtsEngine::of_model(&model_id) {
            Some(TtsEngine::Kokoro) => kokoro::VOICES
                .iter()
                .map(|voice| VoiceChoice {
                    id: voice.id.to_owned(),
                    name: voice.name(),
                    language: voice.language().to_owned(),
                })
                .collect(),
            Some(TtsEngine::Phonon) => phonon::VOICES
                .iter()
                .map(|voice| VoiceChoice {
                    id: voice.id.to_owned(),
                    name: format!("{} ({})", voice.name, voice.group),
                    language: voice.language().to_owned(),
                })
                .collect(),
            // The person's own voices come first. Japanese needs its dictionary.
            Some(TtsEngine::NeuTts) => {
                let japanese = entry(neutts::JAPANESE_ID).is_ok_and(|entry| self.ready(entry));
                let own = self.library().list().into_iter().map(|voice| VoiceChoice {
                    name: format!(
                        "{} ({}, yours)",
                        voice.name,
                        language_name(&voice.reference.language)
                    ),
                    id: voice.id,
                    language: voice.reference.language,
                });
                let others = neutts::VOICES
                    .iter()
                    .filter(|voice| japanese || voice.language != "ja")
                    .map(|voice| VoiceChoice {
                        id: voice.id.to_owned(),
                        name: format!("{} ({})", voice.name, voice.group),
                        language: voice.language.to_owned(),
                    });
                own.chain(others).collect()
            }
            None => Vec::new(),
        }
    }

    /// Downloads a model or an extra. `access_token` is the person's Hugging Face token, which
    /// only a gated one needs. An error that starts with `MODEL_ACCESS_NEEDED` asks for a token,
    /// or for another one.
    pub fn download(
        &self,
        id: String,
        access_token: Option<String>,
        progress: Option<Arc<dyn DownloadProgress>>,
    ) -> Result<bool, MobileError> {
        self.download_in_batch(self.download_generation(), id, access_token, progress)
    }

    /// Capture once before scheduling any worker in a batch.
    pub fn download_generation(&self) -> u64 {
        self.downloads.generation()
    }

    pub fn download_in_batch(
        &self,
        generation: u64,
        id: String,
        access_token: Option<String>,
        progress: Option<Arc<dyn DownloadProgress>>,
    ) -> Result<bool, MobileError> {
        let Some(job) = self.downloads.begin(generation)? else {
            return Ok(false);
        };
        let entry = entry(&id)?;
        let token = access_token.as_deref().map(str::trim);
        let token = token.filter(|token| entry.gated && key_is_valid(token));
        if entry.gated && token.is_none() {
            return Err(MobileError::coded(MODEL_ACCESS_NEEDED, ""));
        }
        let done = job.run_with(
            &self.data,
            &entry.id,
            &self.dir(entry),
            &entry.files,
            token,
            progress.as_deref(),
        )?;
        // NeuTTS looks for its parts only when it loads.
        if let Ok(_speaking) = self.speaking.try_lock() {
            self.unload();
        }
        Ok(done)
    }

    pub fn cancel_download(&self) {
        self.downloads.cancel();
    }

    /// Deletes a model with its extras, or one extra. The person's own voices stay.
    pub fn delete(&self, id: String) -> Result<(), MobileError> {
        let entry = entry(&id)?;
        if self.downloads.running() {
            return Err(MobileError::failed("a voice download is running"));
        }
        let _speaking = self
            .speaking
            .try_lock()
            .map_err(|_| MobileError::failed("this voice is speaking"))?;
        self.unload();
        if entry.kind == ModelKind::VoiceExtra {
            let names = entry.files.iter().map(|file| file.file.as_str());
            return model_files::remove_all(&self.dir(entry), names).map_err(MobileError::failed);
        }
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
        self.speak_since(self.stop_generation(), model_id, text, voice, speed, sink)
    }

    /// Capture before registering the playback stop handler.
    pub fn stop_generation(&self) -> u64 {
        self.stops.watch().generation()
    }

    pub fn speak_since(
        &self,
        generation: u64,
        model_id: String,
        text: String,
        voice: Option<String>,
        speed: f32,
        sink: Arc<dyn SpeechSink>,
    ) -> Result<(), MobileError> {
        let stops = self.stops.watch();
        if stops.generation() != generation {
            return Ok(());
        }
        let text = text.trim();
        if text.is_empty() || text.len() > TEXT_MAX {
            return Err(MobileError::invalid(
                "Read aloud takes 1 to 20000 characters.",
            ));
        }
        let entry = entry(&model_id)?;
        if entry.kind != ModelKind::Voice {
            return Err(MobileError::invalid("this voice is not available"));
        }
        let _speaking = self
            .speaking
            .try_lock()
            .map_err(|_| MobileError::failed("Read aloud is already speaking."))?;
        if !self.ready(entry) {
            return Err(MobileError::failed("Download this voice first."));
        }
        self.load(entry, stops)?;
        if stops.cancelled() {
            return Ok(());
        }
        // A voice kept from another model falls back to the default voice of this one.
        let voices = self.voices(model_id);
        let voice = voice
            .filter(|id| voices.iter().any(|known| known.id == *id))
            .map(|id| match neutts::find_voice(&id) {
                None if entry.id == neutts::MODEL_ID => self
                    .library()
                    .folder(&id)
                    .map_or(id, |folder| folder.to_string_lossy().into_owned()),
                _ => id,
            });
        let speed = speed.clamp(0.5, 2.0);
        self.play(text, voice.as_deref(), speed, stops, &*sink)
    }

    pub fn stop(&self) {
        self.stops.cancel();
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
            stops: Cancels::new(),
            downloads: Downloads::default(),
        })
    }

    /// Speaks a short first piece and makes the next ones while it plays.
    fn play(
        &self,
        text: &str,
        voice: Option<&str>,
        speed: f32,
        stops: Watch<'_>,
        sink: &dyn SpeechSink,
    ) -> Result<(), MobileError> {
        if stops.cancelled() {
            return Ok(());
        }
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
            let played = self.play_piece(job, stops, sink);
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
    fn play_piece(
        &self,
        job: &TtsJobHandle,
        stops: Watch<'_>,
        sink: &dyn SpeechSink,
    ) -> Result<bool, MobileError> {
        let mut deadline = Instant::now() + PIECE_TIMEOUT;
        while !stops.cancelled() {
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
                    return Err(MobileError::coded(&failure.code, &failure.detail));
                }
                None if Instant::now() < deadline => {}
                None => return Err(MobileError::failed("The voice sent no audio in time.")),
            }
        }
        Ok(false)
    }

    fn model(&self, entry: &ModelEntry) -> VoiceModel {
        let info = entry.info.as_ref();
        VoiceModel {
            id: entry.id.clone(),
            name: entry.name.clone(),
            description: info
                .map(|info| info.description.clone())
                .unwrap_or_default(),
            bytes: entry.bytes(),
            ready: self.ready(entry),
            gated: entry.gated,
            source_page: info
                .map(|info| info.source_page.clone())
                .unwrap_or_default(),
        }
    }

    fn library(&self) -> Library {
        Library::new(self.data.join("voices"))
    }

    fn cloned(&self, voice: VoiceEntry) -> ClonedVoice {
        let clip = self
            .data
            .join("voices")
            .join(&voice.id)
            .join(neutts::CLIP_FILE);
        ClonedVoice {
            language: language_name(&voice.reference.language),
            clip_path: clip.to_string_lossy().into_owned(),
            duration_ms: voice.duration_ms,
            id: voice.id,
            name: voice.name,
        }
    }

    fn dir(&self, entry: &ModelEntry) -> PathBuf {
        self.data.join("models/tts").join(entry.voice_folder())
    }

    fn ready(&self, entry: &ModelEntry) -> bool {
        downloads::ready(&self.dir(entry), &entry.files)
    }

    fn load(&self, entry: &ModelEntry, stops: Watch<'_>) -> Result<(), MobileError> {
        let mut loaded = lock(&self.loaded);
        if stops.cancelled() || loaded.as_deref() == Some(entry.id.as_str()) {
            return Ok(());
        }
        let engine = TtsEngine::of_model(&entry.id)
            .ok_or_else(|| MobileError::invalid("this voice is not available"))?;
        let spec = TtsSpec {
            threads: crate::threads::auto_threads(),
            ..TtsSpec::new(engine, self.dir(entry))
        };
        *loaded = None;
        let load = self.client.load_model(spec);
        let answer = stops.wait(LOAD_TIMEOUT, |time| load.wait_timeout(time));
        if stops.cancelled() || answer.is_none() {
            self.client.unload();
            if stops.cancelled() {
                return Ok(());
            }
        }
        match answer {
            Some(Ok(_)) => {
                *loaded = Some(entry.id.clone());
                Ok(())
            }
            Some(Err(failure)) => Err(MobileError::coded(&failure.code, &failure.detail)),
            None => Err(MobileError::failed("The voice took too long to load.")),
        }
    }
}

fn entry(id: &str) -> Result<&'static ModelEntry, MobileError> {
    let catalog = catalog::embedded();
    catalog
        .voice(id)
        .or_else(|| catalog.voice_extra(id))
        .ok_or_else(|| MobileError::invalid("this voice is not available"))
}

fn language_name(code: &str) -> String {
    language::name(code).unwrap_or(code).to_owned()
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

    /// Says one sample for each byte. A text with "forever" goes on until it is cancelled, and
    /// one with "deaf" hears a cancel only after a second.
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
            if text.contains("deaf") {
                thread::sleep(Duration::from_secs(1));
            }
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
        speaker
            .play(text.trim(), None, 1.0, speaker.stops.watch(), &player)
            .unwrap();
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
            let playing = scope
                .spawn(|| speaker.play(text.trim(), None, 1.0, speaker.stops.watch(), &Silent));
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
    fn a_stop_before_entry_or_during_a_cold_load_releases_playback() {
        struct Slow(std::sync::mpsc::Sender<()>, Said);
        impl Backend for Slow {
            fn load(&self, _: &LoadSpec) -> Result<Box<dyn Session>, LoadError> {
                self.0.send(()).unwrap();
                thread::sleep(Duration::from_secs(2));
                Ok(Box::new(FakeVoice(Arc::clone(&self.1))))
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let log = EngineLog::open_scoped(&folder.path().join("tts.log"), "tts").unwrap();
        let (send, started) = std::sync::mpsc::channel();
        let said = Said::default();
        let speaker = Speaker::start(
            folder.path().to_owned(),
            u64::MAX,
            log,
            Arc::new(Slow(send, Arc::clone(&said))),
        );
        let model = entry(kokoro::MODEL_ID).unwrap();
        for file in &model.files {
            let path = speaker.dir(model).join(&file.file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(&path)
                .unwrap()
                .set_len(file.bytes)
                .unwrap();
            model_files::write_stamp(&path, &file.sha256).unwrap();
        }
        let generation = speaker.stop_generation();
        speaker.stop();
        speaker
            .speak_since(
                generation,
                model.id.clone(),
                "Hello.".into(),
                None,
                1.0,
                Arc::new(Silent),
            )
            .unwrap();
        assert!(started.try_recv().is_err());
        thread::scope(|scope| {
            let job = scope.spawn(|| {
                speaker.speak(
                    model.id.clone(),
                    "Hello.".into(),
                    None,
                    1.0,
                    Arc::new(Silent),
                )
            });
            started.recv_timeout(Duration::from_secs(5)).unwrap();
            let at = Instant::now();
            speaker.stop();
            job.join().unwrap().unwrap();
            assert!(at.elapsed() < Duration::from_secs(1));
            assert!(speaker.speaking.try_lock().is_ok());
            assert!(lock(&speaker.loaded).is_none());
        });
        assert!(lock(&said).is_empty());
        speaker.shutdown();
    }

    #[test]
    fn a_stop_before_the_first_word_is_not_forgotten() {
        let folder = tempfile::tempdir().unwrap();
        let (speaker, said) = fake_speaker(folder.path());
        let stops = speaker.stops.watch();
        speaker.stop();
        speaker.play("Hello.", None, 1.0, stops, &Silent).unwrap();
        assert!(lock(&said).is_empty());
        speaker.shutdown();
    }

    #[test]
    fn the_next_text_needs_no_new_worker_after_a_stop_that_was_heard_late() {
        let folder = tempfile::tempdir().unwrap();
        let (speaker, said) = fake_speaker(folder.path());
        thread::scope(|scope| {
            let playing =
                scope.spawn(|| speaker.play("deaf", None, 1.0, speaker.stops.watch(), &Silent));
            while lock(&said).is_empty() {
                thread::sleep(Duration::from_millis(2));
            }
            speaker.stop();
            playing.join().unwrap().unwrap();
        });
        speaker
            .play("Hello.", None, 1.0, speaker.stops.watch(), &Silent)
            .unwrap();
        assert_eq!(*lock(&said), ["deaf", "Hello."]);
        assert_eq!(speaker.client.status().restarts, 0);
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
        assert!(voices.iter().any(|voice| voice.language == "en-GB"));
        assert!(voices.iter().all(|voice| voice.language.starts_with("en-")));
        speaker.shutdown();
    }

    #[test]
    fn a_cloned_voice_is_first_in_the_menu_and_needs_its_downloads() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().to_string_lossy().into_owned();
        let speaker = Speaker::new(data).unwrap();
        let model = || neutts::MODEL_ID.to_owned();
        let missing: Vec<_> = speaker.missing_for_cloning();
        assert_eq!(missing.len(), 2);
        assert!(missing.iter().all(|part| part.gated && !part.ready));
        let refused = speaker.download(model(), None, None).unwrap_err();
        assert!(refused.to_string().starts_with(MODEL_ACCESS_NEEDED));

        let take = folder.path().join("take.wav");
        let tone: Vec<f32> = (0..24_000 * 3)
            .map(|n| 0.3 * (n as f32 * 0.06).sin())
            .collect();
        hushpen_audio::write_wav(&take, 24_000, &tone).unwrap();
        let path = |path: &Path| path.to_string_lossy().into_owned();
        let clip = folder.path().join("clip.wav");
        let made = speaker.make_clip(path(&take), path(&clip)).unwrap();
        assert!((2_900..=3_000).contains(&made.duration_ms) && !made.cut);
        let make =
            |words: &str| speaker.make_voice("Me".into(), words.into(), "en".into(), path(&clip));
        assert!(make(" ").unwrap_err().to_string().contains("words"));
        let refused = make("Hello there.").unwrap_err();
        assert_eq!(refused.to_string(), "Download NeuTTS Mini 1 first.");
        assert!(speaker.cloned_voices().is_empty());

        let reference = Reference::new("Hello there.", "en").unwrap();
        let draft = speaker.library().begin("Me", reference, 3_000, 1).unwrap();
        std::fs::copy(&clip, draft.folder().join(neutts::CLIP_FILE)).unwrap();
        std::fs::write(draft.folder().join(neutts::VOICE_FILE), b"v").unwrap();
        let id = draft.finish().unwrap().id;
        let voices = speaker.voices(model());
        assert_eq!(voices[0].name, "Me (English, yours)");
        assert_eq!(voices[0].id, id);
        assert_eq!(voices[0].language, "en");
        assert!(voices.iter().all(|voice| !voice.language.is_empty()));
        assert!(
            voices.iter().all(|voice| voice.id != "haruka"),
            "no dictionary"
        );
        assert!(speaker.rename_voice(id.clone(), " ".into()).is_err());
        assert_eq!(
            speaker.rename_voice(id.clone(), "I".into()).unwrap().name,
            "I"
        );
        speaker.delete(model()).unwrap();
        assert_eq!(speaker.cloned_voices().len(), 1, "the person's voices stay");
        speaker.delete_voice(id).unwrap();
        assert!(speaker.cloned_voices().is_empty());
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
