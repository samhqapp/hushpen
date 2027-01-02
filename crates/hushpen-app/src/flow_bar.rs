//! The flow bar: a small always-on-top pill that shows the dictation state, starts, finishes,
//! and cancels a dictation with a click, and can be dragged. It shows only while a dictation
//! runs or a result or notice is up, unless the user asks for the idle pill.
//!
//! [`FlowBar`] is the model and the view. It never owns a window: a [`Host`] opens, moves, and
//! closes the native pop-up, and [`run`] feeds the host from the bar: every frame while the bar
//! moves, twenty times a second while it rests, and at once when the pipeline changes state.
//! While nothing can show (the bar gone and no window of the app in use) it sleeps until the
//! pipeline changes or a window comes into use ([`wake`]).

mod motion;
pub mod view;
mod window;
pub mod working;

use crate::ai_cleanup::Phase;
use crate::controller::{Controller, monotonic_ms};
use crate::hook;
use crate::meetings::Meetings;
use crate::mic::Mic;
use crate::native::native_handle;
use crate::storage::Storage;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::{Either, select};
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Context, Entity, Global, IntoElement, Pixels, Render, WeakEntity,
    Window, WindowTextSystem, point, px,
};
use hushpen_core::dictation::{AppEvent, State};
use hushpen_core::flow_bar::{
    Ask, BarState, Display, Drag, Input, Release, Spot, place, state_for,
};
use hushpen_core::onboarding::KeyGate;
use hushpen_core::os::Os;
use hushpen_platform::window::{Pointer, WindowHandle};
use motion::{Mode, Motion};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use view::Props;
use working::{Mix, Stage};

pub use window::PopUp;

const SPOT_KEY: &str = "overlay.customPos";
/// How often the bar reads the pipeline while it rests, and while it moves or a press is down.
const TICK: Duration = Duration::from_millis(50);
const FRAME: Duration = Duration::from_millis(16);
/// A reading that starts sooner than this never says that the voice is getting ready, so the
/// pill of a fast voice does not grow and shrink again at once.
const NAME_AFTER_MS: u64 = 400;
/// The screen when the display server will not say.
const FALLBACK_SCREEN: Screen = Screen {
    origin: (0.0, 0.0),
    size: (1280.0, 800.0),
};

/// One screen in logical pixels: its top left corner from the top left of the primary screen,
/// and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub origin: (f32, f32),
    pub size: (f32, f32),
}

/// What opens, moves, and closes the native window of the bar.
pub trait Host {
    /// The screen that holds the pointer, in logical pixels.
    fn screen(&self, cx: &App) -> Screen;
    /// Opens the window on first use, and plans the move and resize to `bounds`. The native
    /// call that moves the window is not made here but returned: AppKit reports a move or a
    /// resize while the call runs, and GPUI answers with an update of the App, which fails when
    /// the App is still borrowed (it logs `RefCell already borrowed` and loses the update).
    fn show(&mut self, bounds: Bounds<Pixels>, cx: &mut App) -> Option<Native>;
    /// Takes the window off the screen, or closes it. Like [`Self::show`], it returns the
    /// native call for after the App is free.
    fn hide(&mut self, cx: &mut App) -> Option<Native>;
    fn window(&self) -> Option<AnyWindowHandle>;
    /// Whether the window can be larger than the pill and keep the pill where it is.
    fn has_room(&self) -> bool {
        true
    }
}

/// Native window work that [`run`] does after the App is free again.
pub type Native = Box<dyn FnOnce()>;

pub type SharedHost = Rc<RefCell<Box<dyn Host>>>;

/// Opens History on the main window, on the transcript of a saved row when it gets one.
pub type OpenHistory = Rc<dyn Fn(Option<&str>, &mut App)>;

/// Opens the Models page on the main window.
pub type OpenModels = Rc<dyn Fn(&mut App)>;

type PointerSource = Rc<dyn Fn(WindowHandle) -> Option<Pointer>>;

#[derive(Debug, Clone, Copy)]
struct Work {
    stage: Stage,
    since: u64,
    /// What the wave showed when this stage began.
    from: Option<Mix>,
}

pub struct FlowBar {
    pub(crate) agent_prompt: bool,
    storage: Rc<Storage>,
    controller: Entity<Controller>,
    mic: Entity<Mic>,
    meetings: Option<Entity<Meetings>>,
    clock: Rc<dyn Fn() -> u64>,
    pointer: PointerSource,
    open_history: Option<OpenHistory>,
    open_models: Option<OpenModels>,
    /// Off in tests and with Reduce Motion: every change shows at once.
    animate: bool,
    motion: Motion,

    display: Display,
    /// What the processing pill waits for, since when, and the stage before it.
    work: Option<Work>,
    /// When the processing began, for the float of the wave.
    work_since: u64,
    /// Whether this listening run shows its words, read once as it starts, so its size holds.
    live: Option<bool>,
    /// The pointer is on the round button that the words can name, or on a reading.
    hover: bool,
    /// The result, the notice, or the offer that the cross closed. It stays closed until the bar
    /// has something else to say.
    dismissed: Option<(&'static str, String)>,
    /// The look the bar wanted last. A bar on its way out keeps it.
    target: Props,
    /// What the bar draws on this frame.
    props: Props,
    /// The last frame drawn showed nothing of the bar.
    painted_clear: bool,
    /// Measures the line of the pill, for its width.
    text: Option<WindowTextSystem>,
    visible: bool,
    origin: (f32, f32),
    /// The screen the bar is on. It is chosen when the bar appears or a dictation starts, so
    /// the bar does not jump to another screen in the middle of a dictation.
    screen: Screen,

    pressed: bool,
    drag: Drag,
    drag_anchor: (f32, f32),
    drag_origin: Option<(f32, f32)>,
    native: WindowHandle,
    /// Device pixels per logical pixel, for the pointer. X11 only.
    scale: f32,
    /// What [`Host::has_room`] says.
    room: bool,
}

impl FlowBar {
    pub fn new(storage: Rc<Storage>, controller: Entity<Controller>, mic: Entity<Mic>) -> Self {
        Self {
            agent_prompt: false,
            storage,
            controller,
            mic,
            meetings: None,
            clock: Rc::new(monotonic_ms),
            pointer: Rc::new(hushpen_platform::window::pointer),
            open_history: None,
            open_models: None,
            animate: true,
            motion: Motion::default(),
            display: Display::default(),
            work: None,
            work_since: 0,
            live: None,
            hover: false,
            dismissed: None,
            target: Props::new(BarState::Idle),
            props: Props::gone(),
            painted_clear: false,
            text: None,
            visible: false,
            origin: (0.0, 0.0),
            screen: FALLBACK_SCREEN,
            pressed: false,
            drag: Drag::default(),
            drag_anchor: (0.0, 0.0),
            drag_origin: None,
            native: WindowHandle::Other,
            scale: 1.0,
            room: true,
        }
    }

    /// Shows the offers and the recording of the meetings, and wakes the bar for them.
    pub fn attach_meetings(&mut self, meetings: Entity<Meetings>, cx: &mut Context<Self>) {
        cx.observe(&meetings, |bar, meetings, cx| {
            let refusal = meetings.update(cx, |meetings, _| meetings.take_refusal());
            if let Some(reason) = refusal {
                bar.display.refuse(reason, (bar.clock)());
            }
            wake(cx);
        })
        .detach();
        self.meetings = Some(meetings);
    }

    /// Whether the pill speaks of a call, which the others in a shared screen need not read.
    pub(crate) fn about_a_call(&self) -> bool {
        matches!(
            self.props.state,
            BarState::Ask(Ask::Record(_) | Ask::Recording { .. } | Ask::StillRecording)
        )
    }

    /// What "Open history" does: it gets the id of the saved row that the pill speaks of.
    pub fn on_open_history(&mut self, open: OpenHistory) {
        self.open_history = Some(open);
    }

    /// Shows the main window on Models, for a start that needs a speech model.
    pub fn on_open_models(&mut self, open: OpenModels) {
        self.open_models = Some(open);
    }

    pub fn props(&self) -> &Props {
        &self.props
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Where the bar is: the top left corner and the size, in logical pixels.
    pub fn frame(&self) -> ((f32, f32), (f32, f32)) {
        (self.origin, self.motion.size())
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// The last frame the window drew showed nothing of the bar, so the window can go without
    /// a flash and holds a clear frame for the next show.
    pub fn painted_clear(&self) -> bool {
        self.painted_clear
    }

    /// The bar moves on its own: it changes size, fades, or draws a live waveform or the
    /// processing wave. A still wave (Reduce Motion) needs no frames.
    fn needs_frames(&self) -> bool {
        self.animate
            && self.visible
            && (!self.motion.is_settled()
                || self.props.state == BarState::Listening
                || (self.props.state == BarState::Transcribing && !self.props.still))
    }

    fn flag(&self, key: &str, default: bool) -> bool {
        self.storage
            .settings
            .get(key)
            .and_then(|value| value.as_bool())
            .unwrap_or(default)
    }

    fn spot(&self) -> Spot {
        let custom = self.storage.settings.get(SPOT_KEY).and_then(|value| {
            Some((
                value.get("x")?.as_f64()? as f32,
                value.get("y")?.as_f64()? as f32,
            ))
        });
        let position = self
            .storage
            .settings
            .get("overlay.position")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        Spot::from_settings(&position, custom)
    }

    /// Reads the pipeline, the settings, and the pointer, and works out what to draw and where.
    /// `None` means the window should not exist.
    pub fn tick(&mut self, screen: Screen, cx: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let now = (self.clock)();
        let was_idle = self.props.state == BarState::Idle;
        // A bar that shows stays on its screen, but follows it to a new scale or resolution.
        if !self.visible || screen.origin == self.screen.origin {
            self.screen = screen;
        }
        self.follow_pointer(cx);

        let (mut shown, stage) = {
            let controller = self.controller.read(cx);
            // A clean-up of the selection has no session; the pill shows it as a cleanup.
            // A shortcut reading has no session either; the pill shows it from the press of the
            // shortcut to the last sound.
            let starting = controller.read_starting(cx);
            let reading = (starting || controller.reading(cx)) && controller.state() == State::Idle;
            let pipeline = if controller.tidying() {
                State::Cleaning
            } else if reading {
                State::Transcribing
            } else {
                controller.state()
            };
            let stage = if reading && starting {
                Stage::Starting
            } else if reading {
                Stage::Speaking
            } else if controller.ai_phase() == Some(Phase::Preparing) {
                Stage::Preparing
            } else if pipeline == State::Cleaning {
                Stage::Cleaning
            } else {
                Stage::Transcribing
            };
            let learn = controller.learn_offer();
            let ask = controller
                .note_ask()
                .or_else(|| self.meetings.as_ref()?.read(cx).ask());
            (
                state_for(
                    &mut self.display,
                    Input {
                        learn: learn.as_ref().map(|(word, added)| (word.as_str(), *added)),
                        ask,
                        pipeline,
                        failure: controller.failure_code(),
                        copied: controller.copied_only(),
                        undo: controller.undo_offered(),
                        recover: controller.recover_offered(),
                        flash: controller
                            .flash()
                            .map(|flash| (flash.seq, flash.message.as_str())),
                        row: controller.last_row_id(),
                    },
                    now,
                ),
                stage,
            )
        };
        if let Some(notice) = hushpen_core::remote::working_notice(
            shown.state,
            self.controller.read(cx).remote_notice().as_deref(),
        ) {
            shown.message = notice;
        }
        if self
            .dismissed
            .as_ref()
            .is_some_and(|(key, message)| *key == shown.state.key() && *message == shown.message)
        {
            shown.state = BarState::Idle;
            shown.message.clear();
        } else {
            self.dismissed = None;
        }
        let state = shown.state;
        let agent = self.agent_prompt && self.controller.read(cx).agent_listening();
        let live = if agent && state == BarState::Listening {
            shown.message = view::AGENT_LISTENING.into();
            false
        } else if state == BarState::Listening {
            *self
                .live
                .get_or_insert_with(|| self.controller.read(cx).live_words())
        } else {
            self.live = None;
            false
        };
        if state == BarState::Listening
            && !agent
            && let Some(text) = self.controller.read(cx).partial_text()
        {
            // Only the newest words fit. Bound the text shaped on every animation frame.
            shown.message =
                text[text.ceil_char_boundary(text.len().saturating_sub(256))..].to_owned();
        }
        if state == BarState::Transcribing {
            match self.work {
                Some(work) if work.stage == stage => {}
                Some(work) => {
                    self.work = Some(Work {
                        stage,
                        since: now,
                        from: Some(working::mix_at(
                            work.stage,
                            work.from,
                            now.saturating_sub(work.since),
                        )),
                    })
                }
                None => {
                    self.work_since = now;
                    self.work = Some(Work {
                        stage,
                        since: now,
                        from: None,
                    });
                }
            }
        } else {
            self.work = None;
        }
        if shown.message.is_empty()
            && self.work.is_some_and(|work| {
                work.stage == Stage::Starting && now.saturating_sub(work.since) >= NAME_AFTER_MS
            })
        {
            shown.message = view::STARTING_TEXT.to_owned();
        }
        let reading =
            state == BarState::Transcribing && matches!(stage, Stage::Starting | Stage::Speaking);
        if !matches!(
            state,
            BarState::Cancelled | BarState::Learn | BarState::Learned | BarState::Ask(_)
        ) && !state.is_failure()
            && !reading
        {
            self.hover = false;
        }
        let still = !(self.animate && !cx.reduce_motion());
        let mode = if !self.animate {
            Mode::Instant
        } else if cx.reduce_motion() {
            Mode::Crossfade
        } else {
            Mode::Full
        };

        // Words that were saved, not typed, and a recorded call never stay unsaid.
        let must_say = matches!(state, BarState::Ask(ask) if ask != Ask::KeepNote);
        let wanted = self.agent_prompt
            || (self.flag("overlay.enabled", true) || must_say)
                && (state != BarState::Idle
                    || self.pressed
                    || self.flag("overlay.idleVisible", false));
        if wanted && was_idle && state != BarState::Idle && !self.pressed {
            self.screen = screen;
        }
        // A bar on its way out keeps what it showed last: the idle pill must not flash up as
        // a result fades.
        let target = if wanted {
            let work = self.work.filter(|_| state == BarState::Transcribing);
            let mut target = Props {
                appearance: crate::theme::appearance(cx),
                state,
                progress: self.controller.read(cx).work_progress(),
                message: shown.message,
                open_history: shown.open_history,
                stage: work.map_or(Stage::Transcribing, |work| work.stage),
                from: work.and_then(|work| work.from),
                // A still wave keeps one frame, so the pill does not redraw on every tick.
                stage_ms: work
                    .filter(|_| !still)
                    .map_or(0, |work| now.saturating_sub(work.since)),
                work_ms: work
                    .filter(|_| !still)
                    .map_or(0, |_| now.saturating_sub(self.work_since)),
                still,
                hover: self.hover,
                live,
                ..Props::new(state)
            };
            let text = self
                .text
                .get_or_insert_with(|| WindowTextSystem::new(cx.text_system().clone()));
            view::measure(&mut target, text);
            self.target = target.clone();
            target
        } else {
            self.target.clone()
        };
        let wave = if target.state == BarState::Listening {
            view::wave_goal(&self.mic.read(cx).meter())
        } else {
            Vec::new()
        };
        let goal_size = view::size_of(&target);
        let mut props = self.motion.frame(now, target, wanted, &wave, mode);
        // A window that cannot be see-through has nothing to blur into: the pill only fades.
        let composited = composited(cx);
        if !composited {
            props.blur = 0.0;
        }
        props.room = composited && self.room;
        let around = view::margin(&props);
        let size = self.motion.size();
        if props != self.props {
            self.props = props;
            cx.notify();
        }

        self.visible = wanted || !self.motion.is_gone();
        // A gone bar is idle, so the state section and its change event do not keep reporting
        // a result or an expired offer, and it draws nothing, so a kept window holds a clear
        // frame.
        if !self.visible && self.props != Props::gone() {
            self.props = Props::gone();
            cx.notify();
        }
        // The spot comes from the goal size, so the bar grows and shrinks around a still
        // center and lands on the same pixels every time.
        let at = match self.drag_origin {
            Some(origin) => origin,
            None => {
                let (x, y) = place(self.screen.size, goal_size, self.spot());
                (
                    self.screen.origin.0 + x + (goal_size.0 - size.0) / 2.0,
                    self.screen.origin.1 + y + (goal_size.1 - size.1) / 2.0,
                )
            }
        };
        self.origin = at;
        self.visible.then(|| {
            Bounds::new(
                point(px(at.0 - around), px(at.1 - around)),
                gpui_kit::size(px(size.0 + 2.0 * around), px(size.1 + 2.0 * around)),
            )
        })
    }

    fn sample(&self) -> Option<(f32, f32, bool)> {
        let pointer = (self.pointer)(self.native)?;
        Some((pointer.x / self.scale, pointer.y / self.scale, pointer.left))
    }

    fn apply(&mut self, at: (f32, f32)) {
        if let Some(delta) = self.drag.moved(at) {
            let (width, height) = self.motion.size();
            let Screen { origin, size } = self.screen;
            let x = (self.drag_anchor.0 + delta.0)
                .clamp(origin.0, origin.0 + (size.0 - width).max(0.0));
            let y = (self.drag_anchor.1 + delta.1)
                .clamp(origin.1, origin.1 + (size.1 - height).max(0.0));
            self.drag_origin = Some((x, y));
        }
    }

    /// Moves the bar with the pointer while the button is down, and ends the press when the
    /// button came up without the window hearing it.
    fn follow_pointer(&mut self, cx: &mut Context<Self>) {
        if !self.pressed {
            return;
        }
        match self.sample() {
            Some((_, _, false)) => self.release(cx),
            Some((x, y, true)) => self.apply((x, y)),
            None => {}
        }
    }

    /// The left button went down on the bar. It becomes a click or a drag when it comes up.
    pub fn press(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.native = native_handle(window);
        self.scale = if Os::current() == Os::Linux {
            window.scale_factor()
        } else {
            1.0
        };
        self.press_at(cx);
    }

    fn press_at(&mut self, cx: &mut Context<Self>) {
        self.pressed = true;
        self.drag = Drag::default();
        self.drag_origin = None;
        if let Some((x, y, _)) = self.sample() {
            self.drag.press((x, y));
            self.drag_anchor = self.origin;
        }
        cx.notify();
    }

    /// The left button came up. A press that moved the bar saves the new position; any other
    /// press is a click.
    pub fn release(&mut self, cx: &mut Context<Self>) {
        if !self.pressed {
            return;
        }
        if let Some((x, y, _)) = self.sample() {
            self.apply((x, y));
        }
        self.pressed = false;
        let release = self.drag.release();
        self.drag = Drag::default();
        match release {
            Some(Release::Dragged) => self.finish_drag(cx),
            _ => self.click(cx),
        }
    }

    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        let Some(origin) = self.drag_origin.take() else {
            return;
        };
        let size = view::size_of(&self.props);
        // The spot is kept from the corner of the screen, so it holds on every screen.
        let local = (
            origin.0 - self.screen.origin.0,
            origin.1 - self.screen.origin.1,
        );
        let Spot::Custom { center_x, edge_y } = Spot::dragged(local, size, self.screen.size) else {
            return;
        };
        self.origin = origin;
        if let Err(error) = self
            .storage
            .settings
            .set_internal(SPOT_KEY, json!({"x": center_x, "y": edge_y}))
        {
            log::warn!("the flow bar position could not be saved: {error}");
        }
        hook::record_event("flowbar", &format!("moved {center_x:.0} {edge_y:.0}"));
        cx.notify();
    }

    fn click(&mut self, cx: &mut Context<Self>) {
        hook::record_event("flowbar", "click");
        self.toggle(cx);
    }

    /// Starts a dictation, or stops the one that runs: a click on the bar, or the tray entry. A
    /// start that preflight refuses shows its reason on the bar.
    ///
    /// Without a speech model the main window opens on Models too: the reason names that screen,
    /// and the bar can be off. Before the setup is finished the window opens on the setup.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        let refused = self.send(AppEvent::FlowBarClick, cx);
        if refused && self.controller.read(cx).gate() == KeyGate::Closed {
            crate::main_window::show(cx);
            return;
        }
        let blocker = self.controller.read(cx).blocker(cx);
        if refused
            && blocker.is_some_and(|blocker| blocker.models_link)
            && let Some(open) = self.open_models.clone()
        {
            // The main window reads state that this update holds, so it runs after the update.
            cx.defer(move |cx| open(cx));
        }
    }

    /// The tick: the words go in, as when the hold key comes up.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        hook::record_event("flowbar", "finish");
        if self.controller.read(cx).state() == State::Listening {
            self.send(AppEvent::FlowBarClick, cx);
        }
    }

    /// The cross of a dictation: the recording is thrown away, as with Esc. A cleanup of the
    /// selection has no dictation, so it stops on its own.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        hook::record_event("flowbar", "cancel");
        if self.controller.read(cx).tidying() {
            self.controller
                .update(cx, |controller, cx| controller.stop_tidying(cx));
            cx.notify();
            return;
        }
        self.send(AppEvent::Esc, cx);
    }

    /// The cross of a result, a notice, or an offer: the pill goes, and nothing else changes.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        hook::record_event("flowbar", "close");
        let Props { state, message, .. } = &self.target;
        self.dismissed = Some((state.key(), message.clone()));
        self.hover = false;
        if state.is_failure() {
            self.display.clear();
        }
        wake(cx);
        cx.notify();
    }

    /// Stop on the reading pill: the shortcut reading stops, as with Esc.
    pub fn stop_reading(&mut self, cx: &mut Context<Self>) {
        hook::record_event("flowbar", "stop reading");
        self.hover = false;
        self.controller
            .update(cx, |controller, cx| controller.stop_reading(cx));
        cx.notify();
    }

    /// Whether the controller refused the event; the bar shows why.
    fn send(&mut self, event: AppEvent, cx: &mut Context<Self>) -> bool {
        let result = self
            .controller
            .update(cx, |controller, cx| controller.dispatch(event, cx));
        let refused = result.is_err();
        if let Err(reason) = result {
            self.display.refuse(reason, (self.clock)());
        }
        cx.notify();
        refused
    }

    /// The clock: History opens on the dictation the pill speaks of. A refusal has no row there,
    /// so it opens the list.
    pub fn open_history(&mut self, cx: &mut Context<Self>) {
        let id = self
            .controller
            .read(cx)
            .last_row_id()
            .filter(|_| self.target.open_history || self.target.state == BarState::Result)
            .map(str::to_owned);
        hook::record_event("flowbar", "open history");
        self.display.clear();
        if let Some(open) = self.open_history.clone() {
            // The main window reads state that this update holds, so it runs after the update.
            cx.defer(move |cx| open(id.as_deref(), cx));
        }
        cx.notify();
    }

    /// The Recover button after a cancel: the cancelled dictation goes on as if it had been
    /// finished. A refusal shows on the bar like a refused start.
    pub fn press_recover(&mut self, cx: &mut Context<Self>) {
        if let Err(reason) = self.recover_dictation(cx) {
            self.display.refuse(reason, (self.clock)());
        }
        cx.notify();
    }

    /// The same without a notice on the bar, for the test hook.
    pub fn recover_dictation(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        hook::record_event("flowbar", "recover");
        self.controller
            .update(cx, |controller, cx| controller.recover(cx))
    }

    /// The pointer came onto or left a round button that the words name, or a reading. The next
    /// tick starts the change, and it comes at once.
    pub fn hover_button(&mut self, inside: bool, cx: &mut Context<Self>) {
        if self.hover != inside {
            self.hover = inside;
            wake(cx);
        }
    }

    /// The "Undo paste" button: the app's undo key, then the rule text. A refusal shows on
    /// the bar like a refused start.
    pub fn press_undo(&mut self, cx: &mut Context<Self>) {
        if let Err(reason) = self.undo_cleanup(cx) {
            self.display.refuse(reason, (self.clock)());
        }
        cx.notify();
    }

    /// The same without a notice on the bar, for the test hook.
    pub fn undo_cleanup(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        hook::record_event("flowbar", "undo cleanup");
        self.controller
            .update(cx, |controller, cx| controller.undo_cleanup(cx))
    }

    /// Add on the pill that asks to learn a fixed word, or Undo once it was added. A refusal
    /// shows on the bar like a refused start.
    pub fn press_learn(&mut self, undo: bool, cx: &mut Context<Self>) {
        hook::record_event("flowbar", if undo { "learn undo" } else { "learn add" });
        let pressed = self.controller.update(cx, |controller, cx| {
            if undo {
                controller.undo_added(cx)
            } else {
                controller.add_offered(cx)
            }
        });
        if let Err(reason) = pressed {
            self.display.refuse(reason, (self.clock)());
        }
        cx.notify();
    }

    /// The buttons of a note or a meeting: `yes` is the right one. A refusal shows on the bar
    /// like a refused start.
    pub fn answer(&mut self, ask: Ask, yes: bool, cx: &mut Context<Self>) {
        hook::record_event(
            "flowbar",
            &format!("{} {}", ask.key(), if yes { "yes" } else { "no" }),
        );
        let answered = match ask {
            Ask::NoteSaved | Ask::KeepNote | Ask::NoteKept => {
                // A second click can arrive before Keep redraws as Undo.
                if !yes || self.controller.read(cx).note_ask() != Some(ask) {
                    return;
                }
                self.controller
                    .update(cx, |controller, cx| controller.answer_note(cx))
            }
            Ask::Record(_) | Ask::Recording { .. } | Ask::StillRecording => {
                if let Some(meetings) = &self.meetings {
                    meetings.update(cx, |meetings, cx| meetings.answer(ask, yes, cx));
                }
                Ok(())
            }
        };
        if let Err(reason) = answered {
            self.display.refuse(reason, (self.clock)());
        }
        cx.notify();
    }

    /// `hookctl state` section `overlay`.
    pub fn state_json(&self) -> Value {
        let ((x, y), (width, height)) = self.frame();
        json!({
            "state": self.props.state.key(),
            "visible": self.visible,
            "bounds": {"x": x, "y": y, "width": width, "height": height},
            "settled": self.motion.is_settled(),
            "message": self.props.message,
            "open_history": self.props.open_history,
            "dragging": self.drag.is_dragging(),
            "position": self.storage.settings.get("overlay.position"),
            "custom_position": self.storage.settings.get(SPOT_KEY),
        })
    }
}

impl Render for FlowBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.painted_clear = self.props.presence <= 0.0;
        view::content(&self.props, Some(&cx.entity()), composited(cx))
    }
}

/// Whether the window of the bar can be see-through.
fn composited(cx: &App) -> bool {
    Os::current()
        .capabilities(false, crate::theme::chrome::compositor(cx))
        .overlay_translucent
}

/// Keeps `host` in step with `bar` for as long as the app runs. Returns the host, which the
/// test hook reads the window from.
pub fn run(cx: &mut App, bar: Entity<FlowBar>, host: Box<dyn Host>) -> SharedHost {
    let host: SharedHost = Rc::new(RefCell::new(host));
    let driver = Rc::clone(&host);
    let mut woken = wake_on_pipeline_change(cx, &bar.read(cx).controller.clone());
    // The task lives until the app is dropped, so it holds the bar weakly: a strong handle would
    // outlive the entity map and fail the leak check when the app quits.
    let bar = bar.downgrade();
    cx.spawn(async move |cx| {
        let mut wakes = true;
        loop {
            let step = cx.update(|cx| drive(cx, &driver, &bar));
            let Some((wait, native)) = step else { break };
            if let Some(native) = native {
                native();
            }
            let Some(wait) = wait else {
                // Asleep: only a pipeline change or a window coming into use goes on.
                if wakes && woken.next().await.is_none() {
                    wakes = false;
                }
                if !wakes {
                    cx.background_executor().timer(TICK).await;
                }
                while woken.try_recv().is_ok() {}
                continue;
            };
            let timer = cx.background_executor().timer(wait);
            if wakes {
                if let Either::Right((None, _)) = select(timer, woken.next()).await {
                    wakes = false;
                }
                while woken.try_recv().is_ok() {}
            } else {
                timer.await;
            }
        }
    })
    .detach();
    host
}

/// The way into a sleeping run loop from outside the pipeline.
struct Waker(UnboundedSender<()>);

impl Global for Waker {}

/// A window of the app came into use: a sleeping bar loop ticks again, so settings and the
/// pointer are read while the user works in the app.
pub fn wake(cx: &App) {
    if let Some(waker) = cx.try_global::<Waker>() {
        let _ = waker.0.unbounded_send(());
    }
}

/// Whether the loop can sleep with no timer: the bar is gone and no press holds it, and no
/// window of the app is in use, so only a pipeline change can bring the bar up.
fn sleeps(bar_gone: bool, pressed: bool, window_in_use: bool) -> bool {
    bar_gone && !pressed && !window_in_use
}

/// Wakes the run loop when the pipeline changes what the bar shows, so a new dictation shows the
/// bar on the next frame and not on the next tick, up to 50 ms later, and a sleeping loop starts.
fn wake_on_pipeline_change(cx: &mut App, controller: &Entity<Controller>) -> UnboundedReceiver<()> {
    let (wake, woken) = unbounded();
    cx.set_global(Waker(wake.clone()));
    // Shortcut reading and selection cleanup have no pipeline state of their own.
    // Both need to wake the loop even while the pipeline stays idle.
    let key = |controller: &Controller, cx: &App| {
        (
            controller.state(),
            controller.reading(cx) || controller.read_starting(cx),
            controller.tidying(),
            controller.flash().map(|flash| flash.seq),
            controller.failure_code(),
            controller.copied_only(),
            controller.undo_offered(),
            controller.recover_offered(),
            controller.learn_offer(),
            controller.note_ask(),
        )
    };
    let mut seen = key(controller.read(cx), cx);
    cx.observe(controller, move |controller, cx| {
        let now = key(controller.read(cx), cx);
        if now != seen {
            seen = now;
            let _ = wake.unbounded_send(());
        }
    })
    .detach();
    woken
}

/// One tick: reads the bar and opens, plans, or closes the window. Returns how long to wait
/// (`None`: sleep until woken) and the native work to do once the App is no longer borrowed, or
/// `None` when the bar entity is gone.
fn drive(
    cx: &mut App,
    driver: &SharedHost,
    bar: &WeakEntity<FlowBar>,
) -> Option<(Option<Duration>, Option<Native>)> {
    let screen = driver.borrow().screen(cx);
    let room = driver.borrow().has_room();
    let Ok((plan, fast, pressed)) = bar.update(cx, |bar, cx| {
        bar.room = room;
        let plan = bar.tick(screen, cx);
        (
            plan,
            bar.is_pressed() || bar.needs_frames(),
            bar.is_pressed(),
        )
    }) else {
        return None;
    };
    let native = match plan {
        Some(bounds) => driver.borrow_mut().show(bounds, cx),
        None => driver.borrow_mut().hide(cx),
    };
    // A kept window can take a few ticks to leave the screen, so the loop sleeps once it left.
    let gone = plan.is_none() && driver.borrow().window().is_none();
    let asleep = sleeps(gone, pressed, crate::mic::window_in_use(cx));
    let wait = if fast { FRAME } else { TICK };
    Some(((!asleep).then_some(wait), native))
}

#[cfg(test)]
mod tests;
