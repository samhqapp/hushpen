//! The Kokoro model on sherpa-onnx: the worker's real backend. It hands Phonon models to
//! [`crate::phonon`], which needs no library, and NeuTTS models to [`crate::neutts`].

use crate::backend::{Backend, CancelFlag, JobError, LoadError, LoadSpec, Session, TtsEngine};
use crate::clean::Cleaner;
use crate::g2p::G2p;
use crate::g2p::oov::NeuralOov;
use crate::g2p::tagger::Perceptron;
use crate::mix;
use crate::model_file;
use crate::runtime;
use crate::sherpa::{Api, KokoroFiles, Tts};
use hushpen_core::error::{SPEECH_FAILED, SPEECH_VOICE_MISSING};
use hushpen_core::kokoro::{
    DEFAULT_VOICE, FILES, KokoroVoice, MIX_DIR, MIX_SPEAKER, MODEL_FILE, SAMPLE_RATE, TOKENS_FILE,
    VOICES, VOICES_FILE, VoiceMix, find_voice,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Opens the library on the first load, so a worker without it still starts and answers.
pub struct SherpaBackend {
    library: PathBuf,
    api: Mutex<Option<Arc<Api>>>,
}

impl SherpaBackend {
    pub fn new(library: PathBuf) -> Self {
        Self {
            library,
            api: Mutex::new(None),
        }
    }

    /// The opened library. A failed open is tried again on the next call.
    pub fn api(&self) -> Result<Arc<Api>, String> {
        let mut api = self
            .api
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(api) = api.as_ref() {
            return Ok(Arc::clone(api));
        }
        let opened = Arc::new(Api::open(&self.library)?);
        *api = Some(Arc::clone(&opened));
        Ok(opened)
    }
}

impl Backend for SherpaBackend {
    fn load(&self, spec: &LoadSpec) -> Result<Box<dyn Session>, LoadError> {
        match spec.engine {
            TtsEngine::Kokoro => {}
            TtsEngine::Phonon => return crate::phonon::load(spec),
            TtsEngine::NeuTts => return crate::neutts::load(&runtime::neutts_path(), spec),
        }
        let failed = |detail: String| LoadError { detail };
        if let Some(missing) = FILES.iter().find(|file| !spec.dir.join(file).is_file()) {
            return Err(failed(format!("{} has no {missing}", spec.dir.display())));
        }
        let api = self.api().map_err(failed)?;
        // The American lexicon unpacks while the model loads, so the first sentence does not wait.
        std::thread::spawn(|| G2p::new(false));
        // Without it, unknown words fall back to lexicon pieces or letter names.
        let oov = NeuralOov::load(&runtime::onnxruntime_path())
            .inspect_err(|problem| eprintln!("hushpen-tts: {problem}"))
            .ok()
            .map(Arc::new);
        let threads = i32::try_from(spec.threads).unwrap_or(i32::MAX).max(1);
        let model = model_file::runnable(&spec.dir.join(MODEL_FILE), threads).map_err(failed)?;
        let voices = spec.dir.join(VOICES_FILE);
        let mut session = KokoroSession {
            api,
            model,
            tokens: spec.dir.join(TOKENS_FILE),
            mixes: spec
                .dir
                .parent()
                .map_or_else(|| spec.dir.join(MIX_DIR), |tts| tts.join(MIX_DIR)),
            threads,
            tts: None,
            loaded: voices.clone(),
            voices,
            g2p: [None, None],
            oov,
        };
        let tts = session
            .load_voices(&session.voices.clone())
            .map_err(failed)?;
        let speakers = tts.speakers();
        if usize::try_from(speakers).unwrap_or(0) < VOICES.len() || tts.sample_rate() != SAMPLE_RATE
        {
            return Err(failed(format!(
                "not the Kokoro model: {speakers} speakers at {} Hz",
                tts.sample_rate()
            )));
        }
        Ok(Box::new(session))
    }
}

struct KokoroSession {
    api: Arc<Api>,
    model: PathBuf,
    tokens: PathBuf,
    /// The pinned `voices.bin`, never written.
    voices: PathBuf,
    /// Where the voices files of mixes go: `models/tts/mixes`.
    mixes: PathBuf,
    threads: i32,
    /// `None` after a failed reload; the next job loads again.
    tts: Option<Tts>,
    /// The voices file `tts` was loaded with: `voices` or a mix file. Every offered voice
    /// speaks the same from either, because a mix file changes only [`MIX_SPEAKER`].
    loaded: PathBuf,
    /// The American and the British pipeline, each made on its first sentence. A lexicon
    /// takes 0.1 to 0.3 s to unpack and stays in memory for the whole process.
    g2p: [Option<G2p>; 2],
    /// The unknown-word model both pipelines share (D-68); `None` when it did not load.
    oov: Option<Arc<NeuralOov>>,
}

impl KokoroSession {
    /// The model with `voices` as its voices file, loaded again only when it was loaded with
    /// another one.
    fn load_voices(&mut self, voices: &Path) -> Result<&mut Tts, String> {
        if self.loaded != voices {
            // The model leaves memory before it comes back with the other file.
            self.tts = None;
        }
        if self.tts.is_none() {
            let files = KokoroFiles {
                model: &self.model,
                voices,
                tokens: &self.tokens,
            };
            self.tts = Some(Tts::kokoro(Arc::clone(&self.api), &files, self.threads)?);
            self.loaded = voices.to_path_buf();
        }
        self.tts
            .as_mut()
            .ok_or_else(|| "the model did not load".to_owned())
    }

    /// The speaker of `voice` and the voices file that holds it: `None` for whichever file is
    /// loaded.
    /// The speaker, its mix file, and whether it speaks British English (a mix speaks as its
    /// largest share).
    fn speaker(&self, voice: &str) -> Result<(i32, Option<PathBuf>, bool), JobError> {
        let british = |found: &KokoroVoice| found.language() == "en-GB";
        if let Some(found) = find_voice(voice) {
            return Ok((found.speaker, None, british(found)));
        }
        let mix = VoiceMix::parse(voice).ok_or_else(|| JobError::Failed {
            code: SPEECH_VOICE_MISSING,
            detail: voice.to_owned(),
        })?;
        let file =
            mix::ensure(&self.voices, &self.mixes, &mix).map_err(|detail| JobError::Failed {
                code: SPEECH_FAILED,
                detail,
            })?;
        let main = mix.parts.iter().max_by_key(|(_, share)| *share);
        Ok((
            MIX_SPEAKER,
            Some(file),
            main.is_some_and(|(found, _)| british(found)),
        ))
    }
}

impl Session for KokoroSession {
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
        let (speaker, file, british) = self.speaker(voice.unwrap_or(DEFAULT_VOICE))?;
        let oov = self.oov.clone();
        let sentences = self.g2p[usize::from(british)]
            .get_or_insert_with(|| match oov {
                Some(oov) => {
                    G2p::with_hooks(british, Box::new(Perceptron::default()), Box::new(oov))
                }
                None => G2p::new(british),
            })
            .sentences(text);
        if sentences.is_empty() {
            return Ok(());
        }
        let file = file.unwrap_or_else(|| self.loaded.clone());
        let failed = |detail| JobError::Failed {
            code: SPEECH_FAILED,
            detail,
        };
        let mut cleaner = Cleaner::new();
        let mut cleaned = Vec::new();
        let result = self.load_voices(&file).map_err(failed)?.generate(
            &sentences,
            speaker,
            speed,
            &mut |samples| {
                if cancel.is_cancelled() {
                    return false;
                }
                cleaned.clear();
                cleaned.extend_from_slice(samples);
                cleaner.run(&mut cleaned);
                sink(&cleaned);
                true
            },
        );
        if cancel.is_cancelled() {
            return Err(JobError::Cancelled);
        }
        result.map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_folder_without_the_model_files_fails_before_the_library_opens() {
        let dir = std::env::temp_dir().join("hushpen-tts-no-model");
        let backend = SherpaBackend::new(PathBuf::from("/nonexistent/lib"));
        let spec = LoadSpec {
            dir,
            engine: TtsEngine::Kokoro,
            threads: 2,
            idle: Some(Duration::from_secs(1)),
        };
        let Err(problem) = backend.load(&spec) else {
            panic!("no model, no load");
        };
        assert!(problem.detail.contains(MODEL_FILE), "{}", problem.detail);
    }
}
