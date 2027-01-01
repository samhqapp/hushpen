//! The device picker of the Models view (D-59): This Mac, or a paired server. While a server is
//! picked, the list shows the models that server has, and Download, Delete, and Use act on it.
//! Every request to the server runs on a worker thread; its answer comes back as a
//! [`ModelEvent::Remote`].

use super::{ModelEvent, ModelState, Models, Row};
use crate::hook;
use crate::remote_models::Server;
use gpui_kit::{Context, EventEmitter};
use hushpen_core::catalog::{ModelEntry, ModelKind};
use hushpen_core::os::Os;
use hushpen_core::remote::manage::{HostFile, ModelsReply, ModelsRequest, Part};
use hushpen_core::remote::{Status, THIS_COMPUTER};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What the picker calls the computer Hushpen runs on.
pub(super) const THIS_COMPUTER_NAME: &str = if matches!(Os::current(), Os::Mac) {
    "This Mac"
} else {
    "This computer"
};

/// The focus handles of the picker: the button, This Mac, the servers, and Add Device.
pub(crate) const PICKER_SLOTS: usize = 10;

/// Asks the shell for another view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelsIntent {
    /// Add Device… in the picker: the Devices view with its Add Device sheet.
    AddDevice,
    /// The Devices view, with the details of this device when it names one.
    OpenDevices(Option<String>),
}

impl EventEmitter<ModelsIntent> for Models {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Loading,
    Loaded,
    /// The server did not answer; the list shows what it had last time.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Download,
    Delete,
}

/// The server the list shows.
pub struct Remote {
    pub id: String,
    pub name: String,
    pub phase: Phase,
    /// The model files the server has, by file name.
    files: BTreeSet<String>,
    /// The models a request runs for, by catalog id.
    busy: BTreeMap<String, Op>,
}

pub enum RemoteStep {
    Listed(Result<Vec<HostFile>, String>),
    Finished {
        id: String,
        op: Op,
        result: Result<(), String>,
    },
    /// A probe for the picker ended; the menu reads the new health.
    Probed,
    /// The memory and model of the server that would run the shortcut, for In use.
    HostStatus(Box<Result<hushpen_core::remote::manage::HostStatus, String>>),
}

/// One option of the picker.
pub struct Choice {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub ready: bool,
}

/// The state of the picker that lives on [`Models`].
#[derive(Default)]
pub(crate) struct Picker {
    pub remote: Option<Remote>,
    pub menu: bool,
    /// The files each server had when it last answered, so a failed read still shows a list.
    seen: HashMap<String, BTreeSet<String>>,
}

fn part(kind: ModelKind) -> Option<Part> {
    match kind {
        ModelKind::Speech => Some(Part::Speech),
        ModelKind::Cleanup => Some(Part::Cleanup),
        ModelKind::SpeechExtra
        | ModelKind::Voice
        | ModelKind::VoiceExtra
        | ModelKind::Speakers => None,
    }
}

fn file(entry: &ModelEntry) -> String {
    entry.files[0].file.clone()
}

impl Models {
    /// The server the list shows, or `None` for this computer.
    pub fn remote(&self) -> Option<&Remote> {
        self.picker.remote.as_ref()
    }

    pub fn device_menu_open(&self) -> bool {
        self.picker.menu
    }

    /// This Mac first, then every paired server with its last reading.
    pub fn device_choices(&self) -> Vec<Choice> {
        let health = self.storage.remote.snapshot();
        let servers = self
            .storage
            .settings
            .remote()
            .devices
            .into_iter()
            .take(PICKER_SLOTS - 3)
            .map(|device| {
                let reading = health.get(&device.device.id);
                let (detail, ready) = match reading.map(|health| (health.status, health.latency_ms))
                {
                    Some((Status::Ready, Some(ms))) => (format!("{ms} ms"), true),
                    Some((Status::Ready, None)) => ("Ready".to_owned(), true),
                    Some((Status::Asleep, _)) => ("Models unloaded".to_owned(), false),
                    Some((Status::Unreachable, _)) => ("Not answering".to_owned(), false),
                    _ => ("Not checked".to_owned(), false),
                };
                Choice {
                    id: device.device.id,
                    name: device.device.name,
                    detail,
                    ready,
                }
            });
        std::iter::once(Choice {
            id: THIS_COMPUTER.to_owned(),
            name: THIS_COMPUTER_NAME.to_owned(),
            detail: match Os::current() {
                Os::Mac => "This computer",
                os => os.name(),
            }
            .to_owned(),
            ready: true,
        })
        .chain(servers)
        .collect()
    }

    /// Opens the picker, or closes it. Opening checks the servers again, so the readings are
    /// fresh.
    pub fn toggle_device_menu(&mut self, cx: &mut Context<Self>) {
        self.picker.menu = !self.picker.menu;
        if self.picker.menu {
            self.probe_servers();
        }
        cx.notify();
    }

    pub fn close_device_menu(&mut self, cx: &mut Context<Self>) {
        self.picker.menu = false;
        cx.notify();
    }

    pub(super) fn probe_servers(&self) {
        let Ok(identity) = crate::remote_jobs::identity(&self.storage.secrets) else {
            return;
        };
        let devices = self.storage.settings.remote().devices;
        let router = std::sync::Arc::clone(&self.storage.remote);
        let events = self.events.clone();
        let _ = (self.spawn)(Box::new(move || {
            router.probe(
                &identity,
                &devices,
                &std::sync::atomic::AtomicBool::new(false),
            );
            let _ = events.unbounded_send(ModelEvent::Remote {
                device: String::new(),
                step: RemoteStep::Probed,
            });
        }));
    }

    /// Shows the models of `id`: this computer, or a paired server, which it asks for its list.
    pub fn pick_device(&mut self, id: &str, cx: &mut Context<Self>) {
        self.picker.menu = false;
        self.notice = None;
        if id == THIS_COMPUTER {
            self.picker.remote = None;
            hook::record_event("models", "device this-computer");
            cx.notify();
            return;
        }
        let Some(name) = self
            .device_choices()
            .into_iter()
            .find(|choice| choice.id == id)
            .map(|choice| choice.name)
        else {
            return;
        };
        self.picker.remote = Some(Remote {
            id: id.to_owned(),
            name,
            phase: Phase::Loading,
            files: self.picker.seen.get(id).cloned().unwrap_or_default(),
            busy: BTreeMap::new(),
        });
        hook::record_event("models", &format!("device {id}"));
        self.read_list(cx);
    }

    /// Asks the picked server for its list again: Try Again after a failure.
    pub fn read_list(&mut self, cx: &mut Context<Self>) {
        let Some(remote) = &mut self.picker.remote else {
            return;
        };
        remote.phase = Phase::Loading;
        let device = remote.id.clone();
        self.call(&device, ModelsRequest::List, |reply| {
            RemoteStep::Listed(reply.and_then(|reply| match reply {
                ModelsReply::Files { files } => Ok(files),
                _ => Err("The server sent an answer this app does not know.".into()),
            }))
        });
        cx.notify();
    }

    /// Runs `request` on the server `device` on a worker thread.
    pub(super) fn call(
        &self,
        device: &str,
        request: ModelsRequest,
        step: impl FnOnce(Result<ModelsReply, String>) -> RemoteStep + Send + 'static,
    ) {
        let server = Server::of(&self.storage, device);
        let (events, device) = (self.events.clone(), device.to_owned());
        let spawned = (self.spawn)(Box::new(move || {
            let reply = server.and_then(|server| server.call(&request));
            let _ = events.unbounded_send(ModelEvent::Remote {
                device,
                step: step(reply),
            });
        }));
        if let Err(error) = spawned {
            log::warn!("MODELS_REMOTE could not start a request: {error}");
        }
    }

    pub(super) fn remote_event(
        &mut self,
        device: String,
        step: RemoteStep,
        cx: &mut Context<Self>,
    ) {
        let step = match step {
            RemoteStep::Probed => {
                self.in_use_probed();
                cx.notify();
                return;
            }
            RemoteStep::HostStatus(status) => {
                self.host_status(device, *status);
                cx.notify();
                return;
            }
            step => step,
        };
        let Some(remote) = self
            .picker
            .remote
            .as_mut()
            .filter(|remote| remote.id == device)
        else {
            return;
        };
        match step {
            RemoteStep::Listed(Ok(files)) => {
                remote.files = files.into_iter().map(|file| file.file).collect();
                remote.phase = Phase::Loaded;
                self.picker.seen.insert(device, remote.files.clone());
            }
            RemoteStep::Listed(Err(detail)) => {
                log::warn!("MODELS_REMOTE list {device}: {detail}");
                remote.phase = Phase::Failed(detail);
            }
            RemoteStep::Finished { id, op, result } => {
                remote.busy.remove(&id);
                if let Err(detail) = result {
                    let server = remote.name.clone();
                    let name = self
                        .index_of(&id)
                        .map_or(id.clone(), |index| self.rows[index].entry.name.clone());
                    let verb = match op {
                        Op::Download => "download",
                        Op::Delete => "delete",
                    };
                    self.notice = Some(super::Notice {
                        code: hushpen_core::error::ENGINE_UNAVAILABLE,
                        message: format!("{server} could not {verb} {name}: {detail}"),
                        retry: matches!(op, Op::Download).then(|| super::Retry {
                            id: id.clone(),
                            server: true,
                        }),
                    });
                }
                hook::record_event("models", &format!("remote {op:?} {id}"));
                self.read_list(cx);
            }
            RemoteStep::Probed | RemoteStep::HostStatus(_) => {}
        }
        cx.notify();
    }

    /// The state a row shows while a server is picked, and the word that replaces its state
    /// word while a request runs. `None` for a row the server cannot hold (voices).
    pub(super) fn remote_state(&self, row: &Row) -> Option<(ModelState, Option<&'static str>)> {
        let remote = self.remote()?;
        part(row.entry.kind)?;
        if let Some(op) = remote.busy.get(&row.entry.id) {
            let word = match op {
                Op::Download => "Downloading",
                Op::Delete => "Deleting",
            };
            return Some((ModelState::Verifying, Some(word)));
        }
        let has = row
            .entry
            .files
            .iter()
            .all(|file| remote.files.contains(&file.file));
        Some((
            if has {
                ModelState::Ready
            } else {
                ModelState::NotDownloaded
            },
            None,
        ))
    }

    /// The speech model the picked server runs for this computer: the one picked for it in
    /// Models, else the one this computer uses.
    pub fn remote_default(&self) -> Option<String> {
        let remote = self.remote()?;
        let picked = self
            .storage
            .settings
            .remote()
            .devices
            .into_iter()
            .find(|device| device.device.id == remote.id)
            .and_then(|device| device.speech_model)
            .filter(|id| self.rows().iter().any(|row| &row.entry.id == id));
        Some(picked.unwrap_or_else(|| self.effective()))
    }

    fn start(&mut self, id: &str, op: Op, cx: &mut Context<Self>) -> Result<(), String> {
        let index = self.index_or_err(id)?;
        let entry = &self.rows[index].entry;
        let part = part(entry.kind).ok_or("A server cannot hold voices.")?;
        let file = file(entry);
        let remote = self.picker.remote.as_mut().ok_or("No server is picked.")?;
        if remote.busy.contains_key(id) {
            return Err(format!("{id} is busy on {}", remote.name));
        }
        remote.busy.insert(id.to_owned(), op);
        let device = remote.id.clone();
        let request = match op {
            Op::Download => ModelsRequest::Download { part, file },
            Op::Delete => ModelsRequest::Delete { part, file },
        };
        let model = id.to_owned();
        self.notice = None;
        self.call(&device, request, move |reply| RemoteStep::Finished {
            id: model,
            op,
            result: reply.map(drop),
        });
        cx.notify();
        Ok(())
    }

    pub(super) fn remote_download(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.start(id, Op::Download, cx)
    }

    /// Deletes the files on the server. A server that ran this model for this computer goes
    /// back to the model this computer uses.
    pub(super) fn remote_delete(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.start(id, Op::Delete, cx)?;
        if self.remote_default().as_deref() == Some(id) {
            self.set_server_model(None)?;
        }
        Ok(())
    }

    /// Use: the server runs `id` for this computer from now on, and loads it now so the next
    /// dictation does not wait. Only a speech model the server has can be picked.
    pub(super) fn remote_select(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let index = self.index_or_err(id)?;
        let entry = &self.rows[index].entry;
        if entry.kind != ModelKind::Speech {
            return Err("Only a speech model can be picked here.".into());
        }
        let file = file(entry);
        self.set_server_model(Some(id.to_owned()))?;
        let device = self
            .remote()
            .map(|remote| remote.id.clone())
            .unwrap_or_default();
        self.call(
            &device,
            ModelsRequest::Load {
                part: Part::Speech,
                file,
                force: false,
            },
            |_| RemoteStep::Probed,
        );
        hook::record_event("models", &format!("remote use {id}"));
        cx.notify();
        Ok(())
    }

    fn set_server_model(&self, id: Option<String>) -> Result<(), String> {
        let remote = self.remote().ok_or("No server is picked.")?;
        let mut settings = self.storage.settings.remote();
        let device = settings
            .devices
            .iter_mut()
            .find(|device| device.device.id == remote.id)
            .ok_or("This device is no longer paired.")?;
        device.speech_model = id;
        self.storage
            .settings
            .set_remote(&settings)
            .map_err(|error| error.to_string())
    }

    pub fn add_device(&mut self, cx: &mut Context<Self>) {
        self.picker.menu = false;
        cx.emit(ModelsIntent::AddDevice);
        cx.notify();
    }
}
