//! Data folder, settings, SQLite history, and logs.

pub mod agent_log;
pub mod atomic;
pub mod data_dir;
pub mod data_move;
pub mod db;
pub mod dictionary;
mod error;
pub mod history;
pub mod log_file;
pub mod meeting;
pub mod model_files;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub mod nano_cache;
#[cfg(feature = "downloads")]
pub mod net;
pub mod note;
pub mod parakeet_encoder;
pub mod retention;
pub mod secrets;
pub mod settings;
pub mod suggestion;
pub mod sync;
pub mod time;
pub mod voices;

pub use error::{Error, Result};
