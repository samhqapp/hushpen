//! What ran for a dictation, read from what the app holds anyway when the row is saved. Nothing
//! is measured for it, so a dictation takes no longer.

use super::Controller;
use crate::ai_cleanup::Timing;
use gpui_kit::App;
use hushpen_audio::Connection;
use hushpen_store::history::{Facts, MicKind, Place};
use std::time::Instant;

/// What the caller knows about one run.
pub(super) struct Ran {
    /// The recording started. A model load that ended later was for this run.
    pub since: Option<Instant>,
    /// The speech model was in memory when the recording stopped.
    pub in_memory: Option<bool>,
    /// The speech ran on another computer.
    pub remote_speech: bool,
    pub cleanup: Timing,
}

impl Controller {
    /// Whether the speech model is in memory now. `None` without a model on this computer.
    pub(super) fn holds_speech_model(&self) -> Option<bool> {
        Some(self.engine.live_client.as_ref()?.status().holds_model())
    }

    /// The catalog id of the cleanup model that is chosen for this computer.
    pub(super) fn cleanup_model_id(&self) -> Option<String> {
        let stored = self
            .storage
            .settings
            .get("cleanup.llm.modelId")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        hushpen_core::catalog::embedded()
            .chosen_llm(&stored)
            .map(|entry| entry.id.clone())
    }

    pub(super) fn facts(&self, ran: &Ran, cx: &App) -> Facts {
        let engine = self
            .engine
            .live_client
            .as_ref()
            .filter(|_| !ran.remote_speech)
            .map(|client| client.status());
        let load_ms = engine
            .as_ref()
            .and_then(|status| status.last_load)
            .filter(|(at, _)| ran.since.is_some_and(|since| *at >= since))
            .map(|(_, ms)| ms);
        // A step without a time did not run.
        let cleanup_on = ran.cleanup.compute_ms.map(|_| {
            if self.ai_uses_endpoint() {
                Place::Server
            } else if ran.cleanup.network_ms.is_some() {
                Place::Device
            } else {
                Place::Here
            }
        });
        Facts {
            app_version: Some(hushpen_core::BUILD_VERSION.to_owned()),
            speech_on: Some(if ran.remote_speech {
                Place::Device
            } else {
                Place::Here
            }),
            cleanup_model: (cleanup_on == Some(Place::Here))
                .then(|| self.cleanup_model_id())
                .flatten(),
            cleanup_on,
            gpu: engine
                .as_ref()
                .filter(|status| status.model.is_some())
                .map(|status| status.gpu),
            in_memory: ran.in_memory.filter(|_| !ran.remote_speech),
            load_ms,
            microphone: self.mic.read(cx).connection().map(kind_of),
            read: None,
        }
    }
}

fn kind_of(connection: Connection) -> MicKind {
    match connection {
        Connection::BuiltIn => MicKind::BuiltIn,
        Connection::Usb => MicKind::Usb,
        Connection::Bluetooth => MicKind::Bluetooth,
        Connection::Other => MicKind::Other,
    }
}
