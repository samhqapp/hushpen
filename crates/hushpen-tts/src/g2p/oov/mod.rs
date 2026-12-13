//! Phonemes for words no lexicon knows (names like `Patel`, brands like `Kubernetes`, typos),
//! from a small neural model instead of espeak-ng, which is GPL (D-68).
//!
//! The model (`g2p.onnx`, built into the worker) is a 4-layer transformer of 3.2 M weights,
//! stored as int8. We trained it on misaki's US gold and silver lexicons (Apache-2.0) and the
//! CMUdict words they lack (BSD-2-Clause), mapped to misaki's phonemes. It reads one word in one
//! pass, with no decoding loop: each letter goes in 3 times, and each of those slots comes out as
//! one phoneme or a blank (CTC). Dropping repeats and blanks gives the phonemes, stress marks
//! included, in misaki's alphabet. The model runs on the ONNX Runtime library sherpa-onnx ships.
//!
//! Rebuild (`train/`, Python with torch, onnx, onnxruntime, onnxscript): `build_sets.py`, then
//! `train.py out 256 4 15`, `export.py out 256 4` (copy `g2p.int8.onnx` here), `score.py`.

use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const MODEL: &[u8] = include_bytes!("g2p.onnx");
/// The model's letters: index 0 pads, so a letter's id is its index here.
const LETTERS: &str = "_'-abcdefghijklmnopqrstuvwxyz";
/// The model's phonemes: index 0 is the CTC blank.
const PHONEMES: &str = "_AIOWYbdfhijklmnpstuvwzæðŋɑɔəɛɜɡɪɹɾʃʊʌʒʔʤʧˈˌθᵊᵻ";
/// The model was trained on words up to this long; a longer one is left to the pipeline.
const MAX_LETTERS: usize = 32;
/// The cache forgets everything when it holds this many words, so a long session cannot grow
/// it without bound.
const CACHE_WORDS: usize = 20_000;
/// The vowels of [`PHONEMES`]: an answer without one is no word.
const VOWELS: &str = "AIOWYiuæɑɔəɛɜɪʊʌᵊᵻ";

/// Phonemes for a word no lexicon and no rule knows, such as the name `Patel`.
pub trait OovModel: Send + Sync {
    /// The phonemes of `word` in misaki's alphabet with stress marks (`pətˈɛl`), or `None`.
    /// A flap `ɾ` or a glottal stop `ʔ` may appear; Kokoro v1.0 wants them as `T` and `t`.
    fn phonemes(&self, word: &str) -> Option<String>;
}

/// The unknown-word model, with its answers cached per word.
pub struct NeuralOov {
    session: Mutex<Session>,
    cache: Mutex<HashMap<String, Option<String>>>,
}

/// One ONNX Runtime environment per process; sherpa-onnx's library is the one opened.
static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();

impl NeuralOov {
    /// Loads the model on the ONNX Runtime library at `onnxruntime`.
    pub fn load(onnxruntime: &Path) -> Result<Self, String> {
        let failed = |error: String| format!("cannot load the unknown-word model: {error}");
        let environment = ENVIRONMENT
            .get_or_init(|| {
                ort::init_from(onnxruntime)
                    .map_err(|error| error.to_string())?
                    .with_name("hushpen-g2p")
                    .build()
                    .map_err(|error| error.to_string())
            })
            .as_ref()
            .map_err(|error| failed(error.clone()))?;
        // One thread: a word is a few hundred slots, and the voice model owns the other cores.
        let session = Session::builder(environment)
            .and_then(|builder| builder.with_intra_threads(1).map_err(Into::into))
            .and_then(|mut builder| builder.commit_from_memory(MODEL))
            .map_err(|error| failed(error.to_string()))?;
        Ok(Self {
            session: Mutex::new(session),
            cache: Mutex::new(HashMap::new()),
        })
    }

    fn run(&self, letters: Vec<i64>) -> Option<String> {
        let shape = [1, letters.len()];
        let input = Tensor::from_array((shape, letters)).ok()?;
        let mut session = self.session.lock().unwrap_or_else(|p| p.into_inner());
        let outputs = session.run(ort::inputs!["chars" => input]).ok()?;
        let (_, ids) = outputs["phonemes"].try_extract_tensor::<i64>().ok()?;
        let phonemes = collapse(ids);
        phonemes
            .chars()
            .any(|c| VOWELS.contains(c))
            .then_some(phonemes)
    }
}

impl OovModel for NeuralOov {
    fn phonemes(&self, word: &str) -> Option<String> {
        let key = word.to_lowercase();
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(known) = cache.get(&key) {
            return known.clone();
        }
        let phonemes = encode(&key).and_then(|letters| self.run(letters));
        if cache.len() >= CACHE_WORDS {
            cache.clear();
        }
        cache.insert(key, phonemes.clone());
        phonemes
    }
}

/// The letter ids of `word` (lowercase), or `None` when it holds a character the model does
/// not read or is too long.
fn encode(word: &str) -> Option<Vec<i64>> {
    let ids: Vec<i64> = word
        .chars()
        .map(|c| crate::phonemes::fold(c).to_ascii_lowercase())
        .map(|c| LETTERS[1..].find(c).map(|at| at as i64 + 1))
        .collect::<Option<_>>()?;
    (1..=MAX_LETTERS)
        .contains(&ids.len())
        .then_some(ids)
        .filter(|ids| ids.iter().any(|&id| id > 2))
}

/// CTC: a phoneme repeated in neighbouring slots is one phoneme; blanks are dropped.
fn collapse(ids: &[i64]) -> String {
    let phonemes: Vec<char> = PHONEMES.chars().collect();
    let mut out = String::new();
    let mut previous = 0;
    for &id in ids {
        if id != previous
            && let Some(&phoneme) = usize::try_from(id).ok().and_then(|id| phonemes.get(id))
            && id != 0
        {
            out.push(phoneme);
        }
        previous = id;
    }
    out
}

#[cfg(test)]
mod tests;
