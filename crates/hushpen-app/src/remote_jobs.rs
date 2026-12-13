//! Route jobs through paired, online and local workers in priority order.

use crate::controller::{CancelToken, Runner, monotonic_ms};
use crate::net::endpoint::{Config, Transport as EndpointTransport, UreqTransport, shared_address};
use crate::storage::Storage;
use hushpen_core::remote::{
    self, Choice, Fallback, Health, ModelKind, ONLINE, Probe, THIS_COMPUTER,
};
use hushpen_engine::{
    EngineClient, EngineLog, Failure, JobOutcome, Link, LoadSpec, RemoteSpec, Timing,
    TranscribeSpec,
};
use hushpen_remote::{Identity, PairOffer, RemoteStream, WorkerKind};
use hushpen_store::secrets::Secrets;
use hushpen_store::settings::{RemoteDevice, RemoteSettings, Transport};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(test)]
mod host_check;
mod live;
mod upload;
pub(crate) use live::{Capture, LiveJob};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Long enough for a host to download a missing model first. The host still bounds each step
/// (30 s with no bytes, 120 s to load) and pings fail a dead host within 5 s.
const LOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const JOB_TIMEOUT: Duration = Duration::from_secs(180);

/// Cancellation stops routing without recording a device failure.
/// The start of an online cleanup failure that a retry would only repeat: an HTTP 4xx other
/// than 408 and 429, such as a 400 for a model the account cannot use.
pub(crate) const REFUSED: &str = "refused the request: ";

fn retry_cleanup<T, E>(
    kind: ModelKind,
    token: &CancelToken,
    refused: impl Fn(&E) -> bool,
    mut job: impl FnMut() -> Result<T, E>,
) -> Result<Result<T, E>, String> {
    let mut result = job();
    if kind == ModelKind::Cleanup {
        for ms in [250, 750] {
            if token.is_cancelled() || result.as_ref().err().is_none_or(&refused) {
                break;
            }
            let (wake, wait) = std::sync::mpsc::channel();
            token.on_cancel(move || {
                let _ = wake.send(());
            });
            let _ = wait.recv_timeout(Duration::from_millis(ms));
            if token.is_cancelled() {
                break;
            }
            result = job();
        }
    }
    if token.is_cancelled() {
        return Err("The job was cancelled.".into());
    }
    Ok(result)
}

pub(crate) fn wait_load<T>(
    token: &CancelToken,
    abort: impl FnOnce() + Send + 'static,
    receive: impl FnOnce(Duration) -> Option<T>,
) -> Option<T> {
    token.on_cancel(abort);
    receive(LOAD_TIMEOUT)
}

/// A device added over SSH tries its direct address this long before the SSH tunnel.
const DIRECT_TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Router {
    pub resolver: hushpen_remote::Resolver,
    pub tunnels: crate::net::tunnel::Tunnels,
    health: Mutex<BTreeMap<String, Health>>,
    /// The route that last worked for each SSH device: true for the tunnel.
    tunneled: Mutex<BTreeMap<String, bool>>,
    /// Why the last job failed on a device that did connect, so a refusal while it backs off
    /// still names the real cause.
    failures: Mutex<BTreeMap<String, String>>,
    /// What each server last got from `remote_models::sync_hosts`.
    pub(crate) host_sync: Mutex<crate::remote_models::HostSync>,
    live_turns: Arc<live::Turns>,
}

/// The order to try: a device added over SSH starts with the route that last worked, or the one
/// it paired on, and falls back to the other. Other devices have only their address.
fn ways(transport: &Transport, last: Option<bool>) -> Vec<bool> {
    match transport {
        Transport::Ssh { tunnel, .. } => {
            let first = last.unwrap_or(*tunnel);
            vec![first, !first]
        }
        Transport::Lan | Transport::Tailscale => vec![false],
    }
}

impl Router {
    /// Opens an authenticated session to a paired device, directly or through its SSH tunnel.
    pub fn connect(&self, identity: &Identity, device: &RemoteDevice) -> io::Result<RemoteStream> {
        let last = self
            .tunneled
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&device.device.id)
            .copied();
        let ways = ways(&device.transport, last);
        let mut failure = None;
        for &tunnel in &ways {
            let address = if tunnel {
                let Transport::Ssh { host, .. } = &device.transport else {
                    continue;
                };
                let port = device
                    .address
                    .rsplit_once(':')
                    .and_then(|(_, port)| port.parse().ok())
                    .ok_or_else(|| io::Error::other("The saved address has no port."));
                match port.and_then(|port| self.tunnels.address(host, port)) {
                    Ok(address) => address,
                    Err(problem) => {
                        log::warn!(
                            "REMOTE_CONNECT_FAILED {} tunnel {problem}",
                            device.device.name
                        );
                        failure = Some(problem);
                        continue;
                    }
                }
            } else {
                device.address.clone()
            };
            let timeout = if ways.len() > 1 && !tunnel {
                DIRECT_TIMEOUT
            } else {
                CONNECT_TIMEOUT
            };
            match RemoteStream::connect(
                address,
                identity,
                device.static_public_key,
                None,
                timeout,
                &self.resolver,
            ) {
                Ok(session) => {
                    if ways.len() > 1 {
                        self.tunneled
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .insert(device.device.id.clone(), tunnel);
                    }
                    return Ok(session.stream);
                }
                Err(problem) => {
                    let route = if tunnel { "tunnel" } else { "direct" };
                    log::warn!(
                        "REMOTE_CONNECT_FAILED {} {route} {problem}",
                        device.device.name
                    );
                    failure = Some(problem);
                }
            }
        }
        Err(failure.unwrap_or_else(|| io::Error::other("The device has no route.")))
    }

    /// Remembers why a connected device failed its job, or forgets it (`None`).
    fn failed(&self, id: &str, reason: Option<String>) {
        let mut failures = self.failures.lock().unwrap_or_else(|p| p.into_inner());
        match reason {
            Some(reason) => failures.insert(id.to_owned(), reason),
            None => failures.remove(id),
        };
    }

    /// Sets the last probe readings, so a pixel scene shows pings without a network.
    #[cfg(feature = "pixel-tests")]
    pub fn seed_health(&self, health: BTreeMap<String, Health>) {
        *self.health.lock().unwrap_or_else(|p| p.into_inner()) = health;
    }

    pub fn snapshot(&self) -> BTreeMap<String, Health> {
        let mut health = self.health.lock().unwrap_or_else(|p| p.into_inner());
        for entry in health.values_mut() {
            entry.tick(monotonic_ms());
        }
        health.clone()
    }

    pub fn probe(
        &self,
        identity: &Identity,
        devices: &[RemoteDevice],
        cancelled: &std::sync::atomic::AtomicBool,
    ) {
        for device in devices {
            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                break;
            }
            let due = self
                .health
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&device.device.id)
                .is_none_or(|health| health.probe_due(monotonic_ms()));
            if !due {
                continue;
            }
            let start = Instant::now();
            let probe = match self.connect(identity, device) {
                Ok(stream) => {
                    drop(stream);
                    Probe::Ready {
                        latency_ms: u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX),
                    }
                }
                Err(_) => {
                    self.failed(&device.device.id, None);
                    Probe::Unreachable
                }
            };
            self.health
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .entry(device.device.id.clone())
                .or_default()
                .record(probe, monotonic_ms());
        }
    }
}

/// A job keeps the settings it started with, even if another session changes them.
pub struct Routing {
    endpoint_keys: BTreeMap<String, String>,
    speech_transport: Arc<dyn EndpointTransport>,
    router: Arc<Router>,
    pub settings: RemoteSettings,
    private_key: Option<[u8; 32]>,
    /// What a failed cleanup tries next. Speech always tries the next device.
    fallback: Fallback,
}

pub fn local_allowed_for(values: &Map<String, Value>, kind: ModelKind) -> bool {
    RemoteSettings::from_values(values).local_allowed_for(kind)
}

pub fn local_models_allowed(values: &Map<String, Value>) -> bool {
    RemoteSettings::from_values(values).local_models_allowed()
}

pub fn identity(secrets: &Secrets) -> io::Result<Identity> {
    if let Some(key) = secrets.noise_private_key() {
        return Identity::from_private(key);
    }
    let identity = Identity::generate()?;
    secrets
        .set_noise_private_key(&identity.private())
        .map_err(io::Error::other)?;
    Ok(identity)
}

impl Routing {
    pub fn from_storage(storage: &Storage) -> Self {
        let settings = storage.settings.remote();
        let private_key = if settings.enabled && !settings.devices.is_empty() {
            match identity(&storage.secrets) {
                Ok(identity) => Some(identity.private()),
                Err(error) => {
                    log::warn!("REMOTE_KEY_UNAVAILABLE {error}");
                    None
                }
            }
        } else {
            None
        };
        Self {
            router: Arc::clone(&storage.remote),
            endpoint_keys: settings
                .endpoints
                .iter()
                .filter_map(|endpoint| {
                    storage
                        .secrets
                        .endpoint_key_for(&endpoint.id, &endpoint.base_url)
                        .map(|key| (endpoint.id.clone(), key))
                })
                .collect(),
            speech_transport: Arc::new(UreqTransport),
            settings,
            private_key,
            fallback: Fallback::parse(
                storage
                    .settings
                    .get("cleanup.fallback")
                    .as_ref()
                    .and_then(Value::as_str),
            ),
        }
    }

    /// The place in line of a paired live run that starts now.
    pub(crate) fn live_turn(&self) -> live::Turn {
        self.router.live_turns.take()
    }

    fn connect(&self, device: &RemoteDevice) -> io::Result<RemoteStream> {
        let key = self
            .private_key
            .ok_or_else(|| io::Error::other("device key unavailable"))?;
        let identity = Identity::from_private(key)?;
        self.router.connect(&identity, device)
    }

    pub(crate) fn endpoint_config(&self, id: &str, kind: ModelKind) -> Result<Config, String> {
        let endpoint = self
            .settings
            .endpoints
            .iter()
            .find(|e| e.id == id && e.serves.contains(kind))
            .ok_or("is not configured for this role.")?;
        let model = match kind {
            ModelKind::Speech => &endpoint.speech_model,
            ModelKind::Cleanup => &endpoint.cleanup_model,
        };
        let key = self.endpoint_keys.get(id).cloned();
        if key.is_none()
            && (endpoint.provider != hushpen_core::online::EndpointProvider::Custom
                || shared_address(&endpoint.base_url))
        {
            return Err("needs an API key.".into());
        }
        Ok(Config {
            url: endpoint.base_url.clone(),
            model: model.clone().ok_or("needs a model.")?,
            key,
            timeout: JOB_TIMEOUT,
        })
    }

    /// A failed attempt backs off that device and asks core for the next route. A remote job
    /// answers `Err` with what went wrong on a device that did connect, such as "could not load
    /// the speech model: ...", and the refusal names that device and reason.
    pub fn run<T>(
        &self,
        kind: ModelKind,
        token: &CancelToken,
        remote_job: impl FnMut(&RemoteDevice, RemoteStream) -> Result<T, String>,
        local_job: impl FnOnce() -> T,
        notice: impl FnMut(String),
    ) -> Result<T, String> {
        self.run_with_online(
            kind,
            token,
            remote_job,
            None::<fn() -> Result<T, String>>,
            local_job,
            notice,
        )
    }

    /// Compatibility for callers with only the original online cleanup job.
    pub fn run_with_online<T>(
        &self,
        kind: ModelKind,
        token: &CancelToken,
        remote_job: impl FnMut(&RemoteDevice, RemoteStream) -> Result<T, String>,
        mut online_job: Option<impl FnMut() -> Result<T, String>>,
        local_job: impl FnOnce() -> T,
        notice: impl FnMut(String),
    ) -> Result<T, String> {
        self.run_with_endpoints(
            kind,
            token,
            remote_job,
            |id| {
                let job = online_job
                    .as_mut()
                    .filter(|_| id == ONLINE)
                    .ok_or("is not set up.")?;
                job()
            },
            local_job,
            notice,
        )
    }

    /// HTTP endpoints and legacy online cleanup are tried directly, without a Noise probe.
    pub(crate) fn run_with_endpoints<T>(
        &self,
        kind: ModelKind,
        token: &CancelToken,
        mut remote_job: impl FnMut(&RemoteDevice, RemoteStream) -> Result<T, String>,
        mut online_job: impl FnMut(&str) -> Result<T, String>,
        local_job: impl FnOnce() -> T,
        mut notice: impl FnMut(String),
    ) -> Result<T, String> {
        let mut configured = self.settings.route(kind);
        let fallback = match kind {
            ModelKind::Speech => Fallback::Next,
            ModelKind::Cleanup
                if self.fallback == Fallback::ThisComputer
                    && !self.settings.local_models_allowed() =>
            {
                Fallback::Next
            }
            ModelKind::Cleanup => self.fallback,
        };
        // An explicit fallback can run after a remote failure without joining the saved route.
        if fallback == Fallback::ThisComputer && !configured.ids().is_empty() {
            configured.insert_at(THIS_COMPUTER.into(), configured.ids().len());
        }
        // After a failed try, the fallback rule may rule out the rest of the route.
        let give_up = |attempted: &mut BTreeSet<String>| -> bool {
            let left: Vec<String> = configured
                .ids()
                .iter()
                .filter(|id| !attempted.contains(*id))
                .cloned()
                .collect();
            match fallback.after_failure(&left) {
                Some(keep) => {
                    attempted.extend(left.into_iter().filter(|id| !keep.contains(id)));
                    false
                }
                None => true,
            }
        };
        let health = &self.router.health;
        let mut attempted = BTreeSet::new();
        let mut failed_name = None;
        loop {
            if token.is_cancelled() {
                return Err("The job was cancelled.".into());
            }
            let now = monotonic_ms();
            let route = configured.remaining(&attempted);
            let choice = {
                let mut health = health.lock().unwrap_or_else(|p| p.into_inner());
                for state in health.values_mut() {
                    state.tick(now);
                }
                remote::next_probe(&route, &health, now).map_or_else(
                    || remote::pick(&route, &health, now),
                    |id| Choice::Device(id.to_owned()),
                )
            };
            match choice {
                Choice::Refuse(reason) => {
                    let failures = self
                        .router
                        .failures
                        .lock()
                        .unwrap_or_else(|p| p.into_inner());
                    let failure = configured.ids().iter().find_map(|id| failures.get(id));
                    return Err(failure.map_or_else(|| reason.message().to_owned(), Clone::clone));
                }
                Choice::Device(id) if id == THIS_COMPUTER => {
                    let name = failed_name.or_else(|| {
                        configured
                            .ids()
                            .iter()
                            .take_while(|id| *id != THIS_COMPUTER)
                            .find_map(|id| {
                                self.settings
                                    .devices
                                    .iter()
                                    .find(|device| device.device.id == *id)
                                    .map(|device| device.device.name.clone())
                            })
                    });
                    if let Some(name) = name {
                        notice(remote::fallback_notice(&name));
                    }
                    return Ok(local_job());
                }
                Choice::Device(id)
                    if id == ONLINE || self.settings.endpoints.iter().any(|e| e.id == id) =>
                {
                    if !attempted.insert(id.clone()) {
                        return Err("No device finished the job.".into());
                    }
                    let name = self
                        .settings
                        .endpoints
                        .iter()
                        .find(|e| e.id == id)
                        .map_or("Online cleanup", |e| e.name.as_str());
                    let result = retry_cleanup(
                        kind,
                        token,
                        |detail: &String| detail.starts_with(REFUSED),
                        || online_job(&id),
                    )?;
                    match result {
                        Ok(done) => {
                            self.router.failed(&id, None);
                            return Ok(done);
                        }
                        Err(detail) => {
                            log::warn!("REMOTE_JOB_FAILED online {detail}");
                            let reason = format!("{name} {detail}");
                            self.router.failed(&id, Some(reason.clone()));
                            failed_name = Some(name.to_owned());
                            if give_up(&mut attempted) {
                                return Err(reason);
                            }
                        }
                    }
                }
                Choice::Device(id) => {
                    let Some(device) = self
                        .settings
                        .devices
                        .iter()
                        .find(|device| device.device.id == id)
                    else {
                        return Err("A route names an unknown device.".into());
                    };
                    if !attempted.insert(id.clone()) {
                        return Err("No device finished the job.".into());
                    }
                    let name = &device.device.name;
                    let result = retry_cleanup(
                        kind,
                        token,
                        |_| false,
                        || {
                            let start = Instant::now();
                            let stream = self.connect(device).map_err(|_| None)?;
                            let probe = Probe::Ready {
                                latency_ms: u32::try_from(start.elapsed().as_millis())
                                    .unwrap_or(u32::MAX),
                            };
                            health
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .entry(id.clone())
                                .or_default()
                                .record(probe, monotonic_ms());
                            remote_job(device, stream).map_err(Some)
                        },
                    )?;
                    match result {
                        Ok(done) => {
                            self.router.failed(&id, None);
                            return Ok(done);
                        }
                        Err(Some(detail)) => {
                            log::warn!("REMOTE_JOB_FAILED {name} {detail}");
                            self.router.failed(&id, Some(format!("{name} {detail}")));
                        }
                        Err(None) => self.router.failed(&id, None),
                    }
                    failed_name = Some(device.device.name.clone());
                    health
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .entry(id.clone())
                        .or_default()
                        .record(Probe::Unreachable, monotonic_ms());
                    if give_up(&mut attempted) {
                        let failures = self
                            .router
                            .failures
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        return Err(failures
                            .get(&id)
                            .cloned()
                            .unwrap_or_else(|| format!("{name} did not answer.")));
                    }
                }
            }
        }
    }

    pub(crate) fn speech(
        &self,
        load: LoadSpec,
        spec: TranscribeSpec,
        token: Arc<CancelToken>,
        local: Runner,
        live: Option<&Capture>,
        notice: impl FnMut(String),
    ) -> JobOutcome {
        let outcome = self.run_with_endpoints(
            ModelKind::Speech,
            &token,
            |device, stream| {
                let control = stream.control();
                let client = EngineClient::start_link(
                    Link::Remote(
                        RemoteSpec::new(stream, WorkerKind::Speech)
                            .with_unload_rule(device.unload_rule),
                    ),
                    Timing::default(),
                    EngineLog::discard(),
                );
                let loading = client.load_model(device_load(&load, device));
                let cancel = client.clone();
                let loaded = wait_load(
                    &token,
                    move || {
                        cancel.abort_load();
                        let _ = control.shutdown();
                    },
                    |wait| loading.wait_timeout(wait),
                );
                let outcome = match loaded {
                    Some(Ok(_)) if !token.is_cancelled() => {
                        let sent = Instant::now();
                        let result = match live {
                            Some(capture) => {
                                capture.decode(&client, &spec, &token, client.status().remote_live)
                            }
                            None => live::batch(&client, &spec, &token),
                        };
                        if matches!(result, Some(JobOutcome::Done(_))) {
                            token.remote_speech_done(sent);
                        }
                        match result {
                            Some(JobOutcome::Failed(failure))
                                if failure.code == hushpen_core::error::ENGINE_NO_SPEECH =>
                            {
                                Ok(JobOutcome::Failed(failure))
                            }
                            Some(JobOutcome::Failed(failure)) => {
                                Err(format!("could not transcribe: {}", failure.detail))
                            }
                            None => Err("stopped answering during the job.".into()),
                            Some(done) => Ok(done),
                        }
                    }
                    Some(Err(failure)) => Err(load_failed("speech", &failure)),
                    _ => Err("did not load the speech model in time.".into()),
                };
                client.shutdown();
                outcome
            },
            |id| {
                let config = self.endpoint_config(id, ModelKind::Speech)?;
                if let Some(capture) = live {
                    capture.wait_for_wav(&token)?;
                }
                // SessionWriter has already encoded the PCM and finalized the WAV header.
                let mut wav = std::fs::File::open(&spec.wav_path)
                    .map_err(|_| "could not read the recording.")?;
                let bytes = wav
                    .metadata()
                    .map_err(|_| "could not read the recording.")?
                    .len();
                if token.is_cancelled() {
                    return Err("was cancelled.".into());
                }
                let sent = Instant::now();
                let send = |audio: &mut dyn io::Read, len| {
                    if token.is_cancelled() {
                        return Err("was cancelled.".into());
                    }
                    self.speech_transport
                        .transcribe(
                            &config,
                            audio,
                            len,
                            spec.language.as_deref(),
                            spec.prompt.as_deref(),
                        )
                        .map_err(|failure| format!("could not transcribe: {}", failure.reason()))
                };
                let text = if shared_address(&config.url) && bytes > upload::PART {
                    upload::parts(&mut wav, bytes, upload::PART, send)?
                } else {
                    send(&mut wav, bytes)?
                };
                token.remote_speech_done(sent);
                Ok(JobOutcome::Done(hushpen_engine::Transcription {
                    text,
                    language: spec
                        .language
                        .clone()
                        .filter(|lang| lang != "auto")
                        .unwrap_or_else(|| "und".into()),
                    segments: Vec::new(),
                    audio_ms: bytes.saturating_sub(44) / 32,
                    decode_ms: sent.elapsed().as_millis() as u64,
                }))
            },
            || local(spec.clone(), Arc::clone(&token)),
            notice,
        );
        match outcome {
            Ok(done) => done,
            Err(_) if token.is_cancelled() => JobOutcome::Cancelled,
            Err(reason) => JobOutcome::Failed(Failure::new(
                hushpen_core::error::ENGINE_UNAVAILABLE,
                reason,
            )),
        }
    }
}

/// The load a server gets: the speech model picked for that server in Models (D-59), else the
/// model this computer uses. The host keeps only the file name.
fn device_load(load: &LoadSpec, device: &RemoteDevice) -> LoadSpec {
    let file = device
        .speech_model
        .as_deref()
        .and_then(|id| hushpen_core::catalog::embedded().whisper(id))
        .map(|entry| entry.files[0].file.clone());
    match file {
        Some(file) => LoadSpec {
            path: load.path.with_file_name(file),
            ..load.clone()
        },
        None => load.clone(),
    }
}

/// The text after the device name when a connected host could not load its model.
pub(crate) fn load_failed(model: &str, failure: &Failure) -> String {
    format!("could not load the {model} model: {}", failure.detail)
}

pub fn host_address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// The caller saves the public pin only after authentication succeeds.
pub fn authenticate_pair(
    identity: &Identity,
    bootstrap: &str,
    resolver: &hushpen_remote::Resolver,
) -> io::Result<(String, [u8; 32])> {
    let offer = PairOffer::from_bootstrap(bootstrap)?;
    let address = host_address(&offer.host, offer.port);
    let session = RemoteStream::connect(
        address.clone(),
        identity,
        offer.public_key,
        Some(&offer),
        CONNECT_TIMEOUT,
        resolver,
    )?;
    let key = session.peer_key;
    drop(session);
    Ok((address, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ssh_devices_try_the_route_that_last_worked_then_the_other() {
        let ssh = |tunnel| Transport::Ssh {
            host: "oci2".into(),
            tunnel,
        };
        assert_eq!(ways(&ssh(false), None), [false, true]);
        assert_eq!(ways(&ssh(true), None), [true, false]);
        assert_eq!(ways(&ssh(false), Some(true)), [true, false]);
        assert_eq!(ways(&ssh(true), Some(false)), [false, true]);
        assert_eq!(ways(&Transport::Lan, Some(true)), [false]);
        assert_eq!(ways(&Transport::Tailscale, None), [false]);
    }

    #[test]
    fn remote_off_keeps_local_models_even_if_the_saved_switch_is_on() {
        let mut values = Map::new();
        values.insert("remote.noLocalModels".into(), json!(true));
        assert!(local_models_allowed(&values));
        values.insert("remote.enabled".into(), json!(true));
        assert!(!local_models_allowed(&values));
    }

    #[test]
    fn no_local_models_refuses_without_calling_the_local_runner() {
        let routing = Routing {
            endpoint_keys: BTreeMap::new(),
            speech_transport: Arc::new(UreqTransport),
            router: Arc::default(),
            settings: RemoteSettings {
                enabled: true,
                no_local_models: true,
                ..Default::default()
            },
            private_key: None,
            fallback: Fallback::Next,
        };
        let result = routing.run(
            ModelKind::Speech,
            &CancelToken::default(),
            |_, _| Ok(()),
            || panic!("local model must stay off"),
            |_| {},
        );
        assert!(result.is_err());
    }

    #[test]
    fn a_device_that_connected_but_failed_names_itself_and_the_reason() {
        let mut settings = RemoteSettings {
            enabled: true,
            no_local_models: true,
            ..Default::default()
        };
        settings.routes.speech = vec!["oc2-id".into()];
        let routing = Routing {
            endpoint_keys: BTreeMap::new(),
            speech_transport: Arc::new(UreqTransport),
            router: Arc::default(),
            settings,
            private_key: None,
            fallback: Fallback::Next,
        };
        let run = || {
            routing.run(
                ModelKind::Speech,
                &CancelToken::default(),
                |_, _| Ok(()),
                || panic!("local model must stay off"),
                |_| {},
            )
        };
        // The device backs off after its failed job, as it does in `run`.
        routing
            .router
            .health
            .lock()
            .unwrap()
            .entry("oc2-id".into())
            .or_default()
            .record(Probe::Unreachable, monotonic_ms());
        assert_eq!(run().unwrap_err(), remote::Refusal::NoReadyDevice.message());
        let failure = Failure::new("ENGINE_LOAD_FAILED", "model has not passed verification");
        routing.router.failed(
            "oc2-id",
            Some(format!("oc2 {}", load_failed("speech", &failure))),
        );
        assert_eq!(
            run().unwrap_err(),
            "oc2 could not load the speech model: model has not passed verification"
        );
    }

    /// A cleanup route of online cleanup, a device that answers, and this computer.
    fn online_routing(fallback: Fallback) -> Routing {
        let mut settings = RemoteSettings {
            enabled: true,
            ..Default::default()
        };
        settings.routes.cleanup = vec![ONLINE.into(), "box".into(), THIS_COMPUTER.into()];
        settings.devices = vec![RemoteDevice {
            device: remote::Device {
                id: "box".into(),
                name: "box".into(),
                kind: remote::DeviceKind::Server,
                os: hushpen_core::os::Os::Linux,
                serves: remote::Serves {
                    speech: true,
                    cleanup: true,
                },
            },
            address: "127.0.0.1:9".into(),
            static_public_key: [0; 32],
            transport: Transport::Lan,
            unload_rule: remote::UnloadRule::KeepLoaded,
            speech_model: None,
        }];
        let router = Arc::new(Router::default());
        router
            .health
            .lock()
            .unwrap()
            .entry("box".into())
            .or_default()
            .record(Probe::Ready { latency_ms: 3 }, monotonic_ms());
        Routing {
            endpoint_keys: BTreeMap::new(),
            speech_transport: Arc::new(UreqTransport),
            router,
            settings,
            private_key: None,
            fallback,
        }
    }

    #[test]
    fn local_only_reports_backoff_for_a_device_before_it() {
        let mut routing = online_routing(Fallback::Next);
        routing
            .router
            .health
            .lock()
            .unwrap()
            .get_mut("box")
            .unwrap()
            .record(Probe::Unreachable, monotonic_ms());
        for (ids, expected) in [
            ([THIS_COMPUTER, "box"], None),
            (["box", THIS_COMPUTER], Some(remote::fallback_notice("box"))),
        ] {
            routing.settings.routes.speech = ids.map(String::from).to_vec();
            let mut notice = None;
            let result = routing.run(
                ModelKind::Speech,
                &CancelToken::default(),
                |_, _| panic!("device in backoff"),
                || "local",
                |message| notice = Some(message),
            );
            assert_eq!(result, Ok("local"));
            assert_eq!(notice, expected);
        }
    }

    #[test]
    fn endpoint_routes_dispatch_both_models_and_fall_back_after_revocation() {
        use crate::ai_cleanup::{Attempt, cleaner_for};
        use hushpen_store::net::test_server::{TestServer, respond};
        let server = TestServer::start(|req, stream| {
            if req.header("authorization") != Some("Bearer test-key") {
                respond(stream, "401 Unauthorized", &[], b"{}");
            } else if req.path == "/v1/audio/transcriptions" {
                respond(stream, "200 OK", &[], br#"{"text":"Hello."}"#);
            } else {
                respond(
                    stream,
                    "200 OK",
                    &[],
                    br#"{"choices":[{"message":{"content":"Clean."}}]}"#,
                );
            }
        });
        let tmp = tempfile::tempdir().unwrap();
        let storage = crate::storage::open(
            hushpen_store::data_dir::DataDir::open(tmp.path().join("data")).unwrap(),
        )
        .unwrap();
        let mut remote = storage.settings.remote();
        remote.enabled = true;
        remote.no_local_models = true;
        remote
            .endpoints
            .push(hushpen_store::settings::RemoteEndpoint {
                id: "cloud".into(),
                name: "Test service".into(),
                provider: hushpen_core::online::EndpointProvider::Custom,
                base_url: server.url("/v1"),
                serves: remote::Serves {
                    speech: true,
                    cleanup: true,
                },
                speech_model: Some("test-speech".into()),
                cleanup_model: Some("test-cleanup".into()),
            });
        remote.routes.speech = vec!["cloud".into()];
        remote.routes.cleanup = remote.routes.speech.clone();
        storage.settings.set_remote(&remote).unwrap();
        storage
            .secrets
            .set_endpoint_key_for("cloud", "test-key", &server.url("/v1"))
            .unwrap();
        let wav_path = tmp.path().join("audio.wav");
        let mut writer = hushpen_audio::session::SessionWriter::create(&wav_path).unwrap();
        writer.write(&[0.25; 1600]).unwrap();
        writer.finalize().unwrap();
        let speech = || {
            let routing = Routing::from_storage(&storage);
            assert_eq!(
                remote::next_probe(
                    &routing.settings.route(ModelKind::Speech),
                    &BTreeMap::new(),
                    0
                ),
                None
            );
            routing.speech(
                crate::engine_host::wanted_load(
                    &storage.settings.values(),
                    tmp.path(),
                    "unused",
                    1,
                )
                .unwrap(),
                TranscribeSpec {
                    wav_path: wav_path.clone(),
                    language: Some("en".into()),
                    prompt: Some("Word".into()),
                },
                Arc::default(),
                Arc::new(|_, _| JobOutcome::Cancelled),
                None,
                |_| {},
            )
        };
        assert!(
            matches!(speech(),JobOutcome::Done(done) if done.text=="Hello." && done.audio_ms==100)
        );
        let host = crate::llm_host::LlmHost::with_program(&storage.data, tmp.path().join("unused"));
        let transport: Arc<dyn EndpointTransport> = Arc::new(UreqTransport);
        let cleaner = cleaner_for(&storage, &host, &transport).unwrap();
        assert!(
            matches!(cleaner.clean("hello",&[],Duration::from_secs(2),&CancelToken::default()),Attempt::Remote{text,..} if text=="Clean.")
        );
        let seen = server.seen();
        assert!(seen[0].body.contains("test-speech") && seen[0].body.contains("RIFF"));
        assert_eq!(seen[1].path, "/v1/chat/completions");
        assert!(seen[1].body.contains("test-cleanup"));
        storage
            .secrets
            .set_endpoint_key("cloud", "expired")
            .unwrap();
        assert!(matches!(speech(),JobOutcome::Failed(f) if f.detail.contains("revoked")));
        remote.no_local_models = false;
        remote.routes.speech.push(THIS_COMPUTER.into());
        storage.settings.set_remote(&remote).unwrap();
        assert_eq!(speech(), JobOutcome::Cancelled);
    }

    #[test]
    fn online_cleanup_runs_first() {
        let routing = online_routing(Fallback::Next);
        let done = routing.run_with_online(
            ModelKind::Cleanup,
            &CancelToken::default(),
            |_, _| panic!("online answered first"),
            Some(|| Ok("online")),
            || panic!("online answered first"),
            |_| {},
        );
        assert_eq!(done, Ok("online"));
    }

    #[test]
    fn a_failed_online_cleanup_follows_the_fallback_rule() {
        let run = |fallback| {
            let mut routing = online_routing(fallback);
            if fallback == Fallback::ThisComputer {
                routing
                    .settings
                    .routes
                    .cleanup
                    .retain(|id| id != THIS_COMPUTER);
            }
            let mut local = false;
            let mut notice = None;
            let mut attempts = 0;
            let result = routing.run_with_online(
                ModelKind::Cleanup,
                &CancelToken::default(),
                |_, _| Ok("box"),
                Some(|| {
                    attempts += 1;
                    Err("timed out during cleanup.".to_owned())
                }),
                || {
                    local = true;
                    "local"
                },
                |text| notice = Some(text),
            );
            assert_eq!(attempts, 3);
            // The device "box" has no key here, so a try of it fails to connect and backs off.
            let tried_box = routing.router.health.lock().unwrap()["box"].latency_ms != Some(3);
            (result, local, tried_box, notice)
        };
        // Next: the device, which fails to connect, then this computer.
        let (result, local, tried_box, notice) = run(Fallback::Next);
        assert_eq!(result, Ok("local"));
        assert!(local && tried_box);
        assert_eq!(
            notice.as_deref(),
            Some("Using this computer. box did not answer.")
        );
        // This computer: the device is never tried.
        let (result, local, tried_box, notice) = run(Fallback::ThisComputer);
        assert_eq!(result, Ok("local"));
        assert!(local && !tried_box);
        assert_eq!(
            notice.as_deref(),
            Some("Using this computer. Online cleanup did not answer.")
        );
        // Skip: the rule text stays, nothing else runs.
        let (result, local, tried_box, _) = run(Fallback::Skip);
        assert_eq!(
            result,
            Err("Online cleanup timed out during cleanup.".to_owned())
        );
        assert!(!local && !tried_box);
    }

    #[test]
    fn a_cancelled_cleanup_never_retries_or_falls_back() {
        let routing = online_routing(Fallback::Next);
        let token = CancelToken::default();
        let mut attempts = 0;
        let result = routing.run_with_online(
            ModelKind::Cleanup,
            &token,
            |_, _| panic!("cancelled"),
            Some(|| {
                attempts += 1;
                token.cancel();
                Err::<(), _>("cancelled".to_owned())
            }),
            || panic!("cancelled"),
            |_| panic!("cancelled"),
        );
        assert!(result.is_err());
        assert_eq!(attempts, 1);
        assert!(routing.router.failures.lock().unwrap().is_empty());
    }

    /// A 400 from an online endpoint came back three times over 3.4 s before the fallback ran.
    #[test]
    fn a_refused_online_cleanup_falls_back_at_once() {
        let routing = online_routing(Fallback::ThisComputer);
        let mut attempts = 0;
        let began = Instant::now();
        let result = routing.run_with_online(
            ModelKind::Cleanup,
            &CancelToken::default(),
            |_, _| Err("no device".to_owned()),
            Some(|| {
                attempts += 1;
                Err::<&str, _>(format!("{REFUSED}ENDPOINT_FAILED"))
            }),
            || "local",
            |_| {},
        );
        assert_eq!(result, Ok("local"));
        assert_eq!(attempts, 1);
        assert!(
            began.elapsed() < Duration::from_millis(200),
            "{:?}",
            began.elapsed()
        );
    }

    #[test]
    fn speech_ignores_the_cleanup_fallback_rule() {
        let mut routing = online_routing(Fallback::Skip);
        routing.settings.routes.speech = vec!["box".into(), THIS_COMPUTER.into()];
        let result = routing.run(
            ModelKind::Speech,
            &CancelToken::default(),
            |_, _| Ok("box"),
            || "local",
            |_| {},
        );
        assert_eq!(result, Ok("local"));
    }

    #[test]
    fn cancelling_a_model_load_wakes_a_single_full_deadline_wait() {
        let token = CancelToken::default();
        let (abort, reply) = std::sync::mpsc::channel();
        let answer = wait_load(
            &token,
            move || abort.send(()).unwrap(),
            |wait| {
                assert_eq!(wait, LOAD_TIMEOUT);
                token.cancel();
                reply.try_recv().ok()
            },
        );
        assert_eq!(answer, Some(()));
    }
}
