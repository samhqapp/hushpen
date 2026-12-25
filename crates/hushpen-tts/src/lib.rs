//! The local voice worker. The `hushpen-tts` binary loads the sherpa-onnx library for Kokoro
//! and Neuphonic's library for NeuTTS at run time; the app never does. Phonon runs on a Rust crate that is built in. The worker
//! talks to the app over the pipe protocol in `hushpen-core`.

pub mod backend;
pub mod clean;
pub mod entry;
pub mod g2p;
pub mod kokoro;
pub mod mix;
mod model_file;
pub mod onnx;
mod phonon;
pub mod runtime;
pub mod server;
// The C API of sherpa-onnx, loaded with dlopen (see the module comment).
#[allow(unsafe_code)]
mod sherpa;
// The C API of NeuTTS, loaded the same way.
#[allow(unsafe_code)]
pub mod neutts;
// The C API of transcribe.cpp for the speakers of a meeting, loaded the same way.
#[allow(unsafe_code)]
pub mod diarize;
