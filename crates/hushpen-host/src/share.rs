//! Device sharing (D-66): an opt-in OpenAI-compatible HTTPS API beside the Noise port, for
//! people the owner gives a key. `config/share.json` (0600) holds the switch, the networks,
//! and each person's name with the SHA-256 of their key. The key itself is shown once.
//! Shared requests run on the same workers and always give way to the owner's jobs.

mod http;
#[cfg(test)]
mod tests;
mod tls;

use crate::{Shared, Workers, lock, models};
use hushpen_core::remote::manage::{ModelsReply, Networks, Part, ShareStatus};
use hushpen_engine::{ImportSpec, JobOutcome, LlmOutcome, LlmWork};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The HTTPS port, next to the Noise port 47321.
pub const PORT: u16 = 47322;
const MAX_PEOPLE: usize = 32;
const MAX_NAME: usize = 40;
/// How long a shared request waits behind the owner's jobs before it gets 503.
const SHARED_WAIT: Duration = Duration::from_secs(120);
/// How often the listeners follow the file and the network addresses.
const TICK: Duration = Duration::from_secs(2);

static SAVING: Mutex<()> = Mutex::new(());
static LISTENER: OnceLock<std::thread::Thread> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Config {
    #[serde(default)]
    pub on: bool,
    #[serde(default = "first_networks")]
    pub networks: Networks,
    #[serde(default)]
    pub keys: Vec<Key>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Key {
    pub name: String,
    pub sha256: String,
}

fn first_networks() -> Networks {
    Networks {
        home: true,
        tailscale: true,
        all: false,
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            on: false,
            networks: first_networks(),
            keys: Vec::new(),
        }
    }
}

fn path(data: &Path) -> PathBuf {
    data.join("config/share.json")
}

/// No file, or a damaged one, means sharing is off.
pub(crate) fn load(data: &Path) -> Config {
    std::fs::read(path(data))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save(data: &Path, config: &Config) -> io::Result<()> {
    let text = serde_json::to_vec_pretty(config).map_err(io::Error::other)?;
    std::fs::create_dir_all(data.join("config"))?;
    hushpen_store::atomic::write_private(&path(data), &text, 0o600).map_err(io::Error::other)
}

pub(crate) enum Change {
    None,
    Set { on: bool, networks: Networks },
    Add(String),
    Revoke(String),
}

/// The models session's share requests: apply the change, then answer with the status.
pub(crate) fn answer(data: &Path, change: Change) -> io::Result<ModelsReply> {
    let _one = lock(&SAVING);
    let mut config = load(data);
    let mut new_key = None;
    let changed = !matches!(change, Change::None);
    let revoking = matches!(change, Change::Revoke(_));
    match change {
        Change::None => {}
        Change::Set { on, networks } => {
            config.on = on;
            config.networks = networks;
        }
        Change::Add(name) => {
            let name = valid_name(&name, &config)?;
            let key = new_key_text()?;
            config.keys.push(Key {
                sha256: digest(&key),
                name,
            });
            new_key = Some(key);
        }
        Change::Revoke(name) => config.keys.retain(|key| key.name != name),
    }
    // Do not commit a one-time key if we cannot return its address. Revoking
    // access must still work when the TLS identity is unreadable.
    let urls = if config.on {
        match shown(config.networks, &interfaces())
            .into_iter()
            .map(|ip| tls::address(data, ip))
            .collect::<io::Result<Vec<_>>>()
        {
            Ok(urls) => urls,
            Err(_) if revoking => Vec::new(),
            Err(err) => return Err(err),
        }
    } else {
        Vec::new()
    };
    if changed {
        save(data, &config)?;
        if let Some(thread) = LISTENER.get() {
            thread.unpark();
        }
        log::info!(
            "SHARE_CHANGED on={} people={}",
            config.on,
            config.keys.len()
        );
    }
    Ok(ModelsReply::Share {
        share: ShareStatus {
            on: config.on,
            networks: config.networks,
            urls,
            people: config.keys.into_iter().map(|key| key.name).collect(),
            new_key,
        },
    })
}

fn valid_name(name: &str, config: &Config) -> io::Result<String> {
    let name = name.trim();
    let refuse = |text: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, text.to_owned()));
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return refuse("Type a name of 1 to 40 letters.");
    }
    if config
        .keys
        .iter()
        .any(|key| key.name.eq_ignore_ascii_case(name))
    {
        return refuse("Someone already has a key with that name.");
    }
    if config.keys.len() >= MAX_PEOPLE {
        return refuse("This server already has 32 keys. Revoke one first.");
    }
    Ok(name.to_owned())
}

fn new_key_text() -> io::Result<String> {
    let mut bytes = [0_u8; 24];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(format!("hp-{}", hex(&bytes)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn digest(key: &str) -> String {
    hex(&Sha256::digest(key.as_bytes()))
}

/// The name of the person whose key is in `Authorization: Bearer <key>`.
pub(crate) fn person<'a>(config: &'a Config, header: Option<&str>) -> Option<&'a str> {
    let (scheme, key) = header?.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let digest = digest(key.trim());
    config
        .keys
        .iter()
        .find(|key| same(key.sha256.as_bytes(), digest.as_bytes()))
        .map(|key| key.name.as_str())
}

/// Compares in the same time whatever the bytes are.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |all, (x, y)| all | (x ^ y)) == 0
}

/// Tailscale gives each machine an address in 100.64.0.0/10.
fn tailscale(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    first == 100 && (64..128).contains(&second)
}

/// Docker, VM, and container bridges have private addresses but are no home network.
fn virtual_link(name: &str) -> bool {
    [
        "docker", "br-", "veth", "virbr", "lxc", "cni", "flannel", "podman", "vmnet", "vboxnet",
        "bridge",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

/// The addresses to listen on: only the IPv4 addresses of the ticked networks. All networks
/// is the one case that binds 0.0.0.0, and [`allowed_peer`] still refuses public callers.
pub(crate) fn binds(networks: Networks, interfaces: &[(String, IpAddr)]) -> Vec<IpAddr> {
    if networks.all {
        return vec![IpAddr::V4(Ipv4Addr::UNSPECIFIED)];
    }
    interfaces
        .iter()
        .filter_map(|(name, ip)| match ip {
            IpAddr::V4(ip) => Some((name, *ip)),
            IpAddr::V6(_) => None,
        })
        .filter(|(name, ip)| {
            (networks.tailscale && tailscale(*ip))
                || (networks.home && ip.is_private() && !virtual_link(name))
        })
        .map(|(_, ip)| IpAddr::V4(ip))
        .collect()
}

/// The addresses the sheet hands out. With All networks, the home and Tailscale ones.
fn shown(networks: Networks, interfaces: &[(String, IpAddr)]) -> Vec<IpAddr> {
    let networks = if networks.all {
        first_networks()
    } else {
        networks
    };
    binds(networks, interfaces)
}

/// Loopback, private, link-local, and Tailscale callers; never a public address.
pub(crate) fn allowed_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || tailscale(ip)
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => allowed_peer(IpAddr::V4(ip)),
            None => {
                let first = ip.segments()[0];
                ip.is_loopback() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80
            }
        },
    }
}

fn interfaces() -> Vec<(String, IpAddr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|interface| !interface.is_loopback())
        .map(|interface| (interface.name.clone(), interface.ip()))
        .collect()
}

/// Follows `config/share.json` and the network addresses every 2 seconds, with one listener
/// on each address sharing allows. With sharing off nothing listens.
pub fn start(workers: Arc<Workers>, data: PathBuf) {
    let spawned = std::thread::Builder::new()
        .name("hushpen-share".into())
        .spawn(move || {
            let _ = LISTENER.set(std::thread::current());
            let limits = Arc::new(http::Limits::default());
            let mut open: HashMap<SocketAddr, http::Listener> = HashMap::new();
            let mut failed = HashSet::new();
            loop {
                let config = load(&data);
                let want: HashSet<SocketAddr> = if config.on {
                    binds(config.networks, &interfaces())
                        .into_iter()
                        .map(|ip| SocketAddr::new(ip, PORT))
                        .collect()
                } else {
                    HashSet::new()
                };
                open.retain(|address, listener| {
                    let keep = want.contains(address) && !listener.finished();
                    if !keep {
                        log::info!("SHARE_STOPPED {address}");
                    }
                    keep
                });
                failed.retain(|address| want.contains(address));
                for address in want {
                    if open.contains_key(&address) {
                        continue;
                    }
                    match http::accept(
                        address,
                        Arc::clone(&workers),
                        data.clone(),
                        Arc::clone(&limits),
                    ) {
                        Ok(listener) => {
                            log::info!("SHARE_LISTENING {address}");
                            open.insert(address, listener);
                            failed.remove(&address);
                        }
                        Err(problem) => {
                            if failed.insert(address) {
                                log::warn!("SHARE_BIND_FAILED {address} {problem}");
                            }
                        }
                    }
                }
                std::thread::park_timeout(TICK);
            }
        });
    if let Err(problem) = spawned {
        log::warn!("SHARE_START_FAILED {problem}");
    }
}

/// An HTTP status and the words the caller sees.
pub(crate) type Refusal = (u16, String);

fn busy() -> Refusal {
    (
        503,
        "The server is busy with its owner's work. Try again in a moment.".into(),
    )
}

/// Gives the worker back when the request ends, however it ends.
struct Hold<'a>(&'a Workers, Part);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.0.release_shared(self.1);
    }
}

/// Loads the server's saved model for `part` when nothing is in memory.
fn ensure_loaded(workers: &Workers, data: &Path, part: Part) -> Result<(), Refusal> {
    let loaded = match part {
        Part::Speech => workers.speech.status().model.is_some(),
        Part::Cleanup => workers.cleanup.status().model.is_some(),
    };
    if loaded {
        return Ok(());
    }
    let saved = models::saved(data);
    let file = match part {
        Part::Speech => saved.speech,
        Part::Cleanup => saved.cleanup,
    }
    .ok_or((
        503,
        "The server has no model picked for this yet.".to_owned(),
    ))?;
    let path = models::checked_path(data, part, &file, false)
        .map_err(|problem| (503, problem.to_string()))?;
    workers.set_shared(part, Shared::Loading);
    models::load_claimed(workers, data, part, path).map_err(|problem| (503, problem.to_string()))
}

/// One audio file through the server's speech model, as Transcribe a file does it.
pub(crate) fn speech(
    workers: &Arc<Workers>,
    data: &Path,
    audio: &[u8],
    extension: &str,
    language: Option<String>,
    prompt: Option<String>,
) -> Result<String, Refusal> {
    if !workers.claim_shared(Part::Speech, SHARED_WAIT) {
        return Err(busy());
    }
    let _hold = Hold(workers, Part::Speech);
    let _activity = workers.job_started();
    ensure_loaded(workers, data, Part::Speech)?;
    let cache = data.join("cache/remote");
    let file = std::fs::create_dir_all(&cache)
        .and_then(|()| {
            tempfile::Builder::new()
                .suffix(&format!(".{extension}"))
                .tempfile_in(&cache)
        })
        .and_then(|mut file| file.write_all(audio).map(|()| file))
        .map_err(|problem| (500, problem.to_string()))?;
    if workers.owner_waits(Part::Speech) {
        return Err(busy());
    }
    let handle = workers.speech.import(
        ImportSpec {
            path: file.path().into(),
            language,
            prompt,
            translate: false,
        },
        None,
    );
    workers.set_shared(Part::Speech, Shared::Job(handle.id()));
    match handle
        .wait_timeout(Duration::from_secs(300))
        .unwrap_or_else(|| {
            handle.cancel();
            JobOutcome::Cancelled
        }) {
        JobOutcome::Done(done) => Ok(done.text.trim().to_owned()),
        JobOutcome::Cancelled => Err(busy()),
        JobOutcome::Failed(failure) => Err((500, failure.detail)),
    }
}

/// One chat turn through the server's cleanup model.
pub(crate) fn chat(
    workers: &Arc<Workers>,
    data: &Path,
    system: String,
    user: String,
    max_tokens: u32,
) -> Result<String, Refusal> {
    if !workers.claim_shared(Part::Cleanup, SHARED_WAIT) {
        return Err(busy());
    }
    let _hold = Hold(workers, Part::Cleanup);
    let _activity = workers.job_started();
    ensure_loaded(workers, data, Part::Cleanup)?;
    if workers.owner_waits(Part::Cleanup) {
        return Err(busy());
    }
    let handle = workers.cleanup.run(LlmWork::Cleanup {
        system,
        user,
        max_tokens,
    });
    workers.set_shared(Part::Cleanup, Shared::Job(handle.id()));
    match handle
        .wait_timeout(Duration::from_secs(120))
        .unwrap_or_else(|| {
            handle.cancel();
            LlmOutcome::Cancelled
        }) {
        LlmOutcome::Done(done) => Ok(done.text),
        LlmOutcome::Cancelled => Err(busy()),
        LlmOutcome::Failed(failure) => Err((500, failure.detail)),
    }
}

/// The model files the server runs, for `GET /v1/models`.
pub(crate) fn model_ids(data: &Path) -> Vec<String> {
    let saved = models::saved(data);
    saved.speech.into_iter().chain(saved.cleanup).collect()
}
