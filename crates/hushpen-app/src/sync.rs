//! Sync of notes and history between the devices that hold one sync key. A paired server
//! passes the sealed pages along and cannot read them. Sync is on while this computer has a
//! key in its secrets: the first device makes the key, the others enter it.

pub mod panel;

use crate::controller::Controller;
use crate::hook;
use crate::net::sync::{Job, Problem, Report};
use crate::remote_jobs;
use crate::storage::Storage;
use futures::channel::oneshot;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle,
    Focusable as _, Task, Window,
};
use hushpen_core::sync::GroupKey;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How long after the app starts, or sync turns on, the first sync runs.
const SOON: Duration = Duration::from_secs(3);
/// How long after a note or a dictation changes here the next sync runs, so the edits of one
/// minute travel together.
const AFTER_CHANGE: Duration = Duration::from_secs(20);
/// How often a sync runs while nothing changes here, to get what the other devices wrote.
const EVERY: Duration = Duration::from_secs(5 * 60);

/// What a key that does not pass its check gets.
const BAD_KEY: &str = "That is not a sync key. Copy it again from the other device.";

/// Runs one sync and gives its report. The real one uses a thread; tests run it in place.
pub type Run = Rc<dyn Fn(Job) -> oneshot::Receiver<Report>>;

pub fn thread_runner() -> Run {
    Rc::new(|job| {
        let (done, report) = oneshot::channel();
        // A thread that does not start drops `done`, which the waiting side reports.
        let _ = std::thread::Builder::new()
            .name("hushpen-sync".into())
            .spawn(move || {
                let _ = done.send(crate::net::sync::run(job));
            });
        report
    })
}

/// Notes or dictations arrived from another device: the pages that list them read again.
pub struct Received;

impl EventEmitter<Received> for Sync {}

/// Ties sync to the dictations and notes of this computer: a new or changed one starts a sync
/// after a short wait, and the ones that arrive make the pages that list them read again.
pub fn follow(sync: &Entity<Sync>, controller: &Entity<Controller>, cx: &mut App) {
    let revisions =
        |controller: &Controller| (controller.history_revision(), controller.notes_revision());
    let seen = Rc::new(Cell::new(revisions(controller.read(cx))));
    let (watched, target) = (Rc::clone(&seen), sync.downgrade());
    cx.observe(controller, move |controller, cx| {
        let now = revisions(controller.read(cx));
        if watched.replace(now) != now {
            let _ = target.update(cx, |sync, cx| sync.local_changed(cx));
        }
    })
    .detach();
    let controller = controller.downgrade();
    cx.subscribe(sync, move |_, _: &Received, cx| {
        let _ = controller.update(cx, |controller, cx| {
            controller.history_changed(cx);
            controller.notes_changed(cx);
            // What sync wrote here is no change to send back.
            seen.set(revisions(controller));
        });
    })
    .detach();
}

/// What the status line of the Sync section says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    /// The last sync did not finish, in a way the person has to act on.
    pub failed: bool,
}

pub struct Focus {
    pub start: FocusHandle,
    pub enter: FocusHandle,
    pub join: FocusHandle,
    pub cancel: FocusHandle,
    pub now: FocusHandle,
    pub reveal: FocusHandle,
    pub copy: FocusHandle,
    pub stop: FocusHandle,
    pub confirm: FocusHandle,
    pub keep: FocusHandle,
}

pub struct Sync {
    storage: Rc<Storage>,
    run: Run,
    key: Option<GroupKey>,
    running: bool,
    /// Something changed here while a sync ran, so one more follows it.
    again: bool,
    last: Option<Report>,
    /// Why the last press did nothing, such as a mistyped key.
    notice: Option<String>,
    /// The key shows in full. It starts hidden, as a password does.
    revealed: bool,
    /// The field for the key of another device is open.
    entering: bool,
    /// Stop Syncing asks once before it removes the key.
    confirming: bool,
    code: Entity<InputState>,
    /// The timer of the next sync.
    wait: Option<Task<()>>,
    pub(crate) focus: Focus,
}

impl Sync {
    pub fn new(
        storage: Rc<Storage>,
        run: Run,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let code = cx.new(|cx| InputState::new(window, cx).placeholder("Sync key"));
        cx.subscribe_in(
            &code,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.join(window, cx),
                InputEvent::Change if this.notice.take().is_some() => cx.notify(),
                _ => {}
            },
        )
        .detach();
        let handle = |cx: &mut Context<Self>| cx.focus_handle().tab_stop(true);
        let focus = Focus {
            start: handle(cx),
            enter: handle(cx),
            join: handle(cx),
            cancel: handle(cx),
            now: handle(cx),
            reveal: handle(cx),
            copy: handle(cx),
            stop: handle(cx),
            confirm: handle(cx),
            keep: handle(cx),
        };
        let mut sync = Self {
            key: storage.secrets.sync_key(),
            storage,
            run,
            running: false,
            again: false,
            last: None,
            notice: None,
            revealed: false,
            entering: false,
            confirming: false,
            code,
            wait: None,
            focus,
        };
        if sync.key.is_some() {
            sync.schedule(SOON, cx);
        }
        sync
    }

    pub fn on(&self) -> bool {
        self.key.is_some()
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn entering(&self) -> bool {
        self.entering
    }

    pub fn confirming(&self) -> bool {
        self.confirming
    }

    pub fn revealed(&self) -> bool {
        self.revealed
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn last(&self) -> Option<&Report> {
        self.last.as_ref()
    }

    pub fn code_input(&self) -> &Entity<InputState> {
        &self.code
    }

    /// The key as the person copies it, or as many dots while it is hidden.
    pub fn shown_key(&self) -> Option<String> {
        let code = self.key.as_ref()?.code();
        Some(if self.revealed {
            code
        } else {
            code.chars()
                .map(|letter| if letter == '-' { '-' } else { '\u{2022}' })
                .collect()
        })
    }

    /// Makes a new key on this computer, the first device of a group.
    pub fn create(&mut self, cx: &mut Context<Self>) {
        if self.key.is_some() {
            return;
        }
        match GroupKey::generate() {
            Ok(key) => self.turn_on(key, cx),
            Err(_) => {
                self.notice = Some("This computer could not make a sync key. Try again.".into());
                cx.notify();
            }
        }
    }

    /// Opens the field for the key of a device that already syncs.
    pub fn enter_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.entering = true;
        self.notice = None;
        let field = self.code.read(cx).focus_handle(cx);
        window.focus(&field, cx);
        cx.notify();
    }

    pub fn cancel_entering(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.entering = false;
        self.notice = None;
        self.code
            .update(cx, |input, cx| input.set_value("", window, cx));
        window.focus(&self.focus.enter, cx);
        cx.notify();
    }

    /// Takes the key in the field. A key with a wrong character is refused before any sync.
    pub fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.key.is_some() {
            return;
        }
        let typed = self.code.read(cx).value().to_string();
        let Some(key) = GroupKey::parse(&typed) else {
            self.notice = Some(BAD_KEY.into());
            cx.notify();
            return;
        };
        self.code
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.turn_on(key, cx);
    }

    fn turn_on(&mut self, key: GroupKey, cx: &mut Context<Self>) {
        if let Err(error) = self.storage.secrets.set_sync_key(Some(&key)) {
            self.notice = Some(format!("The sync key could not be saved: {error}"));
            cx.notify();
            return;
        }
        hook::record_event("sync", "on");
        self.key = Some(key);
        self.entering = false;
        self.notice = None;
        self.last = None;
        self.start(cx);
        cx.notify();
    }

    pub fn toggle_reveal(&mut self, cx: &mut Context<Self>) {
        self.revealed = !self.revealed;
        cx.notify();
    }

    pub fn copy_key(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = &self.key {
            cx.write_to_clipboard(ClipboardItem::new_string(key.code()));
        }
    }

    /// Stop Syncing: the first press asks, the second removes the key.
    pub fn ask_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirming = true;
        window.focus(&self.focus.keep, cx);
        cx.notify();
    }

    pub fn keep_syncing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirming = false;
        window.focus(&self.focus.stop, cx);
        cx.notify();
    }

    /// Removes the key from this computer. Its notes and history stay, and so do the ones on
    /// the other devices.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.storage.secrets.set_sync_key(None) {
            self.notice = Some(format!("Sync could not be turned off: {error}"));
            cx.notify();
            return;
        }
        hook::record_event("sync", "off");
        self.key = None;
        self.wait = None;
        self.again = false;
        self.last = None;
        self.notice = None;
        self.revealed = false;
        self.confirming = false;
        cx.notify();
    }

    /// A note or a dictation changed on this computer.
    pub fn local_changed(&mut self, cx: &mut Context<Self>) {
        if self.key.is_none() {
            return;
        }
        if self.running {
            self.again = true;
        } else {
            self.schedule(AFTER_CHANGE, cx);
        }
    }

    fn schedule(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |sync, cx| sync.start(cx));
        }));
    }

    /// Syncs now with every paired server. While one runs, a second waits for it.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.key.clone() else {
            return;
        };
        if self.running {
            self.again = true;
            return;
        }
        let servers = self.storage.settings.remote().devices;
        // No history row may land in a data folder that is moving away.
        if servers.is_empty() || self.storage.moving.get() {
            self.schedule(EVERY, cx);
            cx.notify();
            return;
        }
        let identity = match remote_jobs::identity(&self.storage.secrets) {
            Ok(identity) => identity,
            Err(_) => {
                let local = Some("The device key could not be saved.".into());
                return self.finish(
                    Report {
                        local,
                        ..Report::default()
                    },
                    cx,
                );
            }
        };
        let work = (self.run)(Job {
            database: self.storage.data.database_path(),
            root: self.storage.data.root().to_owned(),
            key: key.clone(),
            identity,
            servers,
            router: Arc::clone(&self.storage.remote),
        });
        self.running = true;
        self.again = false;
        self.wait = None;
        cx.spawn(async move |this, cx| {
            let report = work.await.unwrap_or_else(|_| Report {
                local: Some("The sync could not start.".into()),
                ..Report::default()
            });
            let _ = this.update(cx, |sync, cx| {
                // Sync was turned off, or another key entered, while this one ran.
                if sync.key.as_ref() == Some(&key) {
                    sync.finish(report, cx);
                } else {
                    sync.running = false;
                    sync.start(cx);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn finish(&mut self, report: Report, cx: &mut Context<Self>) {
        self.running = false;
        if report.received > 0 {
            cx.emit(Received);
        }
        self.last = Some(report);
        if std::mem::take(&mut self.again) {
            self.schedule(AFTER_CHANGE, cx);
        } else {
            self.schedule(EVERY, cx);
        }
        cx.notify();
    }

    /// The line under "Sync notes and history" while sync is on.
    pub fn status(&self) -> Status {
        let plain = |text: &str| Status {
            text: text.to_owned(),
            failed: false,
        };
        if self.running {
            return plain("Syncing\u{2026}");
        }
        if self.storage.settings.remote().devices.is_empty() {
            return plain("Add a server under Your devices. It passes your notes between devices.");
        }
        let Some(report) = &self.last else {
            return plain("Not synced yet.");
        };
        if let Some(problem) = &report.local {
            return Status {
                text: format!("Sync stopped: {problem}"),
                failed: true,
            };
        }
        if let Some((server, problem)) = report.failed.first()
            && report.reached == 0
        {
            let (text, failed) = match problem {
                Problem::Unreachable => (
                    format!("{server} is not reachable. Sync runs again when it is."),
                    false,
                ),
                Problem::Outdated => (
                    format!("Update Hushpen on {server} to sync: add the server again."),
                    true,
                ),
                Problem::Full => (format!("{server} has no room left for sync data."), true),
                Problem::Other(text) => (format!("{server}: {text}"), true),
            };
            return Status { text, failed };
        }
        if report.unreadable > 0 {
            return Status {
                text: "Synced, but some sync data on the server is damaged and was skipped.".into(),
                failed: true,
            };
        }
        plain(
            match report.received {
                0 => "Up to date.".to_owned(),
                1 => "Up to date. 1 note or dictation arrived.".to_owned(),
                more => format!("Up to date. {more} notes and dictations arrived."),
            }
            .as_str(),
        )
    }

    /// `hookctl state` section `sync`. Never the key.
    pub fn state_json(&self) -> serde_json::Value {
        let status = self.status();
        serde_json::json!({
            "on": self.on(),
            "running": self.running,
            "entering": self.entering,
            "confirming": self.confirming,
            "revealed": self.revealed,
            "notice": self.notice,
            "status": self.on().then_some(status.text),
            "failed": self.on() && status.failed,
            "received": self.last.as_ref().map(|report| report.received),
            "sent": self.last.as_ref().map(|report| report.sent),
        })
    }
}

#[cfg(test)]
mod tests;
