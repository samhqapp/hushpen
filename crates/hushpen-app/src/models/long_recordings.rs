//! The add-on of Hushpen P for long recordings. It is a row under its model, for a Mac that can
//! use it. It shares the row, the button and the details of every other model; only its download
//! is its own, because `hushpen_store` puts the whole folder in place at once.

use super::{ModelKind, ModelState, Models, Row};
use crate::net::download::{Failure, Outcome, Progress};
use hushpen_core::catalog::{Languages, ModelEntry, ModelInfo, SPEECH_DEFAULT, parakeet_encoder};
use hushpen_store::data_dir::DataDir;
use hushpen_store::parakeet_encoder as encoder;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) const ID: &str = "parakeet-long-recordings";

/// Below this, and before macOS 14, the engine does not use it.
const LEAST_MEMORY: u64 = 24 << 30;
const LEAST_MACOS: isize = 14;

/// Gets the add-on, and blocks until it is there. Tests pass a fake.
pub type Fetch =
    dyn Fn(&DataDir, &mut dyn FnMut(Progress)) -> Result<Outcome, Failure> + Send + Sync;

/// The download of the add-on, or `None` on a computer that cannot use it.
pub fn for_this_computer() -> Option<Arc<Fetch>> {
    let macos = hushpen_platform::machine::apple_silicon_macos();
    fits(macos, hushpen_platform::memory::total_ram_bytes()).then(|| Arc::new(encoder::start) as _)
}

fn fits(macos: Option<isize>, memory: Option<u64>) -> bool {
    macos.is_some_and(|version| version >= LEAST_MACOS)
        && memory.is_some_and(|bytes| bytes >= LEAST_MEMORY)
}

/// It has no rating. What it adds to the memory is small, and no other row says it.
pub(super) fn entry() -> ModelEntry {
    ModelEntry {
        id: ID.to_owned(),
        kind: ModelKind::SpeechExtra,
        name: "Long recordings add-on".to_owned(),
        files: parakeet_encoder().to_vec(),
        license: "CC-BY-4.0".to_owned(),
        languages: Languages::European,
        default: false,
        new: false,
        gated: false,
        info: Some(ModelInfo {
            description: "Hushpen uses the Neural Engine and the graphics chip together for \
                          recordings over 5 minutes."
                .to_owned(),
            speed: 1,
            accuracy: 1,
            quantization: String::new(),
            ram_idle_bytes: 0,
            ram_peak_bytes: 0,
            // Median of 5 runs on an M4 Pro: 0.98 s in place of 2.29 s for 5 minutes, and 5.26 s
            // in place of 12.08 s for 30 minutes.
            recommended_for: "Recordings over 5 minutes. They take less than half the time."
                .to_owned(),
            source_page: "https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v3-coreml"
                .to_owned(),
        }),
    }
}

/// Gets the add-on on a worker. A cancel can come before `fetch` knows of this job, so each
/// report looks at the flag again.
pub(super) fn run(
    fetch: &Fetch,
    data: &DataDir,
    cancel: &AtomicBool,
    report: &mut dyn FnMut(Progress),
) -> Result<Outcome, Failure> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(Outcome::Cancelled);
    }
    fetch(data, &mut |step| {
        if cancel.load(Ordering::Relaxed) {
            encoder::cancel(data);
        }
        report(step);
    })
}

impl Models {
    /// Whether `row` is the add-on, and the model it belongs to is not on this computer.
    pub(super) fn waits_for_its_model(&self, row: &Row) -> bool {
        row.entry.kind == ModelKind::SpeechExtra
            && row.state == ModelState::NotDownloaded
            && self
                .row(SPEECH_DEFAULT)
                .is_none_or(|model| model.state != ModelState::Ready)
    }

    pub(super) fn what_it_waits_for(&self) -> String {
        let name = self
            .row(SPEECH_DEFAULT)
            .map_or("the speech model", |row| row.entry.name.as_str());
        format!("Get {name} first. Then recordings over 5 minutes take less than half the time.")
    }
}

#[cfg(test)]
#[path = "long_recordings_tests.rs"]
mod tests;
