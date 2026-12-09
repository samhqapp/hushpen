//! Manages the models of a paired server (D-59): list, download, delete, load, unload, and
//! Load before you speak. Each request is one connection and runs off the UI thread.

use crate::remote_jobs::{self, Router};
use crate::storage::Storage;
use hushpen_core::remote::manage::{ModelsReply, ModelsRequest};
use hushpen_core::remote::{DeviceKind, UnloadRule};
use hushpen_remote::Identity;
use hushpen_store::settings::{RemoteDevice, RemoteSettings};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A server that did not answer gets the same request again after this long.
const RETRY: Duration = Duration::from_secs(30);

/// The speech file this computer wants `device` to run: the model picked for it in Models,
/// else the one this computer uses.
pub fn speech_file(values: &Map<String, Value>, device: &RemoteDevice) -> Option<String> {
    let chosen = values
        .get("dictation.modelId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    hushpen_core::catalog::embedded()
        .chosen_speech(device.speech_model.as_deref().unwrap_or(chosen))
        .map(|entry| entry.files[0].file.clone())
}

/// The Keep request each paired server should have: Load before you speak as the device's
/// unload rule says, and the speech model it should run. Nothing while remote is off.
fn wanted(values: &Map<String, Value>) -> Vec<(RemoteDevice, ModelsRequest)> {
    let settings = RemoteSettings::from_values(values);
    if !settings.enabled {
        return Vec::new();
    }
    settings
        .devices
        .into_iter()
        .filter(|device| device.device.kind == DeviceKind::Server)
        .map(|device| {
            let request = ModelsRequest::Keep {
                on: device.unload_rule == UnloadRule::KeepLoaded,
                speech: speech_file(values, &device),
            };
            (device, request)
        })
        .collect()
}

enum Push {
    Sending,
    Sent,
    Failed(Instant),
}

/// What each server last got from [`sync_hosts`], so a request goes out once per change.
#[derive(Default)]
pub struct HostSync(BTreeMap<String, (ModelsRequest, Push)>);

impl HostSync {
    /// The requests to send now: new or changed ones, and failed ones once `RETRY` passed.
    fn due(
        &mut self,
        wanted: Vec<(RemoteDevice, ModelsRequest)>,
        now: Instant,
    ) -> Vec<(RemoteDevice, ModelsRequest)> {
        wanted
            .into_iter()
            .filter(|(device, request)| {
                let waiting = match self.0.get(&device.device.id) {
                    Some((sent, Push::Sending | Push::Sent)) => sent == request,
                    Some((sent, Push::Failed(at))) => sent == request && now < *at + RETRY,
                    None => false,
                };
                if !waiting {
                    self.0
                        .insert(device.device.id.clone(), (request.clone(), Push::Sending));
                }
                !waiting
            })
            .collect()
    }

    fn done(&mut self, id: &str, request: &ModelsRequest, ok: bool, now: Instant) {
        if let Some((sent, push)) = self.0.get_mut(id)
            && sent == request
        {
            *push = if ok { Push::Sent } else { Push::Failed(now) };
        }
    }
}

/// Sends each paired server the Load before you speak switch and the speech model the
/// settings say, at app start, after each change, and again when a server comes back. Runs
/// every second; a request goes out only when something changed.
pub fn sync_hosts(storage: &Storage, values: &Map<String, Value>) {
    let due = lock(&storage.remote.host_sync).due(wanted(values), Instant::now());
    if due.is_empty() {
        return;
    }
    let private = remote_jobs::identity(&storage.secrets).map(|identity| identity.private());
    for (device, request) in due {
        let (id, sent) = (device.device.id.clone(), request.clone());
        let Ok(identity) = private
            .as_ref()
            .map_err(|_| ())
            .and_then(|private| Identity::from_private(*private).map_err(|_| ()))
        else {
            lock(&storage.remote.host_sync).done(&id, &sent, false, Instant::now());
            continue;
        };
        let server = Server {
            router: Arc::clone(&storage.remote),
            identity,
            device,
        };
        let spawned = std::thread::Builder::new()
            .name("hushpen-host-sync".into())
            .spawn(move || {
                let result = server.call(&request);
                let id = &server.device.device.id;
                match &result {
                    Ok(_) => log::info!("HOST_SYNC {} {request:?}", server.device.device.name),
                    Err(problem) => {
                        log::warn!("HOST_SYNC_FAILED {} {problem}", server.device.device.name)
                    }
                }
                lock(&server.router.host_sync).done(id, &request, result.is_ok(), Instant::now());
            });
        if spawned.is_err() {
            log::warn!("HOST_SYNC_FAILED could not start a thread");
            lock(&storage.remote.host_sync).done(&id, &sent, false, Instant::now());
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What a worker thread needs to reach one server.
pub struct Server {
    router: Arc<Router>,
    identity: Identity,
    pub device: RemoteDevice,
}

impl Server {
    /// The server `id` as the settings name it, on the UI thread.
    pub fn of(storage: &Storage, id: &str) -> Result<Self, String> {
        let device = storage
            .settings
            .remote()
            .devices
            .into_iter()
            .find(|device| device.device.id == id)
            .ok_or_else(|| "This device is no longer paired.".to_owned())?;
        let identity = remote_jobs::identity(&storage.secrets)
            .map_err(|_| "The device key could not be read.".to_owned())?;
        Ok(Self {
            router: Arc::clone(&storage.remote),
            identity,
            device,
        })
    }

    /// Sends one request and waits for the answer. A failure says what went wrong in words.
    pub fn call(&self, request: &ModelsRequest) -> Result<ModelsReply, String> {
        let name = &self.device.device.name;
        let stream = self
            .router
            .connect(&self.identity, &self.device)
            .map_err(|_| format!("{name} did not answer"))?;
        match hushpen_remote::models_call(stream, request) {
            Ok(ModelsReply::Failed { detail }) => Err(detail),
            Ok(reply) => Ok(reply),
            Err(error) if error.kind() == io::ErrorKind::Unsupported => Err(format!(
                "{name} runs an older Hushpen. Update it to manage its models."
            )),
            Err(_) => Err(format!("{name} stopped answering")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_core::os::Os;
    use hushpen_core::remote::{Device, Serves};
    use hushpen_store::settings::Transport;
    use serde_json::json;

    fn server(rule: UnloadRule, speech_model: Option<&str>) -> RemoteDevice {
        RemoteDevice {
            device: Device {
                id: "lin1-id".into(),
                name: "lin1".into(),
                kind: DeviceKind::Server,
                os: Os::Linux,
                serves: Serves {
                    speech: true,
                    cleanup: true,
                },
            },
            address: "10.0.0.2:47321".into(),
            static_public_key: [7; 32],
            transport: Transport::Lan,
            unload_rule: rule,
            speech_model: speech_model.map(str::to_owned),
        }
    }

    fn values(device: &RemoteDevice) -> Map<String, Value> {
        let mut values = Map::new();
        values.insert("remote.enabled".into(), json!(true));
        values.insert("remote.devices".into(), json!([device.to_json()]));
        values.insert(
            "dictation.modelId".into(),
            json!("cohere-transcribe-2-nano-q8_0"),
        );
        values
    }

    fn keep(on: bool, file: &str) -> ModelsRequest {
        ModelsRequest::Keep {
            on,
            speech: Some(file.into()),
        }
    }

    /// The bug: the app kept "Keep in memory" and the speech model in its own settings, and no
    /// host ever heard of them, so a host held no model until the first word.
    #[test]
    fn each_server_gets_the_keep_switch_and_speech_model_once_per_change() {
        let device = server(UnloadRule::KeepLoaded, None);
        let nano = speech_file(&values(&device), &device).unwrap();
        assert!(nano.starts_with("cohere-transcribe-2-nano"), "{nano}");
        let mut sync = HostSync::default();
        let start = Instant::now();

        // App start, with the value saved before Load before you speak existed.
        let on = values(&server(UnloadRule::KeepLoaded, None));
        let due = sync.due(wanted(&on), start);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].1, keep(true, &nano));
        assert!(
            sync.due(wanted(&on), start).is_empty(),
            "no second send while it runs"
        );
        sync.done("lin1-id", &due[0].1, true, start);
        assert!(
            sync.due(wanted(&on), start).is_empty(),
            "no send without a change"
        );

        // The switch goes off.
        let off = values(&server(UnloadRule::AfterIdle(15), None));
        let due = sync.due(wanted(&off), start);
        assert_eq!(due[0].1, keep(false, &nano));
        sync.done("lin1-id", &due[0].1, true, start);

        // Models picks another speech model for the server.
        let picked = values(&server(UnloadRule::AfterIdle(15), Some("parakeet-v3-q4_k")));
        let due = sync.due(wanted(&picked), start);
        let ModelsRequest::Keep { speech, .. } = &due[0].1 else {
            panic!("a keep request");
        };
        assert_ne!(speech.as_deref(), Some(nano.as_str()));

        // A server that did not answer gets it again once it may be back.
        sync.done("lin1-id", &due[0].1, false, start);
        assert!(sync.due(wanted(&picked), start).is_empty());
        assert_eq!(sync.due(wanted(&picked), start + RETRY).len(), 1);

        // Remote off: nothing goes out.
        let mut disabled = picked;
        disabled.insert("remote.enabled".into(), json!(false));
        assert!(wanted(&disabled).is_empty());
    }
}
