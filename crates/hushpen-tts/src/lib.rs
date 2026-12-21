//! The local voice worker. The `hushpen-tts` binary loads the sherpa-onnx library for Kokoro
//! at run time; the app never does. It talks to the app over the pipe protocol in
//! `hushpen-core`.

pub mod backend;
#[cfg(feature = "mobile-voices")]
pub mod chatterbox;
pub mod clean;
pub mod entry;
pub mod g2p;
pub mod kokoro;
pub mod mix;
mod model_file;
#[cfg(feature = "mobile-voices")]
mod numbers;
pub mod onnx;
pub mod runtime;
pub mod server;
// The C API of sherpa-onnx, loaded with dlopen (see the module comment).
#[allow(unsafe_code)]
mod sherpa;
