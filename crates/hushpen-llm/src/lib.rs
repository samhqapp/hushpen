//! The local language model worker. The `hushpen-llm` binary links llama.cpp; the app never does
//! (it talks to this process over the pipe protocol in `hushpen-core`).

pub mod backend;
pub mod entry;
pub mod kirinki;
pub mod llama;
// Native model memory queries and madvise on the model's own mappings.
#[allow(unsafe_code)]
mod pageout;
pub mod server;
