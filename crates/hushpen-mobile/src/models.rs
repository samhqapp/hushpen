use crate::{MobileError, lock};
use hushpen_core::catalog::{self, ModelEntry};
use hushpen_store::model_files::{self, Check, Verdict};
use hushpen_store::net::{download, fetch::UreqFetcher, policy::Policy};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ModelKind {
    Speech,
    Cleanup,
    SystemCleanup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ModelStatus {
    Missing,
    Ready,
    NeedsVerification,
    Damaged,
    System,
}

/// The catalog's line and ratings for a model, kept apart from `Model` so old callers still build.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModelDetails {
    pub description: String,
    /// From 1, the slowest, to 5, the fastest.
    pub speed: u8,
    /// From 1 to 5, the most accurate.
    pub accuracy: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SpeechLanguage {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModelFacts {
    pub languages: Vec<SpeechLanguage>,
    pub ram_peak_bytes: u64,
    pub streams: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub kind: ModelKind,
    pub bytes: u64,
    pub recommended: bool,
    pub status: ModelStatus,
}

/// A model that needs more memory than this phone has. It is only shown, never downloaded.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LargeModel {
    pub id: String,
    pub name: String,
    pub kind: ModelKind,
    pub bytes: u64,
    pub description: String,
    /// The smallest phone that runs it, as the size in GB it is sold with.
    pub memory_gb: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StoredModel {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    pub modified_ms: i64,
    /// The phone apps no longer offer this model. Its file only takes space.
    pub retired: bool,
}

#[uniffi::export(with_foreign)]
pub trait DownloadProgress: Send + Sync {
    /// A tap can cancel the work before the worker has claimed its model.
    fn cancelled(&self) -> bool;
    fn queued(&self);
    fn bytes(&self, done: u64, total: u64);
    fn verifying(&self);
}

#[derive(uniffi::Object)]
pub struct ModelRepository {
    data: PathBuf,
    physical_memory_bytes: u64,
    /// The codes of the languages the person prefers, best first.
    languages: Mutex<Vec<String>>,
    downloads: crate::downloads::Downloads,
}

#[uniffi::export]
impl ModelRepository {
    #[uniffi::constructor]
    pub fn new(data: String) -> Result<Arc<Self>, MobileError> {
        Self::with_memory(data, 0)
    }

    #[uniffi::constructor]
    pub fn with_memory(data: String, physical_memory_bytes: u64) -> Result<Arc<Self>, MobileError> {
        let data = PathBuf::from(data);
        if !data.is_absolute() {
            return Err(MobileError::invalid(
                "the data folder must be an absolute path",
            ));
        }
        std::fs::create_dir_all(data.join("cache/downloads")).map_err(MobileError::failed)?;
        std::fs::create_dir_all(data.join("models/whisper")).map_err(MobileError::failed)?;
        std::fs::create_dir_all(data.join("models/llm")).map_err(MobileError::failed)?;
        model_files::sweep_partials(
            &data.join("cache/downloads"),
            std::time::Duration::from_secs(7 * 24 * 3600),
        );
        Ok(Arc::new(Self {
            data,
            physical_memory_bytes,
            languages: Mutex::new(Vec::new()),
            downloads: Default::default(),
        }))
    }

    /// The languages the person prefers, as BCP 47 tags such as `hi-IN`, best first. The
    /// recommended speech model follows them: it is the TinyASR model of the first one that has
    /// one, and TinyASR English without any.
    pub fn set_languages(&self, languages: Vec<String>) {
        *lock(&self.languages) = languages
            .iter()
            .filter_map(|tag| hushpen_core::language::from_tag(tag).map(str::to_owned))
            .collect();
    }

    /// What the catalog says about one model: its line and its 1 to 5 ratings. `None` for the
    /// system model or an id this phone does not offer.
    pub fn details(&self, id: String) -> Option<ModelDetails> {
        let info = self.model(&id).ok()?.info.as_ref()?;
        Some(ModelDetails {
            description: info.description.clone(),
            // The catalog counts half dots; the phone shows whole dots, a half rounded up.
            speed: info.speed.div_ceil(2),
            accuracy: info.accuracy.div_ceil(2),
        })
    }

    pub fn facts(&self, id: String) -> Option<ModelFacts> {
        let entry = self.model(&id).ok()?;
        let mut languages: Vec<_> = catalog::language_codes(entry.languages)
            .into_iter()
            .map(|code| SpeechLanguage {
                code: code.into(),
                name: hushpen_core::language::name(code).unwrap_or(code).into(),
            })
            .collect();
        languages.sort_by(|a, b| (a.code != "en", &a.name).cmp(&(b.code != "en", &b.name)));
        Some(ModelFacts {
            languages,
            ram_peak_bytes: entry.info.as_ref().map_or(0, |info| info.ram_peak_bytes),
            streams: entry.id == catalog::SPEECH_UNIFIED,
        })
    }

    pub fn models(&self) -> Vec<Model> {
        let recommended = self.recommended();
        let mut models: Vec<_> = catalog::phone_models(self.physical_memory_bytes)
            .into_iter()
            .map(|entry| {
                let pin = &entry.files[0];
                Model {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    kind: kind(entry),
                    bytes: entry.bytes(),
                    recommended: entry.id == recommended || entry.id == catalog::LLM_EDIT,
                    status: match model_files::check(&self.path(entry), pin.bytes, &pin.sha256) {
                        Check::Missing => ModelStatus::Missing,
                        Check::Ready => ModelStatus::Ready,
                        Check::NeedsHash => ModelStatus::NeedsVerification,
                        Check::WrongSize => ModelStatus::Damaged,
                    },
                }
            })
            .collect();
        let cleanup = models
            .iter()
            .position(|model| model.kind == ModelKind::Cleanup)
            .unwrap_or(models.len());
        models.insert(
            cleanup,
            Model {
                id: "system".into(),
                name: "System model".into(),
                kind: ModelKind::SystemCleanup,
                bytes: 0,
                recommended: true,
                status: ModelStatus::System,
            },
        );
        models
    }

    /// The models of the phone catalog that need more memory than this phone has.
    pub fn too_large(&self) -> Vec<LargeModel> {
        catalog::phone_models_too_large(self.physical_memory_bytes)
            .into_iter()
            .map(|(entry, memory_gb)| LargeModel {
                id: entry.id.clone(),
                name: entry.name.clone(),
                kind: kind(entry),
                bytes: entry.bytes(),
                description: entry
                    .info
                    .as_ref()
                    .map_or_else(String::new, |info| info.description.clone()),
                memory_gb,
            })
            .collect()
    }

    /// Runs on the caller's worker thread. A cancelled download returns false.
    pub fn download(
        &self,
        id: String,
        progress: Option<Arc<dyn DownloadProgress>>,
    ) -> Result<bool, MobileError> {
        let entry = self.model(&id)?;
        let job = self.downloads.claim(&id)?;
        if progress
            .as_ref()
            .is_some_and(|callback| callback.cancelled())
        {
            return Ok(false);
        }
        let pin = &entry.files[0];
        let dest = self.path(entry);
        let ready = self.verify_entry(entry, &job.cancel)?;
        if job.cancel.load(Ordering::Acquire) {
            return Ok(false);
        }
        if ready {
            return Ok(true);
        }
        let partial = self
            .data
            .join("cache/downloads")
            .join(format!("{}.download", pin.file));
        let needed = crate::downloads::remaining(&partial, pin.bytes);
        crate::download_queue::transfer(
            &self.data,
            &id,
            needed,
            pin.bytes,
            &job.cancel,
            progress.as_deref(),
            |report| {
                let policy = Policy::model_download();
                let downloader =
                    download::Downloader::new(policy, Box::new(UreqFetcher::new(&policy)));
                let outcome = downloader
                    .run_retaining_partial_on_cancel(
                        &download::Spec {
                            url: pin.url.clone(),
                            bytes: pin.bytes,
                            sha256: pin.sha256.clone(),
                            partial: partial.clone(),
                            dest: dest.clone(),
                        },
                        &job.cancel,
                        &mut |event| match event {
                            download::Progress::Bytes { done, .. } => report(done),
                            download::Progress::Verifying => {
                                if let Some(progress) = &progress {
                                    progress.verifying()
                                }
                            }
                        },
                    )
                    .map_err(|failure| MobileError::coded(failure.code, &failure.detail))?;
                Ok(outcome == download::Outcome::Done)
            },
        )
    }

    pub fn cancel_download(&self) {
        self.downloads.cancel();
    }

    pub fn stop_download(&self, id: String) {
        self.downloads.stop(&id);
    }

    pub fn selection_after_download(
        &self,
        current: String,
        downloaded: String,
    ) -> Result<String, MobileError> {
        let entry = self.model(&downloaded)?;
        if entry.kind != catalog::ModelKind::Speech {
            return Err(MobileError::invalid("choose a speech model for dictation"));
        }
        selection_after_download(&self.models(), &current, &downloaded, self.recommended())
    }

    pub fn verify(&self, id: String) -> Result<bool, MobileError> {
        let entry = self.model(&id)?;
        let job = self.downloads.claim(&id)?;
        self.verify_entry(entry, &job.cancel)
    }

    /// The speech model to use for the saved choice `current`. A choice this phone no longer
    /// offers moves to the recommended model or another downloaded one. Empty means that the
    /// person has to choose a model.
    pub fn usable_speech(&self, current: String) -> String {
        let models = self.models();
        let speech = models
            .iter()
            .filter(|model| model.kind == ModelKind::Speech);
        if current.is_empty() || speech.clone().any(|model| model.id == current) {
            return current;
        }
        let ready: Vec<_> = speech
            .filter(|model| model.status == ModelStatus::Ready)
            .collect();
        ready
            .iter()
            .find(|model| model.recommended)
            .or_else(|| {
                ready
                    .iter()
                    .find(|model| model.id == catalog::PHONE_SPEECH_FALLBACK)
            })
            .or(ready.last())
            .map(|model| model.id.clone())
            .unwrap_or_default()
    }

    /// Every downloaded model, also one that the phone apps no longer offer.
    pub fn stored(&self) -> Vec<StoredModel> {
        catalog::phone_models(self.physical_memory_bytes)
            .into_iter()
            .chain(retired())
            .filter_map(|entry| {
                let file = std::fs::metadata(self.path(entry)).ok()?;
                Some(StoredModel {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    bytes: file.len(),
                    modified_ms: file
                        .modified()
                        .ok()
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |age| i64::try_from(age.as_millis()).unwrap_or(i64::MAX)),
                    retired: catalog::PHONE_RETIRED_SPEECH.contains(&entry.id.as_str()),
                })
            })
            .collect()
    }

    pub fn delete(&self, id: String) -> Result<(), MobileError> {
        let entry = retired()
            .find(|entry| entry.id == id)
            .map_or_else(|| self.model(&id), Ok)?;
        let _busy = self.downloads.claim(&id)?;
        model_files::remove(&self.path(entry)).map_err(MobileError::failed)
    }

    pub fn model_path(&self, id: String) -> Result<String, MobileError> {
        let entry = self.model(&id)?;
        let job = self.downloads.claim(&id)?;
        if !self.verify_entry(entry, &job.cancel)? {
            return Err(MobileError::failed("the model has not passed verification"));
        }
        Ok(self.path(entry).to_string_lossy().into_owned())
    }
}

fn kind(entry: &ModelEntry) -> ModelKind {
    if entry.kind == catalog::ModelKind::Cleanup {
        ModelKind::Cleanup
    } else {
        ModelKind::Speech
    }
}

fn selection_after_download(
    models: &[Model],
    current: &str,
    downloaded: &str,
    default: &str,
) -> Result<String, MobileError> {
    use hushpen_core::models::{self, ModelState};
    if !models
        .iter()
        .any(|model| model.id == downloaded && model.status == ModelStatus::Ready)
    {
        return Err(MobileError::failed(
            "the downloaded model has not passed verification",
        ));
    }
    let current = models::effective(current, Some(default));
    Ok(if models::should_adopt(
        catalog::ModelKind::Speech,
        downloaded,
        current,
        current,
        models.iter().map(|model| {
            (
                model.id.as_str(),
                if model.status == ModelStatus::Ready {
                    ModelState::Ready
                } else {
                    ModelState::NotDownloaded
                },
                false,
            )
        }),
    ) {
        downloaded
    } else {
        current
    }
    .to_owned())
}

impl ModelRepository {
    fn recommended(&self) -> &'static str {
        catalog::phone_speech_default(self.physical_memory_bytes, &lock(&self.languages))
    }

    fn model(&self, id: &str) -> Result<&'static ModelEntry, MobileError> {
        catalog::phone_models(self.physical_memory_bytes)
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| MobileError::invalid("this model is not available for this device"))
    }

    fn path(&self, entry: &ModelEntry) -> PathBuf {
        let folder = if entry.kind == catalog::ModelKind::Cleanup {
            "models/llm"
        } else {
            "models/whisper"
        };
        self.data.join(folder).join(&entry.files[0].file)
    }

    fn verify_entry(&self, entry: &ModelEntry, cancel: &AtomicBool) -> Result<bool, MobileError> {
        let pin = &entry.files[0];
        verify_file(&self.path(entry), pin.bytes, &pin.sha256, cancel)
    }
}

fn verify_file(
    path: &Path,
    bytes: u64,
    sha256: &str,
    cancel: &AtomicBool,
) -> Result<bool, MobileError> {
    match model_files::check(path, bytes, sha256) {
        Check::Ready => Ok(true),
        Check::Missing | Check::WrongSize => Ok(false),
        Check::NeedsHash => {
            model_files::verify(path, bytes, sha256, |_| !cancel.load(Ordering::Acquire))
                .map(|verdict| matches!(verdict, Verdict::Ready { .. }))
                .or_else(|error| {
                    if error.kind() == std::io::ErrorKind::Interrupted {
                        Ok(false)
                    } else {
                        Err(error)
                    }
                })
                .map_err(MobileError::failed)
        }
    }
}

fn retired() -> impl Iterator<Item = &'static ModelEntry> {
    catalog::PHONE_RETIRED_SPEECH
        .into_iter()
        .filter_map(|id| catalog::embedded().whisper(id))
}

pub(crate) fn phone_model(id: &str) -> Result<&'static ModelEntry, MobileError> {
    catalog::phone_models(u64::MAX)
        .into_iter()
        .find(|entry| entry.kind == catalog::ModelKind::Speech && entry.id == id)
        .ok_or_else(|| MobileError::failed("the catalog is missing a speech model"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_phone_memory_offers_small_speech_models_and_system_cleanup() {
        let directory = tempfile::tempdir().unwrap();
        let repository =
            ModelRepository::new(directory.path().to_string_lossy().into_owned()).unwrap();
        let models = repository.models();
        assert_eq!(
            models
                .iter()
                .map(|model| model.id.as_str())
                .skip(catalog::TINYASR_PACKS.len())
                .collect::<Vec<_>>(),
            [
                "base-q5_1",
                "tdt_ctc-110m-q8_0",
                "small-q5_1",
                catalog::PHONE_SPEECH_FALLBACK,
                "system"
            ]
        );
        assert!(models.iter().all(|model| {
            model.status == ModelStatus::System || model.status == ModelStatus::Missing
        }));
        assert_eq!(
            models
                .iter()
                .filter(|model| model.recommended)
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            [catalog::PHONE_SPEECH_DEFAULT, "system"]
        );
        assert!(repository.model_path("../../outside".into()).is_err());
        assert!(repository.details("system".into()).is_none());
        let details = repository.details(catalog::SPEECH_DEFAULT.into()).unwrap();
        assert!(repository.facts(catalog::SPEECH_NANO.into()).is_none());
        assert!((1..=5).contains(&details.speed) && (1..=5).contains(&details.accuracy));
        assert!(repository.download("s1-mini".into(), None).is_err());
        let large = repository.too_large();
        assert!(large.iter().any(|model| model.id == "s1-mini"));
        for model in large {
            assert!(model.memory_gb >= 4 && !model.description.is_empty());
            assert!(repository.download(model.id.clone(), None).is_err());
            assert!(models.iter().all(|offered| offered.id != model.id));
        }
    }

    #[test]
    fn repository_operations_enforce_phone_memory_and_model_kind() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().to_string_lossy().into_owned();
        let repository = ModelRepository::with_memory(root.clone(), 6_000_000_000).unwrap();
        assert!(repository.model(catalog::SPEECH_TURBO).is_err());
        assert!(
            repository
                .download(catalog::SPEECH_TURBO.into(), None)
                .is_err()
        );
        let cleanup = repository.model(catalog::LLM_CLEANUP).unwrap();
        assert_eq!(
            repository.path(cleanup),
            directory.path().join("models/llm/s1-mini.gguf")
        );
        assert!(repository.verify(catalog::LLM_GENERAL.into()).is_err());
        assert!(
            repository
                .download(catalog::LLM_GENERAL.into(), None)
                .is_err()
        );
        assert!(repository.model_path(catalog::LLM_GENERAL.into()).is_err());
        assert!(
            repository
                .selection_after_download(String::new(), catalog::LLM_CLEANUP.into())
                .is_err()
        );
        assert!(phone_model(catalog::LLM_CLEANUP).is_err());
        for memory in [5_500_000_000, 8_000_000_000] {
            let repository = ModelRepository::with_memory(root.clone(), memory).unwrap();
            let models = repository.models();
            assert_eq!(
                models
                    .iter()
                    .map(|model| model.id.as_str())
                    .skip(catalog::TINYASR_PACKS.len())
                    .collect::<Vec<_>>(),
                [
                    "base-q5_1",
                    "tdt_ctc-110m-q8_0",
                    "small-q5_1",
                    "parakeet-v3-q4_k",
                    "cohere-transcribe-2-nano-q8_0",
                    "nemotron-labs-unified-asr-0.6b-q8_0",
                    "system",
                    catalog::LLM_EDIT,
                    "s1-mini"
                ]
            );
            assert_eq!(
                models
                    .iter()
                    .find(|model| model.recommended)
                    .map(|model| model.id.as_str()),
                Some(catalog::PHONE_SPEECH_DEFAULT)
            );
            assert!(repository.model(catalog::LLM_GENERAL).is_err());
            assert!(repository.model("cohere-transcribe-2-q4_k").is_err());
        }
    }

    #[test]
    fn facts_list_the_languages_memory_and_streaming_of_a_model() {
        let directory = tempfile::tempdir().unwrap();
        let repository = ModelRepository::with_memory(
            directory.path().to_string_lossy().into_owned(),
            5_500_000_000,
        )
        .unwrap();
        let facts = |id: &str| repository.facts(id.into()).unwrap();
        let codes = |id: &str| {
            facts(id)
                .languages
                .into_iter()
                .map(|language| language.code)
                .collect::<Vec<_>>()
        };
        assert_eq!(codes("tdt_ctc-110m-q8_0"), ["en"]);
        assert_eq!(codes(catalog::SPEECH_NANO).len(), 14);
        assert_eq!(codes(catalog::SPEECH_DEFAULT).len(), 25);
        assert_eq!(codes("tinyasr-en"), ["en", "ru", "uk"]);
        assert_eq!(codes("tinyasr-hi"), ["hi", "mr", "ur"]);
        assert!(!facts("tinyasr-en").streams);
        let whisper = facts("base-q5_1");
        assert_eq!(whisper.languages.len(), 100);
        assert_eq!(
            (
                whisper.languages[0].name.as_str(),
                whisper.languages[1].name.as_str()
            ),
            ("English", "Afrikaans")
        );
        assert_eq!(whisper.ram_peak_bytes, 380_000_000);
        assert!(!whisper.streams);
        assert!(facts(catalog::SPEECH_UNIFIED).streams);
        assert!(repository.facts("system".into()).is_none());
        assert!(repository.facts(catalog::LLM_GENERAL.into()).is_none());
    }

    #[test]
    fn the_preferred_languages_pick_the_recommended_tinyasr_model() {
        let directory = tempfile::tempdir().unwrap();
        let repository =
            ModelRepository::new(directory.path().to_string_lossy().into_owned()).unwrap();
        let recommended = |tags: &[&str]| {
            repository.set_languages(tags.iter().map(|tag| (*tag).to_owned()).collect());
            let models = repository.models();
            let mut found = models
                .into_iter()
                .filter(|model| model.kind == ModelKind::Speech && model.recommended);
            let id = found.next().unwrap().id;
            assert!(found.next().is_none());
            id
        };
        assert_eq!(recommended(&["hi-IN", "en-US"]), "tinyasr-hi");
        assert_eq!(recommended(&["ca-ES", "nb-NO"]), "tinyasr-nl");
        assert_eq!(recommended(&["ca-ES"]), "tinyasr-en");
        assert_eq!(recommended(&[]), "tinyasr-en");
    }

    #[test]
    fn cancellation_belongs_to_one_model_operation() {
        let dir = tempfile::tempdir().unwrap();
        let repository = ModelRepository::new(dir.path().to_string_lossy().into()).unwrap();
        let first = repository.downloads.claim("a").unwrap();
        let other = repository.downloads.claim("b").unwrap();
        repository.stop_download("a".into());
        assert!(repository.downloads.claim("a").is_err());
        assert!(first.cancel.load(Ordering::Acquire));
        assert!(!other.cancel.load(Ordering::Acquire));
        drop(first);
        let second = repository.downloads.claim("a").unwrap();
        assert!(!second.cancel.load(Ordering::Acquire));
    }

    #[test]
    fn select_use_verify_and_remove_another_model_during_download() {
        let dir = tempfile::tempdir().unwrap();
        let repo = ModelRepository::new(dir.path().to_string_lossy().into()).unwrap();
        let _transfer = repo.downloads.claim("tinyasr-en").unwrap();
        let id = "base-q5_1".to_owned();
        let entry = repo.model(&id).unwrap();
        let path = repo.path(entry);
        std::fs::File::create(&path)
            .unwrap()
            .set_len(entry.files[0].bytes)
            .unwrap();
        model_files::write_stamp(&path, &entry.files[0].sha256).unwrap();
        assert_eq!(repo.usable_speech(id.clone()), id);
        assert_eq!(repo.model_path(id.clone()).unwrap(), path.to_string_lossy());
        assert!(repo.verify(id.clone()).unwrap());
        repo.delete(id).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn verification_uses_pinned_size_and_hash_and_rejects_changed_content() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("model.bin");
        let cancel = AtomicBool::new(false);
        assert!(!verify_file(&path, 3, "unused", &cancel).unwrap());
        std::fs::write(&path, b"abc").unwrap();
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_file(&path, 3, sha, &cancel).unwrap());
        assert!(model_files::is_verified(&path));
        assert!(!verify_file(&path, 3, &"0".repeat(64), &cancel).unwrap());
        assert!(!model_files::is_verified(&path));
    }

    #[test]
    fn a_download_keeps_a_ready_default_and_replaces_a_missing_one() {
        let model = |id: &str, status| Model {
            id: id.into(),
            name: id.into(),
            kind: ModelKind::Speech,
            bytes: 0,
            recommended: false,
            status,
        };
        let mut rows = vec![
            model(catalog::SPEECH_DEFAULT, ModelStatus::Ready),
            model("base-q5_1", ModelStatus::Ready),
        ];
        assert_eq!(
            selection_after_download(
                &rows,
                catalog::SPEECH_DEFAULT,
                "base-q5_1",
                catalog::SPEECH_DEFAULT
            )
            .unwrap(),
            catalog::SPEECH_DEFAULT
        );
        assert_eq!(
            selection_after_download(
                &rows,
                "base-q5_1",
                catalog::SPEECH_DEFAULT,
                catalog::SPEECH_DEFAULT
            )
            .unwrap(),
            "base-q5_1"
        );
        rows[0].status = ModelStatus::Missing;
        assert_eq!(
            selection_after_download(
                &rows,
                catalog::SPEECH_DEFAULT,
                "base-q5_1",
                catalog::SPEECH_DEFAULT,
            )
            .unwrap(),
            "base-q5_1"
        );
        assert!(
            selection_after_download(
                &rows,
                "base-q5_1",
                catalog::SPEECH_DEFAULT,
                catalog::SPEECH_DEFAULT
            )
            .is_err()
        );
    }

    #[test]
    fn a_retired_model_moves_the_choice_and_stays_until_it_is_deleted() {
        let directory = tempfile::tempdir().unwrap();
        let repository =
            ModelRepository::with_memory(directory.path().to_string_lossy().into(), 6_000_000_000)
                .unwrap();
        let turbo = || catalog::SPEECH_TURBO.to_owned();
        // A sparse file of the right size with the stamp of a finished check.
        let put = |id: &str| {
            let entry = catalog::embedded().whisper(id).unwrap();
            let path = repository.path(entry);
            let file = std::fs::File::create(&path).unwrap();
            file.set_len(entry.files[0].bytes).unwrap();
            model_files::write_stamp(&path, &entry.files[0].sha256).unwrap();
            path
        };
        let path = put(catalog::SPEECH_TURBO);
        assert_eq!(repository.usable_speech(String::new()), "");
        assert_eq!(repository.usable_speech(turbo()), "", "nothing is ready");
        assert_eq!(repository.usable_speech("base-q5_1".into()), "base-q5_1");
        put("base-q5_1");
        assert_eq!(repository.usable_speech(turbo()), "base-q5_1");
        put(catalog::PHONE_SPEECH_FALLBACK);
        assert_eq!(
            repository.usable_speech(turbo()),
            catalog::PHONE_SPEECH_FALLBACK
        );
        put(catalog::PHONE_SPEECH_DEFAULT);
        assert_eq!(
            repository.usable_speech(turbo()),
            catalog::PHONE_SPEECH_DEFAULT
        );

        let stored = repository.stored();
        let retired: Vec<_> = stored.iter().filter(|model| model.retired).collect();
        assert_eq!((stored.len(), retired.len()), (4, 1));
        assert_eq!(retired[0].id, catalog::SPEECH_TURBO);
        assert!(path.exists());
        repository.delete(turbo()).unwrap();
        assert!(!path.exists() && !model_files::stamp_path(&path).exists());
        assert!(repository.stored().iter().all(|model| !model.retired));
    }

    #[test]
    fn stored_models_are_listed_and_deleted_with_their_stamp() {
        let directory = tempfile::tempdir().unwrap();
        let repository =
            ModelRepository::with_memory(directory.path().to_string_lossy().into(), 0).unwrap();
        assert!(repository.stored().is_empty());
        let entry = repository.model("base-q5_1").unwrap();
        let path = repository.path(entry);
        std::fs::write(&path, b"partial").unwrap();
        std::fs::write(model_files::stamp_path(&path), b"{}").unwrap();
        let stored = repository.stored();
        assert_eq!(stored.len(), 1);
        assert_eq!((stored[0].id.as_str(), stored[0].bytes), ("base-q5_1", 7));
        assert!(stored[0].modified_ms > 0);
        assert!(repository.delete("unknown".into()).is_err());
        repository.delete("base-q5_1".into()).unwrap();
        assert!(!path.exists() && !model_files::stamp_path(&path).exists());
        assert!(repository.stored().is_empty());
        repository.delete("base-q5_1".into()).unwrap();
    }
}
