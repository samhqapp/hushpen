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
    /// Where the host's models run and with how many CPU threads (`None` is Auto). The host
    /// saves it, starts its workers again on that device, and reloads the models it held.
    /// Answered with `Status` once the reloads finish, or `Failed`.
    Options {
        run_on: RunOn,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        threads: Option<usize>,
    },
    /// Device sharing (D-60). Each is answered with `Share` or `Failed`.
    Share,
    ShareSet {
        on: bool,
        #[serde(serialize_with = "serialize_share_networks")]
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

/// The networks a shared server answers on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Networks {
    pub home: bool,
    pub tailscale: bool,
}

impl Networks {
    pub fn any(self) -> bool {
        self.home || self.tailscale
    }
}

#[derive(Serialize, Deserialize)]
struct WireNetworks {
    #[serde(flatten)]
    networks: Networks,
    #[serde(default)]
    all: bool,
}

fn serialize_share_networks<S: serde::Serializer>(
    networks: &Networks,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    // Older peers require this field. Never ask a host to bind all addresses.
    WireNetworks {
        networks: *networks,
        all: false,
    }
    .serialize(serializer)
}

/// What the Share sheet shows: the switch, the networks, the addresses to give out, and the
/// names of the people with a key. Keys themselves never leave the host after `new_key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "WireShareStatus")]
pub struct ShareStatus {
    pub on: bool,
    #[serde(serialize_with = "serialize_share_networks")]
    pub networks: Networks,
    /// An older host reports a wildcard listener. Turn it off before offering links or keys.
    #[serde(skip)]
    pub legacy_all: bool,
    pub urls: Vec<String>,
    pub people: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_key: Option<String>,
}

#[derive(Deserialize)]
struct WireShareStatus {
    on: bool,
    networks: WireNetworks,
    urls: Vec<String>,
    people: Vec<String>,
    new_key: Option<String>,
}

impl From<WireShareStatus> for ShareStatus {
    fn from(status: WireShareStatus) -> Self {
        Self {
            on: status.on,
            networks: status.networks.networks,
            legacy_all: status.networks.all,
            urls: status.urls,
            people: status.people,
            new_key: status.new_key,
        }
    }
}

/// The device a host runs its speech and cleanup models on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunOn {
    /// The fastest device the host measured (D-65).
    #[default]
    Auto,
    /// One GPU, by its index in [`HostStatus::gpus`].
    Gpu {
        index: usize,
    },
    Cpu,
}

/// A GPU the host can run models on, such as "AMD Radeon RX 570 Series".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostGpu {
    pub index: usize,
    pub name: String,
    /// Built into the processor and sharing its memory, not a card of its own.
    pub integrated: bool,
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
    /// The GPUs the host can pick from; empty on a host without a GPU build or an older one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpus: Vec<HostGpu>,
    #[serde(default)]
    pub run_on: RunOn,
    /// CPU threads per model; `None` is Auto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threads: Option<usize>,
    /// CPU cores; 0 from an older host.
    #[serde(default)]
    pub cores: usize,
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
    fn share_wire_detects_legacy_wildcard_and_only_sends_safe_selections() {
        let legacy = r#"{"type":"share","share":{"on":true,"networks":{"home":false,"tailscale":true,"all":true},"urls":[],"people":[]}}"#;
        let ModelsReply::Share { share } = serde_json::from_str(legacy).unwrap() else {
            panic!("a share reply");
        };
        assert!(share.legacy_all);
        assert_eq!(
            share.networks,
            Networks {
                home: false,
                tailscale: true
            }
        );

        let request = ModelsRequest::ShareSet {
            on: false,
            networks: share.networks,
        };
        let request_json = serde_json::to_value(&request).unwrap();
        assert_eq!(request_json["networks"]["all"], false);
        assert_eq!(
            serde_json::from_value::<ModelsRequest>(request_json).unwrap(),
            request
        );

        let reply_json = serde_json::to_value(ModelsReply::Share { share }).unwrap();
        assert_eq!(reply_json["share"]["networks"]["all"], false);
        let ModelsReply::Share { share } = serde_json::from_value(reply_json).unwrap() else {
            panic!("a share reply");
        };
        assert!(!share.legacy_all);
    }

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
                gpus: vec![HostGpu {
                    index: 1,
                    name: "AMD Radeon Vega 8 Graphics".into(),
                    integrated: true,
                }],
                run_on: RunOn::Gpu { index: 1 },
                threads: Some(4),
                cores: 8,
            },
        };
        let text = serde_json::to_string(&reply).unwrap();
        assert!(text.contains(r#""state":"not_loaded""#));
        assert_eq!(serde_json::from_str::<ModelsReply>(&text).unwrap(), reply);
        assert!(
            text.contains(r#""run_on":{"kind":"gpu","index":1}"#),
            "{text}"
        );
        // An older host sends no GPU list, choice, or cores.
        let old = text
            .replace(r#","gpus":[{"index":1,"name":"AMD Radeon Vega 8 Graphics","integrated":true}],"run_on":{"kind":"gpu","index":1},"threads":4,"cores":8"#, "");
        let ModelsReply::Status { status } = serde_json::from_str(&old).unwrap() else {
            panic!("a status");
        };
        assert_eq!(
            (
                status.gpus.len(),
                status.run_on,
                status.threads,
                status.cores
            ),
            (0, RunOn::Auto, None, 0)
        );
        let options: ModelsRequest =
            serde_json::from_str(r#"{"type":"options","run_on":{"kind":"cpu"}}"#).unwrap();
        assert_eq!(
            options,
            ModelsRequest::Options {
                run_on: RunOn::Cpu,
                threads: None
            }
        );
    }
}
