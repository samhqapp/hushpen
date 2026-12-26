//! Stored remote devices contain public pins. Private keys belong to `Secrets`.

use super::SettingsStore;
use crate::{Error, Result};
use hushpen_core::endpoint::check_url;
use hushpen_core::online::EndpointProvider;
use hushpen_core::os::Os;
use hushpen_core::remote::{Device, ModelKind, ONLINE, Route, Serves, THIS_COMPUTER, UnloadRule};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transport {
    Lan,
    Tailscale,
    /// `tunnel`: the host port answered only through `ssh -L` at pairing (D-55).
    Ssh {
        host: String,
        tunnel: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteDevice {
    pub device: Device,
    pub address: String,
    pub static_public_key: [u8; 32],
    pub transport: Transport,
    pub unload_rule: UnloadRule,
    /// The speech model this computer asks a server to run (D-59), by catalog id. `None` runs
    /// the model this computer uses.
    pub speech_model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEndpoint {
    pub id: String,
    pub name: String,
    pub provider: EndpointProvider,
    pub base_url: String,
    pub serves: Serves,
    pub speech_model: Option<String>,
    pub cleanup_model: Option<String>,
}

impl RemoteEndpoint {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "provider": self.provider.key(),
            "baseUrl": self.base_url,
            "serves": {"speech": self.serves.speech, "cleanup": self.serves.cleanup},
            "speechModel": self.speech_model,
            "cleanupModel": self.cleanup_model,
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key)?.as_str();
        let id = text("id")?;
        let name = text("name")?.trim();
        let provider = EndpointProvider::parse(text("provider")?)?;
        let base_url = check_url(text("baseUrl")?).ok()?.base;
        let serves = Serves {
            speech: value["serves"]["speech"].as_bool()?,
            cleanup: value["serves"]["cleanup"].as_bool()?,
        };
        if !valid_id(id)
            || matches!(id, THIS_COMPUTER | ONLINE)
            || name.is_empty()
            || name.chars().count() > 128
            || name.chars().any(char::is_control)
            || base_url.len() > 2048
            || (provider != EndpointProvider::Custom && base_url != provider.base_url())
            || (!serves.speech && !serves.cleanup)
            || (serves.speech && !provider.supports_speech())
        {
            return None;
        }
        // A provider's IDs can contain slashes and price suffixes, e.g. vendor/model:free.
        let model = |key: &str| match value.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(value) => {
                let id = value.as_str()?.trim();
                (!id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control))
                    .then(|| Some(id.to_owned()))
            }
        };
        Some(Self {
            id: id.into(),
            name: name.into(),
            provider,
            base_url,
            serves,
            speech_model: model("speechModel")?,
            cleanup_model: model("cleanupModel")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routes {
    pub speech: Vec<String>,
    pub cleanup: Vec<String>,
}

impl Default for Routes {
    fn default() -> Self {
        Self {
            speech: vec![THIS_COMPUTER.into()],
            cleanup: vec![THIS_COMPUTER.into()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteSettings {
    pub enabled: bool,
    pub no_local_models: bool,
    pub devices: Vec<RemoteDevice>,
    pub endpoints: Vec<RemoteEndpoint>,
    pub routes: Routes,
}

impl RemoteSettings {
    pub fn cleanup_endpoint(&self, id: &str) -> bool {
        id == ONLINE
            || self
                .endpoints
                .iter()
                .any(|e| e.id == id && e.serves.cleanup)
    }

    pub fn routes_online_cleanup(&self) -> bool {
        self.enabled
            && self
                .routes
                .cleanup
                .iter()
                .any(|id| self.cleanup_endpoint(id))
    }

    /// Reads a snapshot from the settings registry. Invalid entries never become destinations.
    pub fn from_values(values: &Map<String, Value>) -> Self {
        let no_local_models = values
            .get("remote.noLocalModels")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let devices = values
            .get("remote.devices")
            .and_then(parse_devices)
            .unwrap_or_default();
        let mut endpoints = values
            .get("remote.endpoints")
            .and_then(parse_endpoints)
            .unwrap_or_default();
        endpoints.retain(|endpoint| !devices.iter().any(|device| device.device.id == endpoint.id));
        let routes = values
            .get("remote.routes")
            .and_then(parse_routes)
            .unwrap_or_default();
        let normalize = |ids: Vec<String>, kind| {
            Route::new(
                ids.into_iter()
                    .filter(|id| {
                        id == THIS_COMPUTER
                            || (id == ONLINE && kind == ModelKind::Cleanup)
                            || endpoints.iter().any(|endpoint| {
                                endpoint.id == *id && endpoint.serves.contains(kind)
                            })
                            || devices.iter().any(|device: &RemoteDevice| {
                                device.device.id == *id && device.device.serves.contains(kind)
                            })
                    })
                    .collect(),
                no_local_models,
            )
            .ids()
            .to_vec()
        };
        Self {
            enabled: values
                .get("remote.enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            no_local_models,
            routes: Routes {
                speech: normalize(routes.speech, ModelKind::Speech),
                cleanup: normalize(routes.cleanup, ModelKind::Cleanup),
            },
            devices,
            endpoints,
        }
    }

    pub fn route(&self, kind: ModelKind) -> Route {
        if !self.enabled {
            return Route::new(vec![THIS_COMPUTER.into()], false);
        }
        let ids = match kind {
            ModelKind::Speech => &self.routes.speech,
            ModelKind::Cleanup => &self.routes.cleanup,
        };
        Route::new(ids.clone(), self.no_local_models).with_endpoints(
            self.endpoints
                .iter()
                .filter(|endpoint| endpoint.serves.contains(kind))
                .map(|endpoint| endpoint.id.clone()),
        )
    }

    pub fn local_allowed_for(&self, kind: ModelKind) -> bool {
        !self.enabled
            || (!self.no_local_models
                && self.route(kind).ids().iter().any(|id| id == THIS_COMPUTER))
    }

    pub fn local_models_allowed(&self) -> bool {
        !self.enabled || !self.no_local_models
    }
}

impl SettingsStore {
    pub fn remote(&self) -> RemoteSettings {
        RemoteSettings::from_values(&self.lock().values)
    }

    /// Saves a device change and both routes together, so a restart never sees half a pairing.
    pub fn set_remote(&self, remote: &RemoteSettings) -> Result<()> {
        let devices = Value::Array(remote.devices.iter().map(RemoteDevice::to_json).collect());
        let devices = sanitize_devices(&devices)
            .ok_or_else(|| Error::InvalidSetting("remote.devices".into()))?;
        let endpoints = Value::Array(
            remote
                .endpoints
                .iter()
                .map(RemoteEndpoint::to_json)
                .collect(),
        );
        let endpoints = sanitize_endpoints(&endpoints)
            .filter(|_| {
                !remote.endpoints.iter().any(|endpoint| {
                    remote
                        .devices
                        .iter()
                        .any(|device| device.device.id == endpoint.id)
                })
            })
            .ok_or_else(|| Error::InvalidSetting("remote.endpoints".into()))?;
        let routes = routes_json(&remote.routes);
        sanitize_routes(&routes).ok_or_else(|| Error::InvalidSetting("remote.routes".into()))?;
        let mut state = self.lock();
        let mut next = state.clone();
        next.values
            .insert("remote.enabled".into(), json!(remote.enabled));
        next.values
            .insert("remote.noLocalModels".into(), json!(remote.no_local_models));
        next.values.insert("remote.devices".into(), devices);
        next.values.insert("remote.endpoints".into(), endpoints);
        next.values.insert("remote.routes".into(), routes);
        normalize_routes(&mut next.values);
        self.persist(&next)?;
        *state = next;
        Ok(())
    }
}

impl RemoteDevice {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.device.id,
            "name": self.device.name,
            // Every device is a server. Older builds read the list only with this field.
            "kind": "server",
            "os": match self.device.os { Os::Mac => "macos", Os::Linux => "linux", Os::Windows => "windows", Os::Ios => "ios", Os::Android => "android" },
            "serves": { "speech": self.device.serves.speech, "cleanup": self.device.serves.cleanup },
            "address": self.address,
            "staticPublicKey": self.static_public_key.to_vec(),
            "transport": match &self.transport { Transport::Lan => json!({"kind":"lan"}), Transport::Tailscale => json!({"kind":"tailscale"}), Transport::Ssh{host, tunnel} => json!({"kind":"ssh","host":host,"tunnel":tunnel}) },
            "unloadRule": match self.unload_rule { UnloadRule::KeepLoaded => json!({"kind":"keepLoaded"}), UnloadRule::AfterIdle(minutes) => json!({"kind":"afterIdle","minutes":minutes}), UnloadRule::WhenMemoryLow => json!({"kind":"whenMemoryLow"}) },
            "speechModel": self.speech_model,
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        let text = |field| fields.get(field)?.as_str();
        let id = text("id")?;
        if !valid_id(id) || id == THIS_COMPUTER {
            return None;
        }
        let name = text("name")?;
        if name.trim().is_empty()
            || name.chars().count() > 128
            || name.chars().any(char::is_control)
        {
            return None;
        }
        if text("kind")? != "server" {
            return None;
        }
        let os = match text("os")? {
            "macos" => Os::Mac,
            "linux" => Os::Linux,
            "windows" => Os::Windows,
            "ios" => Os::Ios,
            "android" => Os::Android,
            _ => return None,
        };
        let serves = fields.get("serves")?.as_object()?;
        let serves = Serves {
            speech: serves.get("speech")?.as_bool()?,
            cleanup: serves.get("cleanup")?.as_bool()?,
        };
        if !serves.speech && !serves.cleanup {
            return None;
        }
        let address = text("address")?;
        if !valid_address(address) {
            return None;
        }
        let key = fields.get("staticPublicKey")?.as_array()?;
        let static_public_key: [u8; 32] = key
            .iter()
            .map(|byte| u8::try_from(byte.as_u64()?).ok())
            .collect::<Option<Vec<_>>>()?
            .try_into()
            .ok()?;
        if static_public_key == [0; 32] {
            return None;
        }
        let transport = fields.get("transport")?;
        let transport = match transport.get("kind")?.as_str()? {
            "lan" => Transport::Lan,
            "tailscale" => Transport::Tailscale,
            "ssh" => {
                let host = transport.get("host")?.as_str()?;
                if !valid_id(host) || host.starts_with('-') {
                    return None;
                }
                Transport::Ssh {
                    host: host.to_owned(),
                    // Devices saved before D-55 tunnels try the direct address first.
                    tunnel: transport
                        .get("tunnel")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                }
            }
            _ => return None,
        };
        let unload = fields.get("unloadRule")?;
        let unload_rule = match unload.get("kind")?.as_str()? {
            // The second name is the Server mode rule of phones, which some files hold (#186).
            "keepLoaded" | "whileServerModeOpen" => UnloadRule::KeepLoaded,
            "afterIdle" => {
                UnloadRule::AfterIdle(u32::try_from(unload.get("minutes")?.as_u64()?).ok()?)
            }
            "whenMemoryLow" => UnloadRule::WhenMemoryLow,
            _ => return None,
        };
        if !unload_rule.allowed_on(os) {
            return None;
        }
        Some(Self {
            device: Device {
                id: id.to_owned(),
                name: name.to_owned(),
                os,
                serves,
            },
            address: address.to_owned(),
            static_public_key,
            transport,
            unload_rule,
            speech_model: text("speechModel")
                .filter(|id| valid_id(id))
                .map(str::to_owned),
        })
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn valid_address(address: &str) -> bool {
    if address.len() > 320 {
        return false;
    }
    let Some((host, port)) = address.rsplit_once(':') else {
        return false;
    };
    if port.parse::<u16>().ok().is_none_or(|port| port == 0) {
        return false;
    }
    if host.starts_with('[') && host.ends_with(']') {
        return host[1..host.len() - 1]
            .parse::<std::net::Ipv6Addr>()
            .is_ok();
    }
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('-')
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
}

fn parse_devices(value: &Value) -> Option<Vec<RemoteDevice>> {
    let items = value.as_array()?;
    if items.len() > 128 {
        return None;
    }
    let mut seen = BTreeSet::new();
    let devices = items
        .iter()
        .map(RemoteDevice::from_json)
        .collect::<Option<Vec<_>>>()?;
    devices
        .iter()
        .all(|device| seen.insert(device.device.id.clone()))
        .then_some(devices)
}

pub(super) fn sanitize_devices(value: &Value) -> Option<Value> {
    Some(Value::Array(
        parse_devices(value)?
            .iter()
            .map(RemoteDevice::to_json)
            .collect(),
    ))
}

fn parse_endpoints(value: &Value) -> Option<Vec<RemoteEndpoint>> {
    let items = value.as_array()?;
    if items.len() > 128 {
        return None;
    }
    let mut seen = BTreeSet::new();
    items
        .iter()
        .map(|item| {
            let endpoint = RemoteEndpoint::from_json(item)?;
            seen.insert(endpoint.id.clone()).then_some(endpoint)
        })
        .collect()
}

pub(super) fn sanitize_endpoints(value: &Value) -> Option<Value> {
    Some(Value::Array(
        parse_endpoints(value)?
            .iter()
            .map(RemoteEndpoint::to_json)
            .collect(),
    ))
}

fn parse_routes(value: &Value) -> Option<Routes> {
    let parse = |key| {
        let items = value.get(key)?.as_array()?;
        // Up to 128 devices, 128 endpoints, this computer and legacy online cleanup.
        if items.len() > 258 {
            return None;
        }
        // A bad entry must not reset either route to the local default.
        Some(
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|id| valid_id(id))
                .map(str::to_owned)
                .collect(),
        )
    };
    Some(Routes {
        speech: parse("speech")?,
        cleanup: parse("cleanup")?,
    })
}

fn routes_json(routes: &Routes) -> Value {
    json!({"speech":routes.speech,"cleanup":routes.cleanup})
}

pub(super) fn sanitize_routes(value: &Value) -> Option<Value> {
    Some(routes_json(&parse_routes(value)?))
}

/// Phones no longer run models for a computer (#186). Takes the phones of a stored file out of
/// its devices and routes, and keeps their names in `remote.removedPhones` for one notice. A
/// route that only phones served goes back to this computer, so dictation keeps working.
pub(super) fn drop_phones(stored: &mut Map<String, Value>) {
    let Some(devices) = stored
        .get_mut("remote.devices")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let (phones, servers): (Vec<Value>, Vec<Value>) = std::mem::take(devices)
        .into_iter()
        .partition(|device| device["kind"] == "phone");
    *devices = servers;
    if phones.is_empty() {
        return;
    }
    let local = stored.get("remote.noLocalModels").and_then(Value::as_bool) != Some(true);
    if let Some(routes) = stored.get_mut("remote.routes") {
        for key in ["speech", "cleanup"] {
            let Some(ids) = routes.get_mut(key).and_then(Value::as_array_mut) else {
                continue;
            };
            let before = ids.len();
            ids.retain(|id| !phones.iter().any(|phone| phone["id"] == *id));
            if local && ids.is_empty() && before > 0 {
                ids.push(THIS_COMPUTER.into());
            }
        }
    }
    let removed = stored
        .entry("remote.removedPhones")
        .or_insert_with(|| json!([]));
    if let Some(removed) = removed.as_array_mut() {
        removed.extend(phones.iter().map(|phone| {
            json!(
                phone["name"]
                    .as_str()
                    .filter(|name| !name.is_empty())
                    .unwrap_or("a phone")
            )
        }));
    }
}

/// Takes the entries this build cannot read out of a stored file, such as a device with a system
/// that only a newer build knows. One of them must not reset the list and unpair every device.
pub(super) fn drop_unreadable(stored: &mut Map<String, Value>) {
    let device = |item: &Value| Some(RemoteDevice::from_json(item)?.device.id);
    let endpoint = |item: &Value| Some(RemoteEndpoint::from_json(item)?.id);
    keep_readable(stored, "remote.devices", device);
    keep_readable(stored, "remote.endpoints", endpoint);
}

fn keep_readable(
    stored: &mut Map<String, Value>,
    key: &str,
    id: impl Fn(&Value) -> Option<String>,
) {
    let Some(items) = stored.get_mut(key).and_then(Value::as_array_mut) else {
        return;
    };
    let before = items.len();
    let mut seen = BTreeSet::new();
    items.retain(|item| id(item).is_some_and(|id| seen.insert(id)));
    if items.len() < before {
        log::warn!("SETTINGS_ENTRY_DROPPED {key} {}", before - items.len());
    }
}

pub(super) fn normalize_routes(values: &mut Map<String, Value>) {
    let remote = RemoteSettings::from_values(values);
    values.insert("remote.routes".into(), routes_json(&remote.routes));
}

#[cfg(test)]
mod tests;
