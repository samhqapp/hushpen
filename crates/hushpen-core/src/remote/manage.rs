//! The `models` session (D-59): a paired app lists, downloads, deletes, loads, and unloads the
//! models of a server, and turns Load before you speak on or off. One JSON frame each way.
//! `file` is always a bare catalog file name, never a path.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Speech,
    Cleanup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModelsRequest {
    /// Answered with `Files`.
    List,
    /// Answered with `Done` or `Failed` once the file is fetched and verified.
    Download {
        part: Part,
        file: String,
    },
    /// Refuses the file in memory. Answered with `Done` or `Failed`.
    Delete {
        part: Part,
        file: String,
    },
    /// Waits for the load (120 s). Answered with `Status` or `Failed`.
    Load {
        part: Part,
        file: String,
        force: bool,
    },
    /// Answered with `Status`.
    Unload {
        part: Part,
    },
    /// Stops a load that runs for the part; the part keeps the model it had. Answered with
    /// `Status`.
    Cancel {
        part: Part,
    },
    /// Load before you speak. `speech` is the model the app wants the host to run; a host that
    /// has the file saves it, and loads it when `on`. Answered with `Status`.
    Keep {
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        speech: Option<String>,
    },
    Status,
    /// Device sharing (D-60). Each is answered with `Share` or `Failed`.
    Share,
    ShareSet {
        on: bool,
        networks: Networks,
    },
    /// A new key for `name`; the reply carries it once in `new_key`.
    ShareAdd {
        name: String,
    },
    ShareRevoke {
        name: String,
    },
}

/// The networks a shared server answers on. `all` binds every address, but a public peer is
/// still refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Networks {
    pub home: bool,
    pub tailscale: bool,
    pub all: bool,
}

/// What the Share sheet shows: the switch, the networks, the addresses to give out, and the
/// names of the people with a key. Keys themselves never leave the host after `new_key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareStatus {
    pub on: bool,
    pub networks: Networks,
    pub urls: Vec<String>,
    pub people: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_key: Option<String>,
}

/// A verified catalog file on the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostFile {
    pub part: Part,
    pub file: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryState {
    Loaded,
    Loading,
    NotLoaded,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InMemory {
    /// The model the host runs for this part.
    pub file: Option<String>,
    pub state: MemoryState,
    /// Bytes the worker holds in RAM.
    pub bytes: u64,
    /// Bytes the model needs once loaded.
    pub need: u64,
    /// Why it is not loaded or failed, in plain words.
    pub detail: Option<String>,
    /// Where the loaded model runs, such as "GPU (Vulkan, RX 570) and CPU". Older hosts omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStatus {
    pub speech: InMemory,
    pub cleanup: InMemory,
    pub keep: bool,
    /// System RAM in bytes.
    pub total: u64,
    /// Memory free for a new load in bytes.
    pub available: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModelsReply {
    Files { files: Vec<HostFile> },
    Status { status: HostStatus },
    Done,
    Failed { detail: String },
    Share { share: ShareStatus },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_replies_round_trip_as_tagged_json() {
        let request = ModelsRequest::Load {
            part: Part::Speech,
            file: "ggml-base.bin".into(),
            force: true,
        };
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(
            text,
            r#"{"type":"load","part":"speech","file":"ggml-base.bin","force":true}"#
        );
        assert_eq!(
            serde_json::from_str::<ModelsRequest>(&text).unwrap(),
            request
        );
        // An older app sends Keep with no model, and an older host ignores the model.
        let old: ModelsRequest = serde_json::from_str(r#"{"type":"keep","on":true}"#).unwrap();
        assert_eq!(
            old,
            ModelsRequest::Keep {
                on: true,
                speech: None
            }
        );
        let memory = InMemory {
            file: None,
            state: MemoryState::NotLoaded,
            bytes: 0,
            need: 0,
            detail: None,
            runs_on: None,
        };
        let reply = ModelsReply::Status {
            status: HostStatus {
                speech: memory.clone(),
                cleanup: memory,
                keep: false,
                total: 1,
                available: 1,
            },
        };
        let text = serde_json::to_string(&reply).unwrap();
        assert!(text.contains(r#""state":"not_loaded""#));
        assert_eq!(serde_json::from_str::<ModelsReply>(&text).unwrap(), reply);
    }
}
