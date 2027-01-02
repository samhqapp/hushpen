//! Hushpen desktop app.

#[cfg(all(feature = "test-automation", not(debug_assertions)))]
compile_error!(
    "the test hook is for debug builds only: build without the test-automation feature, \
     or without --release"
);

pub mod about;
pub mod actions;
pub use net::agents;
pub mod agents_page;
pub mod ai_cleanup;
pub mod app;
pub mod app_menu;
pub mod assets;
pub mod cli;
pub mod controller;
pub mod device_ssh;
pub mod devices;
pub mod dictation;
pub mod dictionary;
pub mod engine_host;
pub mod enhance;
pub mod files;
pub mod flow_bar;
#[cfg(test)]
mod focus_roles;
pub mod history;
pub mod home;
pub mod hook;
pub mod import;
pub mod instance;
pub mod llm_host;
pub mod main_window;
pub mod meetings;
pub mod mic;
pub mod models;
pub mod motion;
pub mod native;
#[cfg(test)]
mod native_window_calls;
pub mod net;
pub mod notes;
pub mod onboarding;
pub mod online_models;
pub mod read_aloud;
pub mod remote_jobs;
pub mod remote_models;
pub mod settings;
pub mod shell;
pub mod shortcuts;
pub mod storage;
pub mod sync;
pub mod theme;
#[cfg(test)]
mod token_use;
pub mod tray;
pub mod tts_host;
pub mod ui;
pub mod update_apply;
pub mod updater;
pub mod views;
pub mod voices;
pub mod window_chrome;
#[cfg(not(target_os = "macos"))]
pub mod window_controls;
pub mod window_size;
mod worker_bin;
