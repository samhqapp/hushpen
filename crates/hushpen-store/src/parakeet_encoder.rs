//! Optional, user-requested companion of the desktop Parakeet model.
//! The engine only reads stamps. Network access stays in the app's download worker.

use crate::model_files::{self, Check};
use hushpen_core::catalog::{self, ModelFile};
use std::path::{Path, PathBuf};

/// Its folder, in the folder of the speech models.
pub const BUNDLE: &str = "parakeet_v3/Encoder.mlmodelc";

fn complete(dir: &Path, pins: &[ModelFile]) -> bool {
    pins.iter().all(|file| {
        model_files::check(&dir.join(&file.file), file.bytes, &file.sha256) == Check::Ready
    })
}

/// Look beside the loaded weights on every eligible job, even if the engine was
/// already warm when the extra was installed or removed.
pub fn installed(model: &Path) -> Option<PathBuf> {
    let dir = model.parent()?.join(BUNDLE);
    if !dir.is_dir() {
        return None;
    }
    let parent = &catalog::embedded().whisper(catalog::SPEECH_DEFAULT)?.files[0];
    (model.file_name()? == parent.file.as_str() && complete(&dir, catalog::parakeet_encoder()))
        .then_some(dir)
}

#[cfg(feature = "downloads")]
mod install;
#[cfg(feature = "downloads")]
pub use install::{State, cancel, delete, start, state};
