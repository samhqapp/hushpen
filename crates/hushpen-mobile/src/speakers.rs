//! Who said what in a meeting: the turns of a recording with a number for each voice. The model
//! runs on the phone, and the memory it needs is free again when the turns are known.

use crate::downloads::{self, Downloads};
use crate::{DownloadProgress, MobileError, lock};
use hushpen_core::catalog::ModelFile;
use hushpen_engine::{PcmSource, WavSource};
use hushpen_tts::diarize::Diarizer;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const FOLDER: &str = "models/speakers";
const MODEL: &str = "nemotron-3-diarization-q8_0.gguf";
/// The labels come after the meeting, so they leave the other cores to the app.
const THREADS_MAX: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SpeakerTurn {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Counts from 0 in the order in which people first speak.
    pub speaker: u32,
}

#[uniffi::export(with_foreign)]
pub trait StepProgress: Send + Sync {
    /// `part` is what is done, from 0 to 1. False cancels, and the work stops soon after.
    fn step(&self, part: f32) -> bool;
}

#[derive(uniffi::Object)]
pub struct SpeakerLabels {
    data: PathBuf,
    files: Vec<ModelFile>,
    downloads: Downloads,
    working: Mutex<()>,
}

#[uniffi::export]
impl SpeakerLabels {
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data_dir);
        if !data.is_absolute() {
            return Err(MobileError::invalid("data folder must be absolute"));
        }
        Ok(Arc::new(Self {
            data,
            files: files(),
            downloads: Downloads::default(),
            working: Mutex::new(()),
        }))
    }

    /// What the download takes.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    pub fn ready(&self) -> bool {
        downloads::ready(&self.dir(), &self.files)
    }

    pub fn download(
        &self,
        progress: Option<Arc<dyn DownloadProgress>>,
    ) -> Result<bool, MobileError> {
        self.downloads.run(
            &self.data,
            "speakers",
            &self.dir(),
            &self.files,
            progress.as_deref(),
        )
    }

    pub fn cancel_download(&self) {
        self.downloads.cancel();
    }

    pub fn delete(&self) -> Result<(), MobileError> {
        if self.downloads.running() {
            return Err(MobileError::failed("the speaker model is downloading"));
        }
        let _working = self
            .working
            .try_lock()
            .map_err(|_| MobileError::failed("the speaker model is in use"))?;
        match std::fs::remove_dir_all(self.dir()) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(MobileError::failed(error))
            }
            _ => Ok(()),
        }
    }

    /// The turns of a 16 kHz recording by start time, or none after a cancel.
    pub fn turns(
        &self,
        wav_path: String,
        progress: Option<Arc<dyn StepProgress>>,
    ) -> Result<Option<Vec<SpeakerTurn>>, MobileError> {
        let path = Path::new(&wav_path);
        if !path.is_absolute() || !path.is_file() {
            return Err(MobileError::invalid(
                "recording must be an absolute file path",
            ));
        }
        let _working = lock(&self.working);
        if !self.ready() {
            return Err(MobileError::failed("Download the speaker model first."));
        }
        // Read piece by piece: an hour of samples would take 230 MB, and Android ends the app.
        let mut wav = WavSource::open(path).map_err(MobileError::failed)?;
        let length = wav.samples();
        let mut diarizer = Diarizer::open(
            &hushpen_tts::runtime::speakers_path(),
            &self.dir().join(MODEL),
            i32::try_from(crate::threads::auto_threads().min(THREADS_MAX)).unwrap_or(1),
        )
        .map_err(MobileError::failed)?;
        let turns = diarizer
            .turns(
                &mut |out| wav.read(out).map_err(|error| error.to_string()),
                length,
                &mut |part| progress.as_ref().is_none_or(|progress| progress.step(part)),
            )
            .map_err(MobileError::failed)?;
        Ok(turns.map(|turns| {
            turns
                .iter()
                .map(|turn| SpeakerTurn {
                    start_ms: turn.start_ms,
                    end_ms: turn.end_ms,
                    speaker: turn.speaker,
                })
                .collect()
        }))
    }
}

impl SpeakerLabels {
    fn dir(&self) -> PathBuf {
        self.data.join(FOLDER)
    }
}

/// NVIDIA Nemotron 3 Diarization (OpenMDW License 1.1), converted for transcribe.cpp.
fn files() -> Vec<ModelFile> {
    vec![ModelFile {
        file: MODEL.into(),
        bytes: 108_664_384,
        sha256: "8bb6dbb3de10c94f2b413e83e0219f6a7c4a86e3a9be3074e2b46e17b9770028".into(),
        url: "https://huggingface.co/handy-computer/Nemotron-3-Diarization-gguf/resolve/dfb4385f5adcd8a108821404b787dbf3835b4590/Nemotron-3-Diarization-Q8_0.gguf".into(),
        replaces: Vec::new(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(folder: &Path) -> Arc<SpeakerLabels> {
        SpeakerLabels::new(folder.to_string_lossy().into_owned()).unwrap()
    }

    #[test]
    fn the_model_is_a_pinned_download() {
        for file in files() {
            assert_eq!(file.sha256.len(), 64);
            assert!(file.bytes > 1_000_000);
            assert!(
                hushpen_store::net::policy::Policy::model_download()
                    .check_start(&file.url)
                    .is_ok(),
                "{}",
                file.url
            );
        }
    }

    #[test]
    fn a_recording_needs_the_model_and_a_full_path() {
        let folder = tempfile::tempdir().unwrap();
        let labels = labels(folder.path());
        let wav = folder.path().join("meeting.wav");
        std::fs::write(&wav, b"RIFF").unwrap();
        let wav = wav.to_string_lossy().into_owned();
        assert!(!labels.ready());
        let refused = labels.turns(wav, None).unwrap_err();
        assert!(refused.to_string().contains("Download the speaker model"));
        assert!(labels.turns("meeting.wav".into(), None).is_err());
        labels.delete().unwrap();
    }
}
