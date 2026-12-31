//! In use: the group at the top of the Models view. It names the speech model your shortcut
//! runs right now and where (this computer, or the first ready server of the speech route),
//! what runs it (GPU or CPU, threads), the memory it holds since it loaded (now, lowest,
//! highest, average), and when it leaves memory. The local rule is the `engine.idlePolicy` and
//! `engine.idleMinutes` settings, changed here too; a server shows its own unload rule.

use super::Models;
use super::panel::format_size;
use super::remote::RemoteStep;
use crate::controller::monotonic_ms;
use crate::hook;
use crate::theme::{Palette, size, space};
use crate::ui;
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Role, StatefulInteractiveElement, Styled, div, px, svg,
};
use hushpen_core::idle::{IdleAction, Policy};
use hushpen_core::remote::ModelKind;
use hushpen_core::remote::manage::{HostStatus, MemoryState, ModelsReply, ModelsRequest};
use hushpen_core::remote::{self, Choice, THIS_COMPUTER, UnloadRule};
use hushpen_store::settings::{RemoteDevice, SettingsStore};
use serde_json::json;
use std::time::{Duration, Instant};

const EXPANDED: &str = "ui.modelsInUseExpanded";

/// How often the memory of the loaded model is read while the view shows.
pub(super) const SAMPLE: Duration = Duration::from_secs(5);
/// A server is asked for its memory, and the speech route probed, this often while the view shows.
const ASK_SERVER: Duration = Duration::from_secs(20);
/// The idle times the − and + buttons step through, in minutes; the setting takes 5 to 60.
const MINUTES: [u64; 7] = [5, 10, 15, 20, 30, 45, 60];
/// Probes in a row that may miss the server before the group stops naming it.
const MISSES: u8 = 2;

/// The server the shortcut ran on at the last probe that found one, kept through one missed
/// probe, so a single lost answer does not swap the rows for "No device is ready".
#[derive(Debug)]
struct Grace<T> {
    last: Option<T>,
    misses: u8,
}

impl<T> Default for Grace<T> {
    fn default() -> Self {
        Self {
            last: None,
            misses: 0,
        }
    }
}

impl<T: Clone> Grace<T> {
    /// A probe found a ready device: the server `Some`, or this computer.
    fn found(&mut self, server: Option<T>) {
        self.last = server;
        self.misses = 0;
    }

    /// A probe found no ready device.
    fn missed(&mut self) {
        self.misses = self.misses.saturating_add(1);
    }

    /// The server to keep showing while none is ready, and whether it answered the last probe.
    fn held(&self) -> Option<(T, bool)> {
        self.last
            .clone()
            .filter(|_| self.misses < MISSES)
            .map(|server| (server, self.misses == 0))
    }
}

/// The memory of one load, from the readings since it loaded. A new load starts over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Memory {
    key: String,
    pub now: u64,
    pub min: u64,
    pub max: u64,
    sum: u128,
    count: u64,
}

impl Memory {
    /// Adds a reading of `bytes` for the load `key`, such as the process id and model file.
    pub fn record(&mut self, key: &str, bytes: u64) {
        if self.key != key {
            *self = Self {
                key: key.to_owned(),
                ..Self::default()
            };
        }
        if bytes == 0 {
            return;
        }
        self.now = bytes;
        self.min = if self.count == 0 {
            bytes
        } else {
            self.min.min(bytes)
        };
        self.max = self.max.max(bytes);
        self.sum += u128::from(bytes);
        self.count += 1;
    }

    pub fn average(&self) -> u64 {
        if self.count == 0 {
            0
        } else {
            u64::try_from(self.sum / u128::from(self.count)).unwrap_or(u64::MAX)
        }
    }

    fn loaded_text(&self) -> String {
        self.text()
            .map_or_else(|| "Loaded".to_owned(), |text| format!("Loaded · {text}"))
    }

    fn text(&self) -> Option<String> {
        (self.count > 0).then(|| {
            format!(
                "{} now · lowest {} · highest {} · average {}",
                format_size(self.now),
                format_size(self.min),
                format_size(self.max),
                format_size(self.average())
            )
        })
    }
}

/// What the view keeps between samples.
pub(super) struct InUse {
    local: Memory,
    server: Memory,
    /// The last answer of the server that would run the shortcut.
    host: Option<(String, HostStatus)>,
    asked: Option<Instant>,
    probed: bool,
    /// A server answered a status request, with a status or an error. Until then Memory reads
    /// "Checking…", not "Not available".
    status_answered: bool,
    /// When the view last drew; the samples run only while it shows.
    pub(super) drawn: std::cell::Cell<Option<Instant>>,
    /// Keep loaded or Unload, then − and +.
    pub(super) focus: [FocusHandle; 3],
    /// The samples run only while the group is open.
    pub(super) expanded: bool,
    grace: Grace<RemoteDevice>,
}

impl InUse {
    pub(super) fn new(settings: &SettingsStore, cx: &mut App) -> Self {
        Self {
            local: Memory::default(),
            server: Memory::default(),
            host: None,
            asked: None,
            probed: false,
            status_answered: false,
            drawn: std::cell::Cell::new(None),
            expanded: settings.get(EXPANDED) == Some(json!(true)),
            grace: Grace::default(),
            focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
        }
    }
}

/// Where the shortcut runs if you press it now.
enum Target {
    Local,
    Endpoint(hushpen_store::settings::RemoteEndpoint),
    Server(RemoteDevice),
    Nothing,
}

/// Where speech is written down now, for the card at the top of the page. A model of another
/// computer or service has its own name there, or `None` when it runs the one chosen here.
pub(super) enum Place {
    Local,
    Server { name: String, model: Option<String> },
    Endpoint { name: String, model: Option<String> },
    Nothing,
}

impl Models {
    pub(super) fn speech_place(&self) -> Place {
        match self.shown_target().0 {
            Target::Local => Place::Local,
            Target::Endpoint(endpoint) => Place::Endpoint {
                name: endpoint.name,
                model: endpoint.speech_model,
            },
            Target::Server(device) => Place::Server {
                name: device.device.name,
                model: device.speech_model,
            },
            Target::Nothing => Place::Nothing,
        }
    }

    /// The online service that cleans the text now, and its model.
    pub(super) fn online_cleanup(&self) -> Option<(String, Option<String>)> {
        if !self.cleanup_on() || !crate::ai_cleanup::uses_endpoint(&self.storage) {
            return None;
        }
        let remote = self.storage.settings.remote();
        if remote.routes_online_cleanup()
            && let Some(first) = remote.routes.cleanup.first()
            && let Some(endpoint) = remote.endpoints.iter().find(|e| &e.id == first)
        {
            return Some((endpoint.name.clone(), endpoint.cleanup_model.clone()));
        }
        let model = self
            .storage
            .settings
            .get("cleanup.llm.endpointModel")
            .and_then(|value| value.as_str().map(|model| model.trim().to_owned()))
            .filter(|model| !model.is_empty());
        Some(("your online service".to_owned(), model))
    }

    /// The paired server that cleans the text now.
    pub(super) fn cleanup_server(&self) -> Option<String> {
        let settings = self.storage.settings.remote();
        let route = settings.route(ModelKind::Cleanup);
        let health = self.storage.remote.snapshot();
        let Choice::Device(id) = remote::pick(&route, &health, monotonic_ms()) else {
            return None;
        };
        settings
            .devices
            .into_iter()
            .find(|device| device.device.id == id)
            .map(|device| device.device.name)
    }

    fn target(&self) -> Target {
        let settings = self.storage.settings.remote();
        let route = settings.route(ModelKind::Speech);
        let health = self.storage.remote.snapshot();
        match remote::pick(&route, &health, monotonic_ms()) {
            Choice::Device(id) if id == THIS_COMPUTER => Target::Local,
            Choice::Device(id)
                if let Some(endpoint) = settings.endpoints.iter().find(|e| e.id == id) =>
            {
                Target::Endpoint(endpoint.clone())
            }
            Choice::Device(id) => settings
                .devices
                .into_iter()
                .find(|device| device.device.id == id)
                .map_or(Target::Nothing, Target::Server),
            Choice::Refuse(_) => Target::Nothing,
        }
    }

    /// What the group names: the [`target`](Self::target), or while none is ready the server
    /// that was, until [`MISSES`] probes in a row miss it. The flag says it answered last time.
    pub(super) fn shows_local_memory_controls(&self) -> bool {
        self.in_use.expanded && matches!(self.shown_target(), (Target::Local, _))
    }

    fn shown_target(&self) -> (Target, bool) {
        match self.target() {
            Target::Nothing => match self.in_use.grace.held() {
                Some((device, answered)) => (Target::Server(device), answered),
                None => (Target::Nothing, true),
            },
            target => (target, true),
        }
    }

    /// A probe of the speech route finished.
    pub(super) fn in_use_probed(&mut self) {
        self.in_use.probed = true;
        match self.target() {
            Target::Local | Target::Endpoint(_) => self.in_use.grace.found(None),
            Target::Server(device) => {
                if self.in_use.expanded {
                    self.call(&device.device.id, ModelsRequest::Status, |reply| {
                        RemoteStep::HostStatus(Box::new(reply.and_then(|reply| match reply {
                            ModelsReply::Status { status } => Ok(status),
                            _ => Err("The server sent an answer this app does not know.".into()),
                        })))
                    });
                }
                self.in_use.grace.found(Some(device));
            }
            Target::Nothing => self.in_use.grace.missed(),
        }
    }

    /// Opens or folds the group. Opening samples at once, so the rows fill without a wait.
    pub fn toggle_in_use(&mut self, cx: &mut Context<Self>) {
        let expanded = !self.in_use.expanded;
        self.in_use.expanded = expanded;
        if let Err(error) = self
            .storage
            .settings
            .set_internal_later(EXPANDED, json!(expanded))
        {
            log::warn!("MODELS_IN_USE could not save {EXPANDED}: {error}");
        }
        hook::record_event("models", &format!("inUse expanded {expanded}"));
        if expanded {
            self.in_use.drawn.set(Some(Instant::now()));
            self.sample_in_use(cx);
        }
        cx.notify();
    }

    /// One sample: the memory of the local model, and every [`ASK_SERVER`] a probe of the speech
    /// route and the memory of the server that would run. Nothing runs while the view is hidden.
    pub(super) fn sample_in_use(&mut self, cx: &mut Context<Self>) {
        let shown = self
            .in_use
            .drawn
            .get()
            .is_some_and(|at| at.elapsed() < SAMPLE * 2);
        if !shown {
            return;
        }
        if let Some(engine) = &self.engine {
            let status = engine.status();
            let bytes = status
                .pid
                .and_then(hushpen_core::memory::resident)
                .unwrap_or(0);
            let key = format!("{:?} {:?}", status.pid, status.model);
            self.in_use.local.record(&key, bytes);
        }
        let due = self
            .in_use
            .asked
            .is_none_or(|at| at.elapsed() >= ASK_SERVER);
        let settings = self.storage.settings.remote();
        if due && settings.enabled && !settings.devices.is_empty() {
            self.in_use.asked = Some(Instant::now());
            self.probe_servers();
        }
        cx.notify();
    }

    pub(super) fn host_status(&mut self, device: String, status: Result<HostStatus, String>) {
        if !matches!(self.shown_target(), (Target::Server(current), _) if current.device.id == device)
        {
            return;
        }
        self.in_use.status_answered = true;
        match status {
            Ok(status) => {
                let key = format!("{device} {:?}", status.speech.file);
                let bytes = if status.speech.state == MemoryState::Loaded {
                    status.speech.bytes
                } else {
                    0
                };
                self.in_use.server.record(&key, bytes);
                self.in_use.host = Some((device, status));
            }
            Err(detail) => {
                log::info!("MODELS_IN_USE status {device}: {detail}");
                self.in_use.host = None;
            }
        }
    }

    /// Keep loaded (`keep`) or the unload rule of this system (`unload`, or `pageout` where it
    /// can), the same setting as Load before you speak.
    pub fn set_idle_policy(&mut self, policy: &str, cx: &mut Context<Self>) {
        self.set_engine("engine.idlePolicy", json!(policy), cx);
    }

    /// Steps the idle time to the next or the previous choice of [`MINUTES`].
    pub fn step_idle_minutes(&mut self, up: bool, cx: &mut Context<Self>) {
        let now = idle_minutes(&self.storage.settings.values());
        let next = if up {
            MINUTES.iter().copied().find(|minutes| *minutes > now)
        } else {
            MINUTES.iter().rev().copied().find(|minutes| *minutes < now)
        };
        if let Some(minutes) = next {
            self.set_engine("engine.idleMinutes", json!(minutes), cx);
        }
    }

    fn set_engine(&mut self, key: &str, value: serde_json::Value, cx: &mut Context<Self>) {
        if let Err(error) = self.storage.settings.set(key, value.clone()) {
            log::warn!("MODELS_IN_USE could not save {key}: {error}");
            return;
        }
        hook::record_event("models", &format!("set {key} {value}"));
        self.load_active();
        cx.notify();
    }
}

fn idle_minutes(values: &serde_json::Map<String, serde_json::Value>) -> u64 {
    values
        .get("engine.idleMinutes")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(15)
}

fn minutes(count: u64) -> String {
    if count == 1 {
        "1 minute".to_owned()
    } else {
        format!("{count} minutes")
    }
}

/// The catalog name of a speech file, or the file itself.
fn speech_name(file: &str) -> String {
    hushpen_core::catalog::embedded()
        .whisper
        .iter()
        .find(|entry| entry.files.first().is_some_and(|first| first.file == file))
        .map_or_else(|| file.to_owned(), |entry| entry.name.clone())
}

fn fact(palette: Palette, part: &str, title: &str, value: Option<String>) -> AnyElement {
    fact_with(palette, part, title, value, None)
}

fn fact_with(
    palette: Palette,
    part: &str,
    title: &str,
    value: Option<String>,
    trailing: Option<AnyElement>,
) -> AnyElement {
    ui::fact_row(
        palette,
        hook::id("models", &format!("inUse.{part}")),
        hook::id("models", &format!("inUse.{part}.value")),
        title,
        value,
        trailing,
    )
}

/// The In use group. It shows for every pick of the device menu: what the shortcut runs does
/// not depend on whose list you browse.
#[derive(IntoElement)]
pub(super) struct Disclosure(pub Palette, pub Entity<Models>);

impl gpui_kit::RenderOnce for Disclosure {
    fn render(self, window: &mut gpui_kit::Window, cx: &mut App) -> impl IntoElement {
        let in_use = &self.1.read(cx).in_use;
        let expanded = in_use.expanded;
        // The view just came into sight: sample now, not at the next tick up to SAMPLE away.
        if expanded
            && in_use
                .drawn
                .get()
                .is_none_or(|at| at.elapsed() >= SAMPLE * 2)
        {
            in_use.drawn.set(Some(Instant::now()));
            let models = self.1.clone();
            window.defer(cx, move |_, cx| {
                models.update(cx, |models, cx| models.sample_in_use(cx));
            });
        }
        let at = crate::motion::toward(
            "models.inUse.disclosure",
            f32::from(expanded),
            crate::motion::BASE,
            window,
            cx,
        );
        group(self.0, &self.1, at, cx)
    }
}

fn group(palette: Palette, models: &Entity<Models>, at: f32, cx: &App) -> AnyElement {
    let state = models.read(cx);
    let expanded = state.in_use.expanded;
    let section = div()
        .flex()
        .flex_col()
        .gap(px((space::XS + space::XXS) * at))
        .w_full()
        .child(heading(palette, models, expanded, at));
    if at == 0.0 {
        return section.into_any_element();
    }
    state.in_use.drawn.set(Some(Instant::now()));
    let values = state.storage.settings.values();
    // Always the same four rows, so the page under the group does not jump as servers come
    // and go; a row with nothing to say reads "Not available".
    let rows = match state.shown_target() {
        (Target::Local, _) => local_rows(palette, models, state, &values),
        (Target::Endpoint(endpoint), _) => vec![
            fact(palette, "model", "Model", endpoint.speech_model),
            fact(palette, "runsOn", "Runs on", Some(endpoint.name)),
            fact(palette, "memory", "Memory", None),
            fact(palette, "rule", "Stays in memory", None),
        ],
        (Target::Server(device), answered) => {
            let details = open_devices(palette, models, Some(device.device.id.clone()), state);
            server_rows(palette, state, &device, answered, details)
        }
        (Target::Nothing, _) => {
            let settings = state.storage.settings.remote();
            let route = settings.route(ModelKind::Speech);
            let checking = !state.in_use.probed
                && settings.enabled
                && settings
                    .devices
                    .iter()
                    .any(|d| route.ids().contains(&d.device.id))
                && state
                    .in_use
                    .asked
                    .is_none_or(|at| at.elapsed() < SAMPLE * 2);
            let runs_on = if checking {
                "Checking devices…"
            } else {
                remote::Refusal::NoReadyDevice.message()
            };
            vec![
                fact(palette, "model", "Model", None),
                fact_with(
                    palette,
                    "runsOn",
                    "Runs on",
                    Some(runs_on.to_owned()),
                    (!checking).then(|| open_devices(palette, models, None, state)),
                ),
                fact(palette, "memory", "Memory", None),
                fact(palette, "rule", "Stays in memory", None),
            ]
        }
    };
    let content = ui::section(
        palette,
        ui::group(hook::id("models", "list.inUse"), palette, rows),
        Some((
            hook::id("models", "help.inUse"),
            "The model your shortcut runs if you press it now.".to_owned(),
        )),
    );
    if at == 1.0 {
        return section.child(content).into_any_element();
    }
    // Four fixed rows, three separators, two borders and one help line.
    let help = crate::theme::SECONDARY;
    let height = 4.0 * size::ROW_MIN_HEIGHT
        + 5.0 * space::HAIRLINE
        + space::XS
        + help.size * help.line_height;
    section
        .child(
            div()
                .h(px(height * at))
                .overflow_hidden()
                .opacity(at)
                .child(content),
        )
        .into_any_element()
}

/// The "In use" heading with a chevron; a click opens or folds the group.
fn heading(palette: Palette, models: &Entity<Models>, expanded: bool, at: f32) -> impl IntoElement {
    let models = models.clone();
    div()
        .id(hook::id("models", "toggle.inUse"))
        .test_support()
        .role(Role::Button)
        .aria_label(if expanded {
            "Hide the details of the model in use"
        } else {
            "Show the details of the model in use"
        })
        .flex()
        .items_center()
        .cursor_pointer()
        .child(ui::heading(
            palette,
            hook::id("models", "heading.inUse"),
            "Speech model in use now",
        ))
        .child(
            svg()
                .path(IconName::ChevronRight.path())
                .with_transformation(gpui_kit::Transformation::rotate(gpui_kit::radians(
                    at * std::f32::consts::FRAC_PI_2,
                )))
                .size(px(size::NAV_ICON * 0.7))
                .text_color(palette.label_tertiary),
        )
        .on_click(move |_, _, cx| models.update(cx, |models, cx| models.toggle_in_use(cx)))
}

fn local_rows(
    palette: Palette,
    models: &Entity<Models>,
    state: &Models,
    values: &serde_json::Map<String, serde_json::Value>,
) -> Vec<AnyElement> {
    let default = hushpen_core::catalog::embedded()
        .default_whisper()
        .map(|entry| entry.id.clone())
        .unwrap_or_default();
    let cpus = std::thread::available_parallelism().map_or(2, usize::from);
    let Some(spec) = crate::engine_host::wanted_load(
        values,
        &state.storage.data.whisper_models_dir(),
        &default,
        cpus,
    ) else {
        return vec![fact(palette, "model", "Model", None)];
    };
    let file = spec
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    // No engine (a test window) reads as nothing loaded.
    let status = state.engine.as_ref().map(|engine| engine.status());
    let last_used = status.as_ref().and_then(|status| status.last_used);
    let loaded_here = status.as_ref().is_some_and(|status| {
        status.model.as_deref() == Some(hushpen_engine::model_name(&spec.path).as_str())
    });
    let gpu = status
        .as_ref()
        .filter(|_| loaded_here)
        .map_or(spec.gpu, |status| status.gpu);
    let processor = if gpu && cfg!(target_os = "macos") {
        format!("GPU (Metal) and CPU, {} threads", spec.threads)
    } else {
        // "GPU (Vulkan, RX 570) and CPU": the device the pick chose (D-65).
        format!(
            "{}, {} threads",
            hushpen_engine::gpu_pick::processor(gpu),
            spec.threads
        )
    };
    let idle_left = (spec.idle.secs > 0)
        .then(|| last_used.map(|at| spec.idle.secs.saturating_sub(at.elapsed().as_secs())))
        .flatten();
    let asleep = loaded_here && idle_left == Some(0) && spec.idle.action == IdleAction::Unload;
    let memory = if loaded_here && !asleep {
        state.in_use.local.text()
    } else {
        Some("Not loaded. It loads when you press the shortcut.".to_owned())
    };
    let policy = Policy::parse(
        values
            .get("engine.idlePolicy")
            .and_then(serde_json::Value::as_str),
        hushpen_core::os::Os::current().capabilities(false, false),
    );
    let after = minutes(idle_minutes(values));
    let rule = match policy {
        Policy::Keep => "Always loaded".to_owned(),
        Policy::Unload | Policy::PageOut => {
            let verb = if policy == Policy::Unload {
                "Unloads"
            } else {
                "Moves to disk"
            };
            match idle_left {
                Some(left) if left > 0 && loaded_here => {
                    format!(
                        "{verb} after {after} idle · {} left",
                        minutes(left.div_ceil(60))
                    )
                }
                _ => format!("{verb} after {after} idle"),
            }
        }
    };
    vec![
        fact(
            palette,
            "model",
            "Model",
            Some(format!("{} · {file}", speech_name(&file))),
        ),
        fact(
            palette,
            "runsOn",
            "Runs on",
            Some(format!("This computer · {processor}")),
        ),
        fact(palette, "memory", "Memory", memory),
        fact_with(
            palette,
            "rule",
            "Stays in memory",
            Some(rule),
            Some(rule_controls(palette, models, state, policy)),
        ),
    ]
}

/// Keep loaded or the unload rule, then − and + for the idle time while the model unloads.
fn rule_controls(
    palette: Palette,
    models: &Entity<Models>,
    state: &Models,
    policy: Policy,
) -> AnyElement {
    let unload = if hushpen_core::os::Os::current()
        .capabilities(false, false)
        .page_out
    {
        ("pageout", "Move to disk")
    } else {
        ("unload", "Unload")
    };
    let chosen = if policy == Policy::Keep {
        "keep"
    } else {
        unload.0
    };
    let choose = {
        let models = models.clone();
        move |key: &'static str, _: &mut gpui_kit::Window, cx: &mut App| {
            models.update(cx, |models, cx| models.set_idle_policy(key, cx));
        }
    };
    let focus = &state.in_use.focus;
    let step = |up: bool| {
        let models = models.clone();
        move |_: &mut gpui_kit::Window, cx: &mut App| {
            models.update(cx, |models, cx| models.step_idle_minutes(up, cx));
        }
    };
    let timed = policy != Policy::Keep;
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(ui::segmented(
            palette,
            hook::id("models", "inUse.policy"),
            "Stays in memory",
            &[("keep", "Keep loaded"), unload],
            84.0,
            chosen,
            &focus[0],
            choose,
        ))
        .child(ui::icon_button_enabled(
            palette,
            hook::id("models", "inUse.less"),
            IconName::Minus,
            "Shorter idle time".to_owned(),
            "Shorter",
            &focus[1],
            timed,
            step(false),
        ))
        .child(ui::icon_button_enabled(
            palette,
            hook::id("models", "inUse.more"),
            IconName::Plus,
            "Longer idle time".to_owned(),
            "Longer",
            &focus[2],
            timed,
            step(true),
        ))
        .into_any_element()
}

/// The way to Devices, on the details of `device` when it names one. It takes the focus handle
/// of the rule control, which shows only for this computer.
fn open_devices(
    palette: Palette,
    models: &Entity<Models>,
    device: Option<String>,
    state: &Models,
) -> AnyElement {
    let models = models.clone();
    ui::button(
        palette,
        hook::id("models", "inUse.devices"),
        "Open Devices",
        ui::Kind::Plain,
        Some(&state.in_use.focus[0]),
        true,
        move |_, cx| {
            let intent = super::ModelsIntent::OpenDevices(device.clone());
            models.update(cx, |_, cx| cx.emit(intent));
        },
    )
    .into_any_element()
}

fn server_rows(
    palette: Palette,
    state: &Models,
    device: &RemoteDevice,
    answered: bool,
    details: AnyElement,
) -> Vec<AnyElement> {
    let name = device.device.name.clone();
    let values = state.storage.settings.values();
    let host = state
        .in_use
        .host
        .as_ref()
        .filter(|(id, _)| *id == device.device.id)
        .map(|(_, status)| status);
    let file = host
        .and_then(|status| status.speech.file.clone())
        .or_else(|| crate::remote_models::speech_file(&values, device));
    let then_local = state
        .storage
        .settings
        .remote()
        .route(ModelKind::Speech)
        .ids()
        .iter()
        .any(|id| id == THIS_COMPUTER);
    let server = match host.and_then(|status| status.speech.runs_on.as_deref()) {
        Some(processor) => format!("{name} (server) · {processor}"),
        None => format!("{name} (server)"),
    };
    let runs_on = if !answered {
        format!("{server} · did not answer, asking again")
    } else if then_local {
        format!("{server} · this computer if it does not answer")
    } else {
        server
    };
    let memory = match host.map(|status| status.speech.state) {
        Some(MemoryState::Loaded) => Some(state.in_use.server.loaded_text()),
        Some(MemoryState::Loading) => Some("Loading".to_owned()),
        Some(MemoryState::NotLoaded) => {
            Some("Not loaded. It loads when you press the shortcut.".to_owned())
        }
        Some(MemoryState::Failed) => host
            .and_then(|status| status.speech.detail.clone())
            .or_else(|| Some("The load failed".to_owned())),
        None if state.in_use.status_answered => None,
        None => Some("Checking…".to_owned()),
    };
    let rule = match device.unload_rule {
        UnloadRule::KeepLoaded => "Always loaded".to_owned(),
        UnloadRule::AfterIdle(count) => format!("Unloads after {} idle", minutes(count.into())),
        UnloadRule::WhenMemoryLow => "Unloads when memory is low".to_owned(),
    };
    vec![
        fact(
            palette,
            "model",
            "Model",
            file.map(|file| format!("{} · {file}", speech_name(&file))),
        ),
        fact(palette, "runsOn", "Runs on", Some(runs_on)),
        fact(palette, "memory", "Memory", memory),
        fact_with(
            palette,
            "rule",
            "Stays in memory",
            Some(rule),
            Some(details),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{Grace, Memory};

    #[test]
    fn one_missed_probe_keeps_the_server_and_two_drop_it() {
        let mut grace = Grace::default();
        assert_eq!(grace.held(), None);
        grace.found(Some("box1"));
        assert_eq!(grace.held(), Some(("box1", true)));
        grace.missed();
        assert_eq!(grace.held(), Some(("box1", false)), "one miss: still named");
        grace.found(Some("box1"));
        assert_eq!(
            grace.held(),
            Some(("box1", true)),
            "an answer clears the miss"
        );
        grace.missed();
        grace.missed();
        assert_eq!(
            grace.held(),
            None,
            "two misses in a row: no device is ready"
        );
        grace.found(None);
        grace.missed();
        assert_eq!(grace.held(), None, "this computer leaves no server to keep");
    }

    #[test]
    fn memory_keeps_the_lowest_highest_and_average_of_one_load() {
        let mut memory = Memory::default();
        assert_eq!(memory.loaded_text(), "Loaded");
        memory.record("1 nano", 300);
        assert!(memory.loaded_text().starts_with("Loaded · "));
        memory.record("1 nano", 100);
        memory.record("1 nano", 200);
        assert_eq!(
            (memory.now, memory.min, memory.max, memory.average()),
            (200, 100, 300, 200)
        );
        // A reading of nothing (no process) leaves the numbers as they were.
        memory.record("1 nano", 0);
        assert_eq!(memory.now, 200);
        // A new load starts over.
        memory.record("2 nano", 50);
        assert_eq!((memory.min, memory.max, memory.average()), (50, 50, 50));
    }
}
