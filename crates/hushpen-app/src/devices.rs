//! Devices state and intents. Network work runs in the device service.

mod add;
mod detail;
mod endpoint;
mod focus;
pub mod memory;
mod online;
pub mod panel;
mod server;
mod share;
pub mod sheet;

use crate::net::endpoint::{Config, Transport as Net};
use crate::online_models;
use crate::storage::Storage;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, Task, Window};
use hushpen_core::online::{Cache, Service};
use hushpen_core::remote::{
    Device, Health, ModelKind, ONLINE, RemoteHost, Route, THIS_COMPUTER, UnloadRule,
};
use hushpen_store::settings::{RemoteDevice, RemoteSettings, Transport};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How often the open page probes the paired devices again: the time a Ready answer holds.
const REPROBE: Duration = Duration::from_secs(30);

const WAIT_SETTING: &str = "cleanup.llm.endpointTimeoutMs";
const KEEP_ONLINE: &str = "ui.keepOnlineDevice";
const REMOVED_PHONES: &str = "remote.removedPhones";

/// A server operation may finish after the sheet closes and reopens for the
/// same device. Only the current request in this sheet may apply its reply.
#[derive(Default)]
struct LatestRequest(Rc<()>);

impl LatestRequest {
    fn begin(&mut self) -> std::rc::Weak<()> {
        self.0 = Rc::new(());
        Rc::downgrade(&self.0)
    }
}

fn wait_seconds(ms: u64) -> String {
    if ms == 0 {
        "15".to_owned()
    } else {
        (ms as f64 / 1000.0).to_string()
    }
}

#[derive(Clone)]
pub enum Request {
    /// SSH config and Tailscale machines.
    Hosts,
    /// Stops what the sheet started.
    Cancel,
    Pair {
        bootstrap: String,
        device: Device,
        transport: Transport,
    },
    SetupSsh {
        host: String,
    },
    Probe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddMethod {
    Remote,
    /// Text cleanup on a service such as OpenRouter, as one more entry of the cleanup route.
    Online,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sheet {
    Endpoint(Option<String>),
    Add(AddMethod),
    Detail(String),
    Share(String),
}

/// A pop-up button of the sheets whose menu is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Provider,
    EndpointModel(ModelKind),
    Rule,
    IdleTime,
    /// The service of online cleanup: OpenRouter or Custom.
    Service,
    /// How long a server or online cleanup has to answer.
    Wait,
    /// What a failed server or online cleanup does next.
    Fallback,
    /// When this computer's cleanup model leaves memory.
    Unload,
    /// Where a server's models run: Auto, one of its GPUs, or the CPU.
    RunOn,
    /// How many CPU threads a server's models use.
    Threads,
}

pub struct Devices {
    endpoint: Option<endpoint::Draft>,
    storage: Rc<Storage>,
    pub settings: RemoteSettings,
    pub health: BTreeMap<String, Health>,
    pub hosts: Vec<RemoteHost>,
    pub sheet: Option<Sheet>,
    /// Phones that left the list because they no longer run models, until the notice is read.
    pub removed_phones: Vec<String>,
    pub progress: Vec<String>,
    /// The machine of the last server setup, which Try Again sets up again.
    setup_host: Option<String>,
    pub busy: bool,
    pub notice: Option<String>,
    pub menu: Option<Picker>,
    /// The details ask once before they forget the device.
    pub forgetting: bool,
    /// The route row that the last drag picked up. It counts only while a drag runs.
    pub dragging: Option<(ModelKind, String)>,
    hovered_device: Option<String>,
    add_route_menu: Option<String>,
    context_menu: Option<panel::ContextMenu>,
    pub focus: focus::Focus,
    /// The host name or address of Remote's Another machine.
    pub host: Entity<InputState>,
    /// Filters the machines of Remote. Never saved.
    pub search: Entity<InputState>,
    wait_custom_open: bool,
    wait_input: Entity<InputState>,
    pub name: Entity<InputState>,
    /// The Devices page shows, so it keeps probing.
    visible: bool,
    reprobe: Option<Task<()>>,
    /// What the server whose Details are open holds in memory.
    pub memory: memory::Memory,
    /// The Share sheet of a server, and the name field of its next key.
    pub share: share::Share,
    share_name: Entity<InputState>,
    /// What fetches the free model list. Set once the app has its network transport.
    transport: Option<Arc<dyn Net>>,
    /// The window the inputs live in, so a sheet can load them from the settings.
    window: gpui_kit::AnyWindowHandle,
    /// The Online cleanup sheet as the person edits it. Saved only by Add.
    pub online_service: Service,
    pub online_pick: String,
    pub online_url: Entity<InputState>,
    pub online_key: Entity<InputState>,
    pub online_model_input: Entity<InputState>,
    /// The free models of online cleanup and the last cleanup time of each.
    pub online: Cache,
    /// The free model list is being fetched.
    pub fetching: bool,
}

impl EventEmitter<Request> for Devices {}

pub(crate) struct SettingsChanged;
impl EventEmitter<SettingsChanged> for Devices {}

impl Devices {
    pub fn new(storage: Rc<Storage>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let wait = storage.settings.millis(WAIT_SETTING).as_millis() as u64;
        let wait_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("sec")
                .default_value(wait_seconds(wait))
        });
        cx.subscribe_in(&wait_input, window, Self::edit_wait)
            .detach();
        let removed_phones = storage
            .settings
            .get(REMOVED_PHONES)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        Self {
            removed_phones,
            endpoint: None,
            wait_custom_open: false,
            wait_input,
            online: online_models::read(&online_models::path(&storage.data)),
            settings: storage.settings.remote(),
            storage,
            health: BTreeMap::new(),
            hosts: Vec::new(),
            sheet: None,
            progress: Vec::new(),
            setup_host: None,
            busy: false,
            notice: None,
            menu: None,
            forgetting: false,
            dragging: None,
            hovered_device: None,
            add_route_menu: None,
            context_menu: None,
            focus: focus::Focus::default(),
            // The field is `HOST_FIELD_WIDTH` wide: a longer example is cut in the middle of a word.
            host: cx.new(|cx| InputState::new(window, cx).placeholder("192.168.1.20")),
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Search")),
            visible: false,
            reprobe: None,
            memory: memory::Memory::default(),
            share: share::Share::default(),
            share_name: Self::input(window, cx, "Person or device name", false),
            name: cx.new(|cx| InputState::new(window, cx).placeholder("Device name")),
            transport: None,
            window: window.window_handle(),
            online_service: Service::OpenRouter,
            online_pick: String::new(),
            online_url: Self::input(window, cx, "Address ending in /v1", false),
            online_key: Self::input(window, cx, "API key", true),
            online_model_input: Self::input(window, cx, "Model name", false),
            fetching: false,
        }
    }

    fn edit_wait(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(
            event,
            InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur
        ) {
            return;
        }
        let saved = self.storage.settings.millis(WAIT_SETTING).as_millis() as u64;
        let ms = input
            .read(cx)
            .value()
            .trim()
            .parse::<f64>()
            .ok()
            .map(|secs| (secs * 1000.0).round() as u64)
            .filter(|ms| (500..=600_000).contains(ms));
        if let Some(ms) = ms {
            // A typed preset must not hide the field halfway through an edit.
            self.wait_custom_open = true;
            if saved != ms {
                self.set_setting(WAIT_SETTING, json!(ms), cx);
            }
        } else if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
            input.update(cx, |input, cx| {
                input.set_value(wait_seconds(saved), window, cx)
            });
        }
    }

    /// A sheet input that redraws the page as it changes, so Add follows what is typed.
    fn input(
        window: &mut Window,
        cx: &mut Context<Self>,
        placeholder: &'static str,
        masked: bool,
    ) -> Entity<InputState> {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .masked(masked)
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input
    }

    pub fn attach_transport(&mut self, transport: Arc<dyn Net>) {
        self.transport = Some(transport);
    }

    pub fn setting(&self, key: &str) -> Option<Value> {
        self.storage.settings.get(key)
    }

    pub fn set_setting(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        self.menu = None;
        self.notice = self
            .storage
            .settings
            .set(key, value)
            .err()
            .map(|error| format!("The setting could not be saved: {error}"));
        if self.notice.is_none() {
            cx.emit(SettingsChanged);
        }
        cx.notify();
    }

    fn text(&self, key: &str) -> String {
        self.setting(key)
            .and_then(|value| value.as_str().map(|text| text.trim().to_owned()))
            .unwrap_or_default()
    }

    /// The saved service of online cleanup.
    pub fn online_service_saved(&self) -> Service {
        Service::parse(&self.text("cleanup.online.service"))
    }

    /// Online cleanup is in the cleanup route.
    pub fn has_online(&self) -> bool {
        self.settings.routes.cleanup.iter().any(|id| id == ONLINE)
    }

    /// The saved model of online cleanup, such as `nvidia/nemotron-3.5-lightning:free`.
    pub fn online_model(&self) -> String {
        self.text("cleanup.online.model")
    }

    /// The short name of the online model for the route: `Nemotron 3.5 Lightning`.
    pub fn online_model_name(&self) -> String {
        let id = self.online_model();
        let name = self
            .online
            .models
            .iter()
            .find(|model| model.id == id)
            .map_or(id.as_str(), |model| model.name.as_str());
        let name = name.split_once(": ").map_or(name, |(_, rest)| rest);
        name.trim_end_matches(" (free)").to_owned()
    }

    /// The saved online cleanup has a model, an address, and a key for that address where the
    /// service needs one.
    pub fn online_ready(&self) -> bool {
        let service = self.online_service_saved();
        let url = service.url(&self.text("cleanup.online.url"));
        self.missing(service, &url, &self.online_model(), false)
            .is_none()
    }

    /// What online cleanup still needs, as the sheet says it.
    fn missing(
        &self,
        service: Service,
        url: &str,
        model: &str,
        typed_key: bool,
    ) -> Option<&'static str> {
        let key = typed_key || self.storage.secrets.online_api_key(url).is_some();
        if url.is_empty() {
            Some("Enter the address to continue.")
        } else if !key && service != Service::Custom {
            Some("Enter the API key to continue.")
        } else if model.is_empty() {
            Some(match service {
                Service::OpenRouter => "Choose a model to continue.",
                Service::Custom => "Enter the model to continue.",
            })
        } else {
            None
        }
    }

    /// The sheet's address: OpenRouter's own, or what is typed for Custom.
    pub fn draft_url(&self, cx: &gpui_kit::App) -> String {
        self.online_service
            .url(self.online_url.read(cx).value().as_ref())
    }

    pub fn draft_model(&self, cx: &gpui_kit::App) -> String {
        match self.online_service {
            Service::OpenRouter => self.online_pick.clone(),
            Service::Custom => self.online_model_input.read(cx).value().trim().to_owned(),
        }
    }

    fn typed_key(&self, cx: &gpui_kit::App) -> String {
        self.online_key.read(cx).value().trim().to_owned()
    }

    /// A key is saved for the sheet's address.
    pub fn draft_key_saved(&self, cx: &gpui_kit::App) -> bool {
        self.storage
            .secrets
            .online_api_key(&self.draft_url(cx))
            .is_some()
    }

    /// What the sheet still needs before Add works. `None` when it holds enough.
    pub fn draft_missing(&self, cx: &gpui_kit::App) -> Option<&'static str> {
        let typed = !self.typed_key(cx).is_empty();
        self.missing(
            self.online_service,
            &self.draft_url(cx),
            &self.draft_model(cx),
            typed,
        )
    }

    /// Fills the sheet from the saved online cleanup and empties the key field, so a typed key
    /// that was not added is dropped.
    fn load_online(&mut self, cx: &mut Context<Self>) {
        self.online_service = self.online_service_saved();
        self.online_pick = self.online_model();
        let url = self.text("cleanup.online.url");
        let model = self.online_model();
        let inputs = [
            (self.online_url.clone(), url),
            (self.online_key.clone(), String::new()),
            (self.online_model_input.clone(), model),
        ];
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                for (input, text) in inputs {
                    input.update(cx, |input, cx| input.set_value(text, window, cx));
                }
            });
        });
    }

    /// About how much memory this computer's cleanup model holds while loaded, in MB.
    pub fn local_cleanup_mb(&self) -> Option<u64> {
        let stored = self
            .setting("cleanup.llm.modelId")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        let entry = hushpen_core::catalog::embedded().chosen_llm(&stored)?;
        Some(entry.info.as_ref()?.ram_idle_bytes / 1_000_000)
    }

    /// Fetches OpenRouter's free model list when it is a day old, or now for `force`. The list
    /// is public, so the request carries no key.
    pub fn refresh_models(&mut self, force: bool, cx: &mut Context<Self>) {
        let path = online_models::path(&self.storage.data);
        self.online = online_models::read(&path);
        let Some(transport) = self.transport.clone() else {
            return;
        };
        let due = force || self.online.due(online_models::now());
        if self.fetching || !due || self.online_service != Service::OpenRouter {
            return;
        }
        let config = Config {
            url: Service::OpenRouter.url(""),
            model: String::new(),
            key: None,
            timeout: Duration::from_secs(15),
        };
        self.fetching = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let body = transport.models(&config).map_err(|f| f.reason())?;
                    online_models::store(&path, &body, online_models::now())
                })
                .await;
            let _ = this.update(cx, |state, cx| {
                state.fetching = false;
                match result {
                    Ok(cache) => state.online = cache,
                    Err(reason) => {
                        state.notice = Some(format!("The free models did not load. {reason}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_online_model(&mut self, id: &str, cx: &mut Context<Self>) {
        self.online_pick = id.to_owned();
        cx.notify();
    }

    /// Changes the sheet's service only; nothing is saved until Add.
    pub fn set_service(&mut self, service: Service, cx: &mut Context<Self>) {
        self.menu = None;
        self.online_service = service;
        self.refresh_models(false, cx);
        cx.notify();
    }

    /// Puts online cleanup into the cleanup route before this computer and turns models on
    /// other devices on.
    pub fn add_online(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if self.draft_missing(cx).is_some() {
            return Err("Online cleanup needs a model, an address, and a key.".into());
        }
        let (url, typed) = (self.draft_url(cx), self.typed_key(cx));
        let saved = [
            (
                "cleanup.online.service",
                self.online_service.key().to_owned(),
            ),
            (
                "cleanup.online.url",
                self.online_url.read(cx).value().trim().to_owned(),
            ),
            ("cleanup.online.model", self.draft_model(cx)),
        ]
        .into_iter()
        .try_for_each(|(key, value)| self.storage.settings.set(key, json!(value)))
        .map_err(|error| error.to_string())
        .and_then(|()| {
            // A new key is tied to this address; an old key for another address is dropped.
            let secrets = &self.storage.secrets;
            if !typed.is_empty() {
                secrets.set_online_api_key(Some(&typed), &url)
            } else if secrets.online_api_key(&url).is_none() {
                secrets.set_online_api_key(None, &url)
            } else {
                Ok(())
            }
            .map_err(|error| error.to_string())
        });
        if let Err(error) = saved {
            let message = format!("Online cleanup could not be saved: {error}");
            self.notice = Some(message.clone());
            cx.notify();
            return Err(message);
        }
        self.load_online(cx);
        let mut next = self.settings.clone();
        next.enabled = true;
        if !self.has_online() {
            let ids = &mut next.routes.cleanup;
            let at = ids
                .iter()
                .position(|id| id == THIS_COMPUTER)
                .unwrap_or(ids.len());
            ids.insert(at, ONLINE.to_owned());
        }
        self.save(next, cx)
    }

    // Online has no pairing record. Removing it from a route keeps the device listed
    // across restarts, while Forget and the setup sheet's Remove hide it.
    fn keep_online_device(&mut self, keep: bool, cx: &mut Context<Self>) -> Result<(), String> {
        self.storage
            .settings
            .set_internal(KEEP_ONLINE, json!(keep))
            .map_err(|error| {
                let message = format!("Could not save devices: {error}");
                self.notice = Some(message.clone());
                cx.notify();
                message
            })?;
        cx.notify();
        Ok(())
    }

    pub fn remove_online(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.keep_online_device(false, cx)?;
        self.edit_route(ModelKind::Cleanup, cx, |route| route.remove(ONLINE))
    }

    fn save(&mut self, next: RemoteSettings, cx: &mut Context<Self>) -> Result<(), String> {
        self.storage.settings.set_remote(&next).map_err(|error| {
            let message = format!("Could not save devices: {error}");
            self.notice = Some(message.clone());
            cx.notify();
            message
        })?;
        self.settings = self.storage.settings.remote();
        self.notice = None;
        cx.emit(SettingsChanged);
        cx.notify();
        Ok(())
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) -> Result<(), String> {
        if !enabled {
            self.clear_row_menus();
        }
        let mut next = self.settings.clone();
        next.enabled = enabled;
        self.save(next, cx)
    }

    pub fn set_no_local(&mut self, disabled: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let mut next = self.settings.clone();
        if next.no_local_models && !disabled {
            for ids in [&mut next.routes.speech, &mut next.routes.cleanup] {
                if ids.is_empty() {
                    ids.push(THIS_COMPUTER.into());
                }
            }
        }
        next.no_local_models = disabled;
        self.save(next, cx)
    }

    pub fn remove_from_route(
        &mut self,
        kind: ModelKind,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if id == ONLINE && kind == ModelKind::Cleanup && self.has_online() {
            self.keep_online_device(true, cx)?;
        }
        self.edit_route(kind, cx, |route| route.remove(id))
    }

    pub fn add_to_route(
        &mut self,
        kind: ModelKind,
        id: &str,
        at: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !self.serves(id).contains(kind) {
            return Err("This device cannot run that model.".into());
        }
        self.edit_route(kind, cx, |route| {
            route.insert_at(id.to_owned(), at.unwrap_or(route.ids().len()))
        })
    }

    pub fn move_device(
        &mut self,
        kind: ModelKind,
        id: &str,
        up: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.edit_route(kind, cx, |route| route.move_device(id, up))
    }

    /// Puts `id` at `index` of the route of `kind`, as a drag does.
    pub fn move_device_to(
        &mut self,
        kind: ModelKind,
        id: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.edit_route(kind, cx, |route| route.move_to(id, index))
    }

    /// Moves the dragged device `id` next to `over` in the route of `kind`: before it while the
    /// pointer is in the top half of the row of `over`, and after it below that.
    pub fn drag_over(
        &mut self,
        kind: ModelKind,
        id: &str,
        over: &str,
        below: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let ids = match kind {
            ModelKind::Speech => &self.settings.routes.speech,
            ModelKind::Cleanup => &self.settings.routes.cleanup,
        };
        let route = Route::new(ids.clone(), self.settings.no_local_models);
        let place = |id: &str| route.ids().iter().position(|item| item == id);
        let (Some(from), Some(at)) = (place(id), place(over)) else {
            return Ok(());
        };
        // Taking the device out first shifts the rows after it up by one.
        let index = match (below, from < at) {
            (true, true) | (false, false) => at,
            (true, false) => at + 1,
            (false, true) => at - 1,
        };
        self.move_device_to(kind, id, index, cx)
    }

    fn edit_route(
        &mut self,
        kind: ModelKind,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Route) -> bool,
    ) -> Result<(), String> {
        let mut next = self.settings.clone();
        let ids = match kind {
            ModelKind::Speech => &mut next.routes.speech,
            ModelKind::Cleanup => &mut next.routes.cleanup,
        };
        let mut route = Route::new(ids.clone(), next.no_local_models);
        if change(&mut route) {
            *ids = route.ids().to_vec();
            self.save(next, cx)?;
        }
        Ok(())
    }

    /// The name of the model that `device` (this computer for `None`) runs for `kind`, without
    /// its maker, so `S1-mini by Superwhisper` fits its column as `S1-mini`. Every device loads
    /// the model chosen on this computer, except that a server runs the speech model Models
    /// picked for it.
    pub fn model(&self, kind: ModelKind, device: Option<&RemoteDevice>) -> Option<String> {
        let chosen = |key: &str| {
            self.storage
                .settings
                .get(key)
                .and_then(|value| value.as_str().map(|id| id.trim().to_owned()))
                .unwrap_or_default()
        };
        let catalog = hushpen_core::catalog::embedded();
        let entry = match kind {
            // A server can run its own speech model, picked in Models (D-59).
            ModelKind::Speech => match device.and_then(|device| device.speech_model.as_deref()) {
                Some(picked) => catalog.chosen_speech(picked),
                None => hushpen_engine::speech_choice(
                    &chosen("dictation.modelId"),
                    &chosen("dictation.language"),
                ),
            },
            ModelKind::Cleanup => catalog.chosen_llm(&chosen("cleanup.llm.modelId")),
        };
        entry.map(|entry| {
            let name = entry.name.as_str();
            name.split_once(" by ")
                .map_or(name, |(model, _)| model)
                .to_owned()
        })
    }

    fn clear_row_menus(&mut self) {
        self.add_route_menu = None;
        self.context_menu = None;
        self.hovered_device = None;
    }

    /// The page left the screen: no more probes until it opens again.
    pub fn hidden(&mut self) {
        self.clear_row_menus();
        self.visible = false;
        self.reprobe = None;
    }

    pub fn opened(&mut self, cx: &mut Context<Self>) {
        self.settings = self.storage.settings.remote();
        self.visible = true;
        if self.settings.enabled {
            cx.emit(Request::Probe);
        }
        cx.notify();
    }

    pub fn open_add(&mut self, cx: &mut Context<Self>) {
        self.select_method(AddMethod::Remote, cx);
    }

    pub fn select_method(&mut self, method: AddMethod, cx: &mut Context<Self>) {
        self.close(cx);
        self.sheet = Some(Sheet::Add(method));
        match method {
            AddMethod::Remote => cx.emit(Request::Hosts),
            AddMethod::Online => {
                self.load_online(cx);
                self.refresh_models(false, cx);
            }
        }
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.share = Default::default();
        cx.emit(Request::Cancel);
        self.sheet = None;
        self.endpoint = None;
        self.load_online(cx);
        self.notice = None;
        self.busy = false;
        self.progress.clear();
        self.menu = None;
        self.forgetting = false;
        self.memory = memory::Memory::default();
        cx.notify();
    }

    pub fn device(&self, id: &str) -> Option<&RemoteDevice> {
        self.settings
            .devices
            .iter()
            .find(|device| device.device.id == id)
    }

    pub fn open_detail(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.share = Default::default();
        if let Some(device) = self.device(id) {
            let name = device.device.name.clone();
            self.name
                .update(cx, |input, cx| input.set_value(name, window, cx));
            self.sheet = Some(Sheet::Detail(id.into()));
            self.notice = None;
            self.menu = None;
            self.forgetting = false;
            self.watch_memory(id, cx);
            cx.notify();
        }
    }

    /// Opens the details of `id` once the current update ends, for a caller without the window.
    pub fn open_detail_later(&mut self, id: &str, cx: &mut Context<Self>) {
        let (window, devices, id) = (self.window, cx.entity(), id.to_owned());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                devices.update(cx, |devices, cx| {
                    devices.focus.opened_by(&format!("device.{id}.info"));
                    devices.open_detail(&id, window, cx);
                });
            });
        });
    }

    pub fn rename(&mut self, id: &str, name: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let mut next = self.settings.clone();
        let device = next
            .devices
            .iter_mut()
            .find(|device| device.device.id == id)
            .ok_or("Device was forgotten.")?;
        device.device.name = name.trim().into();
        self.save(next, cx)
    }

    pub fn unload(
        &mut self,
        id: &str,
        rule: UnloadRule,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut next = self.settings.clone();
        let device = next
            .devices
            .iter_mut()
            .find(|device| device.device.id == id)
            .ok_or("Device was forgotten.")?;
        if !rule.allowed_on(device.device.os) {
            let message = "This device does not support that unload rule.".to_owned();
            self.failed(message.clone(), cx);
            return Err(message);
        }
        device.unload_rule = rule;
        self.save(next, cx)
    }

    pub fn forget(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let mut next = self.settings.clone();
        next.devices.retain(|device| device.device.id != id);
        for route in [&mut next.routes.speech, &mut next.routes.cleanup] {
            route.retain(|item| item != id);
        }
        let tunnel = self
            .settings
            .devices
            .iter()
            .find_map(|device| match &device.transport {
                Transport::Ssh { host, .. } if device.device.id == id => Some(host.clone()),
                _ => None,
            });
        self.save(next, cx)?;
        if let Some(host) = tunnel {
            self.storage.remote.tunnels.close(&host);
        }
        self.health.remove(id);
        self.close(cx);
        Ok(())
    }

    pub fn request(&mut self, request: Request, cx: &mut Context<Self>) {
        if matches!(request, Request::Hosts) {
            cx.emit(request);
            return;
        }
        if self.busy {
            return;
        }
        self.notice = None;
        self.busy = !matches!(request, Request::Probe | Request::Cancel);
        self.progress.clear();
        if let Request::SetupSsh { host } = &request {
            self.setup_host = Some(host.clone());
        }
        cx.emit(request);
        cx.notify();
    }

    /// A server setup stopped, and its steps still show.
    pub fn setup_failed(&self) -> bool {
        !self.busy && !self.progress.is_empty() && self.notice.is_some()
    }

    /// Try Again after a failed server setup.
    pub fn retry_setup(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = self.setup_host.clone() {
            self.request(Request::SetupSsh { host }, cx);
        }
    }

    /// Back from a failed server setup to the list of machines.
    pub fn show_hosts(&mut self, cx: &mut Context<Self>) {
        self.progress.clear();
        self.notice = None;
        cx.notify();
    }

    pub fn set_hosts(&mut self, hosts: Vec<RemoteHost>, cx: &mut Context<Self>) {
        self.hosts = hosts;
        cx.notify();
    }
    pub fn set_progress(&mut self, rows: Vec<String>, cx: &mut Context<Self>) {
        self.progress = rows;
        cx.notify();
    }
    pub fn set_health(&mut self, health: BTreeMap<String, Health>, cx: &mut Context<Self>) {
        self.health = health;
        // Probe again while the page shows, so Ready stays fresh and a host that comes back
        // turns Ready. A newer answer replaces the timer.
        self.reprobe = (self.visible && self.settings.enabled).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REPROBE).await;
                let _ = this.update(cx, |this, cx| {
                    if this.visible && this.settings.enabled {
                        cx.emit(Request::Probe);
                    }
                });
            })
        });
        cx.notify();
    }
    pub fn failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.busy = false;
        self.notice = Some(message);
        cx.notify();
    }
    pub fn add_paired(
        &mut self,
        device: RemoteDevice,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut next = self.storage.settings.remote();
        let id = &device.device.id;
        if next.devices.iter().any(|other| {
            other.device.id == *id && other.static_public_key != device.static_public_key
        }) {
            let message = "Forget the saved device before replacing its key.".to_owned();
            self.failed(message.clone(), cx);
            return Err(message);
        }
        // Re-adding an SSH host replaces its old entry, even when the host made a new key.
        let stale: Vec<String> = next
            .devices
            .iter()
            .filter(|other| {
                other.device.id == *id
                    || matches!((&other.transport, &device.transport),
                        (Transport::Ssh { host: old, .. }, Transport::Ssh { host: new, .. }) if old == new)
            })
            .map(|other| other.device.id.clone())
            .collect();
        next.devices
            .retain(|other| !stale.contains(&other.device.id));
        for (kind, route) in [
            (ModelKind::Speech, &mut next.routes.speech),
            (ModelKind::Cleanup, &mut next.routes.cleanup),
        ] {
            route.retain(|item| item != id && !stale.contains(item));
            if device.device.serves.contains(kind) {
                route.insert(0, id.clone());
            }
        }
        next.devices.push(device);
        // Someone who adds a device wants to use it.
        next.enabled = true;
        self.save(next, cx)?;
        self.busy = false;
        self.close(cx);
        Ok(())
    }

    /// The notice about removed phones was read, so it never shows again.
    pub fn dismiss_removed_phones(&mut self, cx: &mut Context<Self>) {
        self.removed_phones.clear();
        if let Err(error) = self
            .storage
            .settings
            .set_internal(REMOVED_PHONES, json!([]))
        {
            log::warn!("PHONE_NOTICE_NOT_SAVED {error}");
        }
        cx.notify();
    }

    pub fn snapshot(&self) -> Value {
        let health = self
            .health
            .iter()
            .map(|(id, health)| {
                (
                    id.clone(),
                    json!({"status":format!("{:?}",health.status),"latencyMs":health.latency_ms}),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        let models = |kind, ids: &[String]| {
            ids.iter()
                .map(|id| {
                    let model = match self.settings.endpoints.iter().find(|e| e.id == *id) {
                        Some(e) => match kind {
                            ModelKind::Speech => e.speech_model.clone(),
                            ModelKind::Cleanup => e.cleanup_model.clone(),
                        },
                        None => self.model(kind, self.device(id)),
                    };
                    (id.clone(), json!(model))
                })
                .collect::<serde_json::Map<_, _>>()
        };
        let routes = &self.settings.routes;
        json!({"enabled":self.settings.enabled,"noLocalModels":self.settings.no_local_models,
            "devices":self.settings.devices.iter().map(RemoteDevice::to_json).collect::<Vec<_>>(),
            "routes":{"speech":routes.speech,"cleanup":routes.cleanup},
            "models":{"speech":models(ModelKind::Speech,&routes.speech),"cleanup":models(ModelKind::Cleanup,&routes.cleanup)},
            "sheet":match &self.sheet {None=>"closed",Some(Sheet::Endpoint(_))=>"endpoint",Some(Sheet::Add(_))=>"add",Some(Sheet::Detail(_))=>"detail",Some(Sheet::Share(_))=>"share"},
            "busy":self.busy,"notice":self.notice,"progress":self.progress,"health":health,
            "removedPhones":self.removed_phones,
            "hosts":self.hosts.iter().map(|host| host.name.as_str()).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
pub(crate) mod tests;
