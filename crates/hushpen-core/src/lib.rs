//! Pure Hushpen logic. No IO, no native libraries.

pub mod audio_http;
pub mod cancel;
pub mod catalog;
pub mod cleanup;
pub mod dictation;
pub mod dictionary;
pub mod endpoint;
pub mod error;
pub mod export;
pub mod flow_bar;
pub mod idle;
pub mod insert;
pub mod kokoro;
pub mod language;
pub mod learn;
pub mod links;
pub mod llm_prompt;
pub mod llm_protocol;
pub mod meeting;
pub mod memory;
pub mod mic_session;
pub mod models;
pub mod neutts;
pub mod notes;
pub mod onboarding;
pub mod online;
pub mod os;
pub mod pace;
pub mod paths;
pub mod permission;
pub mod phonon;
pub mod protocol;
pub mod remote;
pub mod shortcut;
pub mod speakers;
pub mod sync;
pub mod threads;
pub mod transcript;
pub mod tts_protocol;
pub mod update;
pub mod usage;

/// Product version, shared by the app, the children, and the packagers.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Version shown to users and printed by `--version`. Debug builds add `-dev`;
/// release candidates set `HUSHPEN_BUILD_VERSION` at compile time.
pub const BUILD_VERSION: &str = match option_env!("HUSHPEN_BUILD_VERSION") {
    Some(version) => version,
    None if cfg!(debug_assertions) => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
    None => VERSION,
};

#[cfg(test)]
mod tests {
    use super::{BUILD_VERSION, VERSION};

    #[test]
    fn version_is_the_release_version() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn debug_builds_print_the_dev_version() {
        if option_env!("HUSHPEN_BUILD_VERSION").is_none() {
            let expected = if cfg!(debug_assertions) {
                concat!(env!("CARGO_PKG_VERSION"), "-dev")
            } else {
                VERSION
            };
            assert_eq!(BUILD_VERSION, expected);
        }
    }
}
