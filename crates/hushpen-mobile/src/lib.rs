//! The phone API shared by the native Android and iOS apps.

mod cancels;
mod clean_pieces;
mod dictation;
mod dictionary;
mod downloads;
mod engine;
mod gifs;
mod history;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
#[allow(unsafe_code)]
mod llama_pool;
mod local_cleanup;
mod memory;
mod models;
mod online;
mod remote_client;
mod speakers;
mod system_llm;
mod threads;
mod voice;

pub use dictation::{Dictation, DictationEffect, DictationEvent, DictationSnapshot};
pub use dictionary::{Dictionary, DictionaryEntry};
pub use engine::{Engine, LivePartial, Transcript};
pub use gifs::{Gif, GifError, GifFile, GifPage, GifSearch};
pub use history::{
    History, HistoryActivity, HistoryCursor, HistoryEntry, HistoryPage, HistoryTotals,
    NewHistoryEntry, SyncCursor, SyncNote, SyncReport,
};
pub use local_cleanup::{CleanupTiming, LocalCleanup};
pub use models::{
    DownloadProgress, Model, ModelDetails, ModelFacts, ModelKind, ModelRepository, ModelStatus,
    SpeechLanguage, StoredModel,
};
pub use online::{
    OnlineEndpoint, cancel_online_cleanup, online_cleanup, online_models, online_rewrite,
    online_transcribe,
};
pub use remote_client::{RemoteClient, RemoteDesktop, SyncPhase, SyncStatus};
pub use speakers::{SpeakerLabels, SpeakerTurn, StepProgress};
pub use system_llm::{
    CleanupOptions, CleanupPart, CleanupParts, CleanupProfile, CleanupResult, SystemCleanup,
    SystemLlm, clean_text, clean_text_prompted, clean_text_with, cleanup_profiles,
    valid_cleanup_prompt,
};
pub use voice::{ClonedVoice, Speaker, SpeechSink, VoiceChoice, VoiceModel};

uniffi::setup_scaffolding!();

/// The iOS app calls this when it leaves or enters the foreground: iOS rejects GPU work from the
/// background, so models loaded while it is true run on the CPU.
#[uniffi::export]
pub fn set_background(background: bool) {
    hushpen_engine::set_background(background);
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum MobileError {
    InvalidInput { detail: String },
    Failed { detail: String },
}

impl MobileError {
    pub(crate) fn invalid(detail: impl std::fmt::Display) -> Self {
        Self::InvalidInput {
            detail: detail.to_string(),
        }
    }

    pub(crate) fn failed(detail: impl std::fmt::Display) -> Self {
        Self::Failed {
            detail: detail.to_string(),
        }
    }

    /// The code stays in front: the apps see from it whether a new try can help, and take it off
    /// before a person reads the rest.
    pub(crate) fn coded(code: &str, detail: &str) -> Self {
        use hushpen_core::error::{
            ENGINE_CRASHED, MODEL_ACCESS_NEEDED, MODEL_HASH_MISMATCH, MODEL_NO_SPACE, TTS_CRASHED,
        };
        let words = match code {
            ENGINE_CRASHED => "Speech recognition stopped. Try again.",
            TTS_CRASHED => "Read aloud stopped. Try again.",
            MODEL_ACCESS_NEEDED => {
                "Hugging Face did not accept the token. Check that you accepted the terms on the \
                 model's page with the same account, and that the token can read."
            }
            MODEL_HASH_MISMATCH => "The downloaded file is damaged. Try again.",
            MODEL_NO_SPACE => "There is not enough free space for this download.",
            _ => detail,
        };
        Self::failed(format!("{code}: {words}"))
    }
}

impl std::fmt::Display for MobileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput { detail } | Self::Failed { detail } => detail.fmt(formatter),
        }
    }
}

impl std::error::Error for MobileError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for MobileError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::failed(error)
    }
}

pub(crate) fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
