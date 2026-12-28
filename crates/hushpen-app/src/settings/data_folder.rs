//! The data folder move: the state of the move, the folder pick, the copy, and the restart.

use super::Settings;
use crate::theme::{self, SECONDARY, StyledType, TOOLBAR_TITLE, space};
use crate::ui::{self, Kind};
use crate::{hook, motion};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use hushpen_core::error::DATA_FOLDER_MOVE_FAILED;
use hushpen_store::data_move::Progress;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// How often the sheet reads the progress of the copy.
const PROGRESS_TICK: Duration = Duration::from_millis(100);

/// Where a data folder move stands. The failure carries the code the UI and
/// the hook show, never the payload of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveState {
    Idle,
    Choosing,
    /// The files are copied on a background thread.
    Moving,
    Failed(&'static str),
    /// The move finished; the app restarts into the new folder.
    Restarting,
}

impl MoveState {
    pub fn key(&self) -> &'static str {
        match self {
            MoveState::Idle => "idle",
            MoveState::Choosing => "choosing",
            MoveState::Moving => "moving",
            MoveState::Failed(_) => "failed",
            MoveState::Restarting => "restarting",
        }
    }
}

impl Settings {
    /// The data folder row: the pick starts here. A running dictation keeps
    /// the button off so the move never copies a half-written recording.
    pub fn change_data_folder(&mut self, cx: &mut Context<Self>) {
        if self.move_state != MoveState::Idle || self.move_refused(cx) {
            return;
        }
        self.move_state = MoveState::Choosing;
        self.notice = None;
        cx.notify();
        cx.spawn(async move |me, cx| {
            let picked = pick_folder(cx).await;
            let _ = me.update(cx, |me, cx| me.finish_move(picked, cx));
        })
        .detach();
    }

    /// Whether a recording or a transcription is running. The notice says so.
    fn move_refused(&mut self, cx: &mut Context<Self>) -> bool {
        let reason = if self.mic.read(cx).state() == crate::mic::CaptureState::Listening {
            "The microphone is recording. Stop the dictation first."
        } else if self.in_flight.as_ref().is_some_and(|busy| busy(cx)) {
            "A transcription or a model download is running. Wait for it to finish, then move the folder."
        } else {
            return false;
        };
        self.notice = Some(reason.into());
        cx.notify();
        true
    }

    pub(super) fn finish_move(&mut self, picked: Option<PathBuf>, cx: &mut Context<Self>) {
        // A dictation may have started while the folder picker was open.
        let target = picked.filter(|_| !self.move_refused(cx));
        let Some(target) = target else {
            self.move_state = MoveState::Idle;
            cx.notify();
            return;
        };
        let current = self.storage.data.root().to_path_buf();
        let default = self.default_data_dir.clone();
        // What is only in memory, and the WAL, must be in the files before the copy reads them.
        if let Err(error) = self
            .storage
            .settings
            .flush()
            .and_then(|()| self.storage.database.checkpoint())
        {
            self.move_failed(&format!("the database could not settle: {error}"), cx);
            return;
        }
        if let Err(error) = self.freeze_writers(true) {
            self.move_failed(&format!("the database could not be paused: {error}"), cx);
            return;
        }
        let progress = Arc::new(Progress::default());
        self.move_progress = Arc::clone(&progress);
        self.move_state = MoveState::Moving;
        cx.notify();
        let copy = cx.background_executor().spawn({
            let (current, target, default) = (current.clone(), target.clone(), default.clone());
            async move {
                hushpen_store::data_move::move_data_watched(&current, &target, &default, &progress)
            }
        });
        cx.spawn(async move |me, cx| {
            while me
                .update(cx, |me, cx| {
                    cx.notify();
                    me.move_state == MoveState::Moving
                })
                .unwrap_or(false)
            {
                cx.background_executor().timer(PROGRESS_TICK).await;
            }
        })
        .detach();
        cx.spawn(async move |me, cx| {
            let moved = copy.await;
            let _ = me.update(cx, |me, cx| {
                me.moved(moved, &current, &target, &default, cx)
            });
        })
        .detach();
    }

    fn moved(
        &mut self,
        moved: hushpen_store::Result<hushpen_store::data_move::Report>,
        current: &std::path::Path,
        target: &std::path::Path,
        default: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        match moved {
            Ok(report) => {
                hook::record_event(
                    "settings",
                    &format!(
                        "data-folder moved to {} ({} files, {} bytes)",
                        target.display(),
                        report.files,
                        report.bytes
                    ),
                );
                // The writers stay paused: the app quits, and the old folder is gone.
                self.move_state = MoveState::Restarting;
                cx.notify();
                let restart = Rc::clone(&self.restart);
                if let Err(error) = restart(cx, current, target, default) {
                    let rollback =
                        hushpen_store::data_move::cancel_move_restart(current, target, default);
                    let reason = match rollback {
                        Ok(()) => format!("The restart could not start: {error}"),
                        Err(rollback) => format!(
                            "The restart could not start: {error}. The folder pointer could not be restored: {rollback}"
                        ),
                    };
                    let _ = self.freeze_writers(false);
                    self.move_failed(&reason, cx);
                }
            }
            Err(error) => {
                let _ = self.freeze_writers(false);
                if self.move_progress.cancel.load(Ordering::Relaxed) {
                    hook::record_event("settings", "data-folder move stopped");
                    self.move_state = MoveState::Idle;
                    self.notice =
                        Some("The move was stopped. Your data stays in the old folder.".into());
                    cx.notify();
                    return;
                }
                log::warn!("the data folder move failed: {error}");
                hook::record_event(
                    "settings",
                    &format!("data-folder failed {DATA_FOLDER_MOVE_FAILED}"),
                );
                self.move_failed(&error.to_string(), cx);
            }
        }
    }

    /// Pauses or resumes everything that writes to the data folder.
    fn freeze_writers(&self, on: bool) -> hushpen_store::Result<()> {
        self.storage.database.freeze(on)?;
        self.storage.settings.freeze(on);
        self.storage.moving.set(on);
        Ok(())
    }

    /// Stops a running copy. The old folder stays in use.
    pub fn stop_move(&mut self, cx: &mut Context<Self>) {
        self.move_progress.cancel.store(true, Ordering::Relaxed);
        cx.notify();
    }

    fn move_failed(&mut self, reason: &str, cx: &mut Context<Self>) {
        self.move_state = MoveState::Failed(DATA_FOLDER_MOVE_FAILED);
        self.notice = Some(format!(
            "The data folder could not be moved ({DATA_FOLDER_MOVE_FAILED}). {reason}"
        ));
        cx.notify();
    }

    pub fn move_state(&self) -> &MoveState {
        &self.move_state
    }
}

/// The sheet over the window while the folder moves, so nothing else is used meanwhile.
pub fn move_sheet(
    settings: &Entity<Settings>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let me = settings.read(cx);
    let restarting = match me.move_state {
        MoveState::Moving => false,
        MoveState::Restarting => true,
        _ => return None,
    };
    let total = me.move_progress.total.load(Ordering::Relaxed);
    let copied = me.move_progress.copied.load(Ordering::Relaxed).min(total);
    let stopping = me.move_progress.cancel.load(Ordering::Relaxed);
    let trap = me.move_focus[0].clone();
    let button_focus = me.move_focus[1].clone();
    let id = |name: &str| hook::id("move", name);
    let palette = theme::palette(cx);
    let arrival = motion::enter(id("sheet.arrival"), motion::BASE, window, cx);
    let scroll = ui::scroll_handle(id("sheet.place"), window, cx);
    let fraction = match total {
        0 => 0.0,
        total => copied as f32 / total as f32,
    };
    let line = if restarting {
        "Restarting Hushpen…".to_owned()
    } else {
        format!("{} of {} MB", copied / 1_000_000, total / 1_000_000)
    };
    let title = "Moving the data folder";
    let stop = {
        let settings = settings.clone();
        move |_: &mut Window, cx: &mut App| settings.update(cx, |me, cx| me.stop_move(cx))
    };
    let sheet = ui::Sheet {
        id: id("sheet"),
        scrim: id("sheet.scrim"),
        label: title.into(),
        header: div()
            .id(id("sheet.title"))
            .test_support()
            .role(Role::Heading)
            .aria_label(title)
            .text_token(TOOLBAR_TITLE)
            .text_color(palette.label)
            .truncate_tight()
            .child(title)
            .into_any_element(),
        body: vec![
            div()
                .flex()
                .flex_col()
                .gap(px(space::SM))
                .child(ui::track(palette, fraction))
                .child(
                    div()
                        .id(id("sheet.line"))
                        .test_support()
                        .aria_label(line.clone())
                        .text_token(SECONDARY)
                        .text_color(palette.label_secondary)
                        .child(line),
                )
                .into_any_element(),
        ],
        footer: div()
            .flex()
            .justify_end()
            .child(ui::button(
                palette,
                id("sheet.stop"),
                if stopping { "Stopping…" } else { "Stop" },
                Kind::Plain,
                Some(&button_focus),
                !stopping && !restarting,
                stop,
            ))
            .into_any_element(),
        scroll,
    };
    Some(ui::sheet(palette, sheet, &trap, arrival, |_, _, _| {}))
}

/// The folder for the move: the path the test hook queued, or the system's
/// folder picker.
async fn pick_folder(cx: &mut gpui_kit::AsyncApp) -> Option<PathBuf> {
    #[cfg(feature = "test-automation")]
    if let Some(paths) = hushpen_testhook::dialogs::take_answer() {
        return paths.into_iter().next();
    }
    let asked = cx.update(|cx| {
        cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        })
    });
    match asked.await {
        Ok(Ok(Some(mut paths))) if !paths.is_empty() => paths.pop(),
        _ => None,
    }
}

/// Hands the process to a fresh copy of itself, so the store, the database,
/// and the engine reopen on the new data folder. The helper waits for this
/// process to end before the new one binds the single-instance socket.
pub(super) fn restart_into(
    cx: &mut App,
    current: &std::path::Path,
    target: &std::path::Path,
    default: &std::path::Path,
) -> std::io::Result<()> {
    hushpen_platform::restart::after_exit(current, target, default)?;
    cx.quit();
    Ok(())
}
