//! What a paired server holds in memory (D-59), for its Details sheet: read every few seconds
//! while the sheet is open, with Load, Unload, and Load before you speak. Each request is one
//! connection on a thread of its own, so a 120 s load never blocks the window.

use super::{Devices, LatestRequest, Sheet};
use crate::hook;
use crate::remote_models::Server;
use futures::channel::oneshot;
use gpui_kit::{Context, Task};
use hushpen_core::remote::UnloadRule;
use hushpen_core::remote::manage::{HostStatus, ModelsReply, ModelsRequest, Part, RunOn};
use std::time::Duration;

/// How often the open sheet reads the memory of the server again.
const POLL: Duration = Duration::from_secs(3);
/// The idle time of a server whose Load before you speak goes off.
const OFF_IDLE: u32 = 15;

/// The memory of the server whose Details are open.
#[derive(Default)]
pub struct Memory {
    pub device: String,
    pub status: Option<HostStatus>,
    /// The last read failed, in words.
    pub error: Option<String>,
    /// The part a Load or Unload runs for, until the server answers.
    pub pending: Option<(Part, bool)>,
    /// Why the last Load, Unload, or switch change failed, until the next one.
    pub failed: Option<String>,
    /// A Run on or Threads change runs until the server has its models back.
    pub options_pending: bool,
    pub options_failed: Option<String>,
    action: LatestRequest,
    keep: LatestRequest,
    options: LatestRequest,
    revision: u64,
    poll: Option<Task<()>>,
}

impl Memory {
    fn begin(&mut self, request: &ModelsRequest) -> std::rc::Weak<()> {
        match request {
            ModelsRequest::Options { .. } => self.options.begin(),
            ModelsRequest::Keep { .. } => self.keep.begin(),
            // Cancel supersedes the load, even if the load answers first.
            _ => self.action.begin(),
        }
    }

    fn update_status(&mut self, mut status: HostStatus) {
        if self.options_pending
            && let Some(current) = &self.status
        {
            status.run_on = current.run_on;
            status.threads = current.threads;
        }
        self.status = Some(status);
        self.error = None;
    }
}

impl Devices {
    /// Starts to read the memory of server `id` while its Details stay open.
    pub(super) fn watch_memory(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.memory = Memory {
            device: id.clone(),
            ..Memory::default()
        };
        self.memory.poll = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some((server, revision))) = this.update(cx, |devices, _| {
                    let open = matches!(&devices.sheet, Some(Sheet::Detail(open)) if *open == id);
                    open.then(|| (Server::of(&devices.storage, &id), devices.memory.revision))
                }) else {
                    break;
                };
                let reply = ask(server, ModelsRequest::Status).await;
                if this
                    .update(cx, |devices, cx| {
                        // An action may have returned newer status during this poll.
                        if devices.memory.revision == revision {
                            devices.read_memory(&id, reply, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
        }));
    }

    fn read_memory(
        &mut self,
        id: &str,
        reply: Result<ModelsReply, String>,
        cx: &mut Context<Self>,
    ) {
        if self.memory.device != id {
            return;
        }
        match reply {
            Ok(ModelsReply::Status { status }) => self.memory.update_status(status),
            Ok(_) => {
                self.memory.error = Some("The server sent an answer this app does not know.".into())
            }
            Err(error) => self.memory.error = Some(error),
        }
        cx.notify();
    }

    /// Load (always forced: it ignores the 10% rule) or Unload of one part on server `id`.
    pub fn memory_action(&mut self, id: &str, part: Part, load: bool, cx: &mut Context<Self>) {
        if self.memory.pending.is_some() {
            return;
        }
        let request = if load {
            let Some(file) = self.memory_file(id, part) else {
                self.memory.failed = Some("Choose a model in Models first.".into());
                cx.notify();
                return;
            };
            ModelsRequest::Load {
                part,
                file,
                force: true,
            }
        } else {
            ModelsRequest::Unload { part }
        };
        self.memory.pending = Some((part, load));
        hook::record_event("devices", &format!("memory {part:?} load={load}"));
        self.send(id, request, cx);
    }

    /// Cancel of a load that runs: the server stops the load, and the part keeps the model it
    /// had before.
    pub fn memory_cancel(&mut self, id: &str, part: Part, cx: &mut Context<Self>) {
        self.memory.pending = Some((part, false));
        self.send(id, ModelsRequest::Cancel { part }, cx);
    }

    /// The file a Load sends: the one the server runs now, else the one this computer would
    /// send it.
    pub(super) fn memory_file(&self, id: &str, part: Part) -> Option<String> {
        let status = self.memory.status.as_ref();
        let running = status.and_then(|status| match part {
            Part::Speech => status.speech.file.clone(),
            Part::Cleanup => status.cleanup.file.clone(),
        });
        running.or_else(|| match part {
            Part::Speech => self.speech_file(id),
            Part::Cleanup => {
                let chosen = self
                    .storage
                    .settings
                    .get("cleanup.llm.modelId")
                    .and_then(|value| value.as_str().map(|id| id.trim().to_owned()))
                    .unwrap_or_default();
                hushpen_core::catalog::embedded()
                    .chosen_llm(&chosen)
                    .map(|entry| entry.files[0].file.clone())
            }
        })
    }

    /// The speech file this computer wants server `id` to run.
    fn speech_file(&self, id: &str) -> Option<String> {
        let values = self.storage.settings.values();
        self.device(id)
            .and_then(|device| crate::remote_models::speech_file(&values, device))
    }

    /// Load before you speak on server `id`. On keeps every model the server holds in memory;
    /// off goes back to unloading after 15 idle minutes. The server and this computer both
    /// keep the choice: the server preloads after a restart, and jobs send the matching rule.
    pub fn set_keep(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        let rule = if on {
            UnloadRule::KeepLoaded
        } else {
            UnloadRule::AfterIdle(OFF_IDLE)
        };
        if self.unload(id, rule, cx).is_err() {
            return;
        }
        hook::record_event("devices", &format!("keep {id} {on}"));
        let speech = self.speech_file(id);
        self.send(id, ModelsRequest::Keep { on, speech }, cx);
    }

    /// Run on and Threads of server `id`. The server keeps them, starts its models again on
    /// that device, and answers once they are back; the poll shows Loading meanwhile.
    pub fn set_options(
        &mut self,
        id: &str,
        run_on: RunOn,
        threads: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.memory.pending.is_some() || self.memory.options_pending {
            return;
        }
        if let Some(status) = self.memory.status.as_mut() {
            status.run_on = run_on;
            status.threads = threads;
        }
        self.memory.options_pending = true;
        self.memory.options_failed = None;
        hook::record_event(
            "devices",
            &format!("options {run_on:?} threads={threads:?}"),
        );
        self.send(id, ModelsRequest::Options { run_on, threads }, cx);
    }

    /// Try Again after a failed load: Load before you speak loads with no memory check.
    pub fn retry_keep(&mut self, id: &str, cx: &mut Context<Self>) {
        self.memory_action(id, Part::Speech, true, cx);
    }

    fn send(&mut self, id: &str, request: ModelsRequest, cx: &mut Context<Self>) {
        let server = Server::of(&self.storage, id);
        let options = matches!(request, ModelsRequest::Options { .. });
        let keep = matches!(request, ModelsRequest::Keep { .. });
        let current = self.memory.begin(&request);
        let id = id.to_owned();
        if !options {
            self.memory.failed = None;
        }
        cx.spawn(async move |this, cx| {
            let reply = ask(server, request).await;
            let _ = this.update(cx, |devices, cx| {
                if devices.memory.device != id || current.upgrade().is_none() {
                    return;
                }
                if options {
                    devices.memory.options_pending = false;
                } else if !keep {
                    devices.memory.pending = None;
                }
                match reply {
                    Ok(ModelsReply::Status { .. }) => {
                        devices.memory.revision += 1;
                        devices.read_memory(&id, reply, cx);
                    }
                    Ok(ModelsReply::Failed { detail: error }) | Err(error) => {
                        if options {
                            devices.memory.options_failed = Some(error);
                        } else {
                            devices.memory.failed = Some(error);
                        }
                        cx.notify();
                    }
                    Ok(_) => cx.notify(),
                }
            });
        })
        .detach();
        cx.notify();
    }
}

#[test]
fn cancel_and_retry_supersede_only_their_own_replies() {
    let mut memory = Memory::default();
    let part = Part::Speech;
    let load = ModelsRequest::Load {
        part,
        file: "speech.bin".into(),
        force: true,
    };
    let first = memory.begin(&load);
    let cancel = memory.begin(&ModelsRequest::Cancel { part });
    assert!(first.upgrade().is_none());
    let keep = memory.begin(&ModelsRequest::Keep {
        on: false,
        speech: None,
    });
    assert!(cancel.upgrade().is_some());
    let retry = memory.begin(&load);
    assert!(cancel.upgrade().is_none());
    assert!(keep.upgrade().is_some());
    assert!(retry.upgrade().is_some());
    drop(memory);
    assert!(retry.upgrade().is_none());
    assert!(keep.upgrade().is_none());
}

#[test]
fn polls_refresh_memory_without_replacing_pending_options() {
    use hushpen_core::remote::manage::{InMemory, MemoryState};

    let part = InMemory {
        file: None,
        state: MemoryState::NotLoaded,
        bytes: 0,
        need: 0,
        detail: None,
        runs_on: None,
    };
    let mut status = HostStatus {
        speech: part.clone(),
        cleanup: part,
        keep: false,
        total: 100,
        available: 20,
        gpus: vec![],
        run_on: RunOn::Cpu,
        threads: Some(2),
        cores: 4,
    };
    let mut memory = Memory {
        status: Some(status.clone()),
        options_pending: true,
        ..Memory::default()
    };
    status.run_on = RunOn::Auto;
    status.threads = None;
    status.available = 40;
    memory.update_status(status.clone());
    let shown = memory.status.as_ref().unwrap();
    assert_eq!((shown.run_on, shown.threads), (RunOn::Cpu, Some(2)));
    assert_eq!(shown.available, 40);
    memory.options_pending = false;
    memory.update_status(status.clone());
    assert_eq!(memory.status, Some(status));
}

/// Runs one request on a thread of its own and waits for it without blocking.
pub(super) async fn ask(
    server: Result<Server, String>,
    request: ModelsRequest,
) -> Result<ModelsReply, String> {
    let server = server?;
    // GPUI's deterministic test dispatcher cannot be woken from an OS thread.
    #[cfg(test)]
    if server.device.address.ends_with(".invalid:7342") {
        return super::tests::fixture_reply(request);
    }
    let (reply, answer) = oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("hushpen-server-models".into())
        .spawn(move || {
            let _ = reply.send(server.call(&request));
        });
    if spawned.is_err() {
        return Err("Could not start the request.".into());
    }
    answer
        .await
        .unwrap_or_else(|_| Err("The request stopped.".into()))
}
