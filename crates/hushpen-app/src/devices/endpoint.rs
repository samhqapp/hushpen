//! A sheet owns its draft and pending model fetch until Save or Cancel.
use super::{Devices, Picker, Sheet, focus, panel, sheet};
use crate::hook;
use crate::net::endpoint::{Config, shared_address};
use crate::theme::{Palette, size, space};
use crate::ui::{self, Kind};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Styled, Task, Window, div, px,
};
use gpui_kit::{InteractiveElement, TestSupportExt as _};
use hushpen_core::endpoint::{check_url, key_is_valid};
use hushpen_core::online::{
    EndpointModel, EndpointProvider as Provider, default_cleanup_models, default_speech_models,
    rank_cleanup_models, rank_speech_models,
};
use hushpen_core::remote::{ModelKind, Serves, THIS_COMPUTER};
use hushpen_store::settings::RemoteEndpoint;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(super) struct Draft {
    provider: Provider,
    name: Entity<InputState>,
    url: Entity<InputState>,
    pub(super) key: Entity<InputState>,
    speech: Role,
    cleanup: Role,
    fetching: Option<Task<()>>,
}

struct Role {
    enabled: bool,
    selected: bool,
    model: String,
    models: Vec<EndpointModel>,
}

impl Role {
    fn new(models: Vec<EndpointModel>, enabled: bool, saved: Option<String>) -> Self {
        let selected = saved.is_some();
        let model = saved
            .or_else(|| models.first().map(|m| m.id.clone()))
            .unwrap_or_default();
        Self {
            enabled,
            selected,
            model,
            models,
        }
    }

    fn fetched(&mut self, models: Vec<EndpointModel>) {
        if let Some(first) = models.first() {
            // Refresh defaults without overwriting a saved or explicitly typed model.
            if !self.selected {
                self.model = first.id.clone();
            }
            self.models = models;
        }
    }
}

impl Draft {
    fn role_mut(&mut self, kind: ModelKind) -> &mut Role {
        match kind {
            ModelKind::Speech => &mut self.speech,
            ModelKind::Cleanup => &mut self.cleanup,
        }
    }

    fn address(&self, cx: &App) -> String {
        if self.provider == Provider::Custom {
            self.url.read(cx).value().trim().to_owned()
        } else {
            self.provider.base_url().into()
        }
    }

    fn change_provider(
        &mut self,
        provider: Provider,
        window: &mut Window,
        cx: &mut Context<Devices>,
    ) {
        if provider == self.provider {
            return;
        }
        let name = self.name.read(cx).value();
        if name.trim().is_empty() || name.trim() == self.provider.label() {
            self.name.update(cx, |field, cx| {
                field.set_value(provider.label(), window, cx)
            });
        }
        self.key
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.url.update(cx, |field, cx| {
            field.set_value(provider.base_url(), window, cx)
        });
        self.fetching = None;
        self.speech = Role::new(
            default_speech_models(provider),
            provider.supports_speech() && (self.speech.enabled || !self.provider.supports_speech()),
            None,
        );
        self.cleanup = Role::new(
            default_cleanup_models(provider),
            self.cleanup.enabled || !provider.supports_speech(),
            None,
        );
        self.provider = provider;
    }
}

impl Devices {
    pub(super) fn open_endpoint(
        &mut self,
        saved: Option<&RemoteEndpoint>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let provider = saved.map_or(Provider::ChatGpt, |e| e.provider);
        let name = Self::input(window, cx, "Name of the service", false);
        let url = Self::input(window, cx, "Address ending in /v1", false);
        name.update(cx, |field, cx| {
            field.set_value(
                saved.map_or(provider.label(), |e| &e.name).to_owned(),
                window,
                cx,
            )
        });
        url.update(cx, |field, cx| {
            field.set_value(
                saved
                    .map_or(provider.base_url(), |e| &e.base_url)
                    .to_owned(),
                window,
                cx,
            )
        });
        self.endpoint = Some(Draft {
            provider,
            name,
            url,
            key: Self::input(window, cx, "API key", true),
            speech: Role::new(
                default_speech_models(provider),
                saved.is_none_or(|e| e.serves.speech),
                saved.and_then(|e| e.speech_model.clone()),
            ),
            cleanup: Role::new(
                default_cleanup_models(provider),
                saved.is_none_or(|e| e.serves.cleanup),
                saved.and_then(|e| e.cleanup_model.clone()),
            ),
            fetching: None,
        });
        self.sheet = Some(Sheet::Endpoint(saved.map(|e| e.id.clone())));
        self.notice = None;
        self.menu = None;
        cx.notify();
    }

    fn editing_id(&self) -> Option<&str> {
        match &self.sheet {
            Some(Sheet::Endpoint(id)) => id.as_deref(),
            _ => None,
        }
    }

    fn endpoint_config(&self, cx: &App) -> Result<Config, String> {
        let draft = self.endpoint.as_ref().unwrap();
        let url = check_url(&draft.address(cx)).map_err(|e| e.reason())?.base;
        let typed = draft.key.read(cx).value();
        let key = if typed.trim().is_empty() {
            self.editing_id()
                .and_then(|id| self.storage.secrets.endpoint_key_for(id, &url))
        } else if key_is_valid(typed.trim()) {
            Some(typed.trim().to_owned())
        } else {
            return Err("Enter a valid API key.".into());
        };
        if key.is_none() && (draft.provider != Provider::Custom || shared_address(&url)) {
            return Err("Enter an API key.".into());
        }
        Ok(Config {
            url,
            key,
            model: String::new(),
            timeout: Duration::from_secs(15),
        })
    }

    fn fetch_endpoint(&mut self, cx: &mut Context<Self>) {
        let Some(transport) = self.transport.clone() else {
            return;
        };
        let config = match self.endpoint_config(cx) {
            Ok(c) => c,
            Err(reason) => {
                self.notice = Some(reason);
                cx.notify();
                return;
            }
        };
        self.notice = None;
        self.endpoint.as_mut().unwrap().fetching = Some(cx.spawn(async move |this, cx| {
            let url = config.url.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let body = transport.models(&config).map_err(|f| f.reason())?;
                    rank_speech_models(&body)
                        .zip(rank_cleanup_models(&body))
                        .ok_or_else(|| "The service did not return a model list.".to_owned())
                })
                .await;
            let _ = this.update(cx, |state, cx| {
                let Some(draft) = state.endpoint.as_mut() else {
                    return;
                };
                draft.fetching = None;
                if check_url(&draft.address(cx)).is_ok_and(|target| target.base == url) {
                    match result {
                        Ok((speech, cleanup)) if !speech.is_empty() => {
                            if draft.provider.supports_speech() {
                                let mut speech = speech;
                                if draft.provider == Provider::OpenRouter
                                    && !speech.iter().any(|m| m.top_pick)
                                {
                                    speech.splice(..0, default_speech_models(draft.provider));
                                }
                                draft.speech.fetched(speech);
                            }
                            draft.cleanup.fetched(cleanup);
                        }
                        Ok(_) => state.notice = Some("The service returned no models.".into()),
                        Err(reason) => state.notice = Some(reason),
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn persist_endpoint(&mut self, remove: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let mut next = self.settings.clone();
        let id = self.editing_id().map(str::to_owned).unwrap_or_else(|| {
            format!(
                "endpoint-{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            )
        });
        let old = next.endpoints.iter().find(|e| e.id == id).cloned();
        let old_key = old
            .as_ref()
            .and_then(|e| self.storage.secrets.endpoint_key_for(&id, &e.base_url));
        let draft = self.endpoint.as_ref().unwrap();
        let serves = Serves {
            speech: !remove && draft.speech.enabled,
            cleanup: !remove && draft.cleanup.enabled,
        };
        let secrets = &self.storage.secrets;
        if remove {
            next.endpoints.retain(|e| e.id != id);
            secrets
                .remove_endpoint_key(&id)
                .map_err(|e| e.to_string())?;
        } else {
            let config = self.endpoint_config(cx)?;
            let name = draft.name.read(cx).value().trim().to_owned();
            if name.is_empty() {
                return Err("Enter a name for the service.".into());
            }
            if !serves.speech && !serves.cleanup {
                return Err("Choose at least one role.".into());
            }
            let endpoint = RemoteEndpoint {
                id: id.clone(),
                name,
                provider: draft.provider,
                base_url: config.url,
                serves,
                speech_model: serves.speech.then(|| draft.speech.model.clone()),
                cleanup_model: serves.cleanup.then(|| draft.cleanup.model.clone()),
            };
            if let Some(key) = config.key {
                secrets
                    .set_endpoint_key_for(&id, &key, &endpoint.base_url)
                    .map_err(|e| e.to_string())?;
            } else if old_key.is_some() {
                secrets
                    .remove_endpoint_key(&id)
                    .map_err(|e| e.to_string())?;
            }
            if let Some(existing) = next.endpoints.iter_mut().find(|e| e.id == id) {
                *existing = endpoint;
            } else {
                next.endpoints.push(endpoint);
            }
            next.enabled = true;
        }
        for (ids, enabled) in [
            (&mut next.routes.speech, serves.speech),
            (&mut next.routes.cleanup, serves.cleanup),
        ] {
            if !enabled {
                ids.retain(|item| item != &id);
            } else if !ids.contains(&id) {
                let at = ids
                    .iter()
                    .position(|item| item == THIS_COMPUTER)
                    .unwrap_or(ids.len());
                ids.insert(at, id.clone());
            }
        }
        if let Err(reason) = self.save(next, cx) {
            let secrets = &self.storage.secrets;
            match (old, old_key) {
                (Some(e), Some(key)) => secrets.set_endpoint_key_for(&id, &key, &e.base_url),
                _ => secrets.remove_endpoint_key(&id),
            }
            .map_err(|_| format!("{reason} Could not restore the API key."))?;
            return Err(reason);
        }
        Ok(())
    }
}

pub(super) fn add_button(palette: Palette, devices: &Entity<Devices>, cx: &App) -> AnyElement {
    let state = devices.read(cx);
    let devices = devices.clone();
    ui::button(
        palette,
        hook::id("devices", "add-endpoint"),
        "Add API Service",
        Kind::Plain,
        Some(&state.focus.get("add-endpoint", cx)),
        true,
        move |window, cx| {
            devices.update(cx, |state, cx| {
                state.focus.opened_by("add-endpoint");
                state.open_endpoint(None, window, cx);
            });
        },
    )
    .into_any_element()
}

pub(super) fn reading(palette: Palette, state: &Devices, e: &RemoteEndpoint) -> panel::Reading {
    let ready = (!e.serves.speech || e.speech_model.is_some())
        && (!e.serves.cleanup || e.cleanup_model.is_some())
        && ((e.provider == Provider::Custom && !shared_address(&e.base_url))
            || state
                .storage
                .secrets
                .endpoint_key_for(&e.id, &e.base_url)
                .is_some());
    panel::Reading {
        word: if ready { "Ready" } else { "Not set up" },
        tone: if ready {
            palette.success
        } else {
            palette.error
        },
        latency: None,
    }
}

pub(super) fn row(
    palette: Palette,
    devices: &Entity<Devices>,
    e: &RemoteEndpoint,
    cx: &App,
) -> AnyElement {
    let state = devices.read(cx);
    let row = format!("device.{}", e.id);
    let control = format!("{row}.info");
    let subtitle = match (e.serves.speech, e.serves.cleanup) {
        (true, true) => "Speech-to-text and text cleanup",
        (true, false) => "Speech-to-text",
        _ => "Text cleanup",
    };
    let row_id = e.id.clone();
    let name = e.name.clone();
    let reading = reading(palette, state, e);
    let devices_open = devices.clone();
    let e = e.clone();
    let element = ui::row(palette)
        .id(hook::id("devices", &row))
        .test_support()
        .child(ui::icon(palette, IconName::Cloud))
        .child(ui::named_lines(
            palette,
            hook::id("devices", &format!("{row}.title")),
            e.name.clone(),
            Some((
                hook::id("devices", &format!("{row}.route")),
                subtitle.into(),
            )),
        ))
        .child(panel::latency_cell(palette, &row, None))
        .child(panel::device_status(
            palette, devices, state, &row_id, &reading, cx,
        ))
        .child(ui::icon_button_enabled(
            palette,
            hook::id("devices", &control),
            IconName::Info,
            format!("{} details", e.name),
            "Details",
            &state.focus.get(&control, cx),
            state.settings.enabled,
            move |window, cx| {
                devices_open.update(cx, |state, cx| {
                    state.focus.opened_by(&control);
                    state.open_endpoint(Some(&e), window, cx)
                });
            },
        ));
    panel::device_actions(
        element,
        devices,
        state,
        row_id,
        palette,
        IconName::Cloud,
        name,
    )
}

/// The line under the two switches. Why the button is gray comes before why a switch is.
pub(super) fn roles_help(draft: &Draft) -> Option<&'static str> {
    if !draft.speech.enabled && !draft.cleanup.enabled {
        Some("Turn on at least one to continue.")
    } else if !draft.provider.supports_speech() {
        Some("Claude does not offer speech-to-text")
    } else {
        None
    }
}

fn role_row(
    palette: Palette,
    devices: &Entity<Devices>,
    draft: &Draft,
    kind: ModelKind,
    cx: &App,
) -> AnyElement {
    let state = devices.read(cx);
    let (role, key, label, path, available) = match kind {
        ModelKind::Speech => (
            &draft.speech,
            "endpoint.speech",
            "Speech-to-text",
            "/v1/audio/transcriptions",
            draft.provider.supports_speech(),
        ),
        ModelKind::Cleanup => (
            &draft.cleanup,
            "endpoint.cleanup",
            "Text cleanup",
            if check_url(&draft.address(cx)).is_ok_and(|url| url.is_anthropic()) {
                "/v1/messages"
            } else {
                "/v1/chat/completions"
            },
            true,
        ),
    };
    let picker = Picker::EndpointModel(kind);
    let menu = (state.menu == Some(picker)).then(|| {
        let choose = {
            let devices = devices.clone();
            move |id: String, cx: &mut App| {
                devices.update(cx, |state, cx| {
                    let role = state.endpoint.as_mut().unwrap().role_mut(kind);
                    role.model = id;
                    role.selected = true;
                    cx.notify();
                });
            }
        };
        let custom = choose.clone();
        let mut menu = ui::Menu::new(
            hook::id("devices", &format!("{key}.list")),
            sheet::close_menu(devices),
        )
        .always_searchable()
        .custom_query(
            &state.focus.get(&format!("{key}.custom"), cx),
            move |query, _, cx| custom(query, cx),
        );
        for (index, model) in role.models.iter().enumerate() {
            let option = format!("{key}.{index}");
            let id = model.id.clone();
            let pick = choose.clone();
            let detail = if model.name != id {
                Some(model.name.clone())
            } else {
                None
            };
            let title = if model.top_pick {
                format!("{id} (recommended)")
            } else {
                id.clone()
            };
            menu = menu.option(
                hook::id("devices", &option),
                title,
                detail,
                id == role.model,
                &state.focus.get(&option, cx),
                move |_, cx| pick(id.clone(), cx),
            );
        }
        menu
    });
    let toggle = sheet::toggle(devices, picker);
    let focus = state.focus.get(key, cx);
    let button = ui::pop_up(
        palette,
        ui::PopUp {
            id: hook::id("devices", key),
            label,
            current: if available {
                role.model.clone()
            } else {
                "Unavailable".into()
            },
            enabled: available && role.enabled,
            focus: &focus,
            menu,
        }
        .width(size::FIELD_WIDTH),
        {
            let focus = focus.clone();
            move |window, cx| {
                window.focus(&focus, cx);
                toggle(cx);
            }
        },
    );
    let switch = format!("{key}.enabled");
    let devices = devices.clone();
    let control = ui::switch(
        palette,
        hook::id("devices", &switch),
        label,
        role.enabled,
        available,
        &state.focus.get(&switch, cx),
        move |_, cx| {
            devices.update(cx, |state, cx| {
                let role = state.endpoint.as_mut().unwrap().role_mut(kind);
                role.enabled = !role.enabled;
                state.menu = None;
                cx.notify();
            })
        },
    );
    ui::labeled_row(
        palette,
        hook::id("devices", &format!("{key}.row")),
        label,
        Some(path.into()),
        div()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(button)
            .child(control),
    )
}

pub(super) fn render(
    palette: Palette,
    devices: &Entity<Devices>,
    editing: bool,
    cx: &App,
) -> sheet::Page {
    let state = devices.read(cx);
    let draft = state.endpoint.as_ref().unwrap();
    let menu = (state.menu == Some(Picker::Provider)).then(|| {
        Provider::ALL.into_iter().fold(
            ui::Menu::new(
                hook::id("devices", "endpoint.provider.list"),
                sheet::close_menu(devices),
            ),
            |menu, provider| {
                let key = format!("endpoint.provider.{}", provider.key());
                let devices = devices.clone();
                menu.option(
                    hook::id("devices", &key),
                    provider.label(),
                    None,
                    provider == draft.provider,
                    &state.focus.get(&key, cx),
                    move |window, cx| {
                        devices.update(cx, |state, cx| {
                            state
                                .endpoint
                                .as_mut()
                                .unwrap()
                                .change_provider(provider, window, cx);
                            state.notice = None;
                            cx.notify();
                        });
                    },
                )
            },
        )
    });
    let mut fields = vec![
        ui::menu_row(
            palette,
            draft.provider.base_url(),
            ui::PopUp {
                id: hook::id("devices", "endpoint.provider"),
                label: "Provider",
                current: draft.provider.label().into(),
                enabled: true,
                focus: &state.focus.get("endpoint.provider", cx),
                menu,
            },
            sheet::toggle(devices, Picker::Provider),
        ),
        ui::field_row(
            palette,
            hook::id("devices", "endpoint.name"),
            "Name",
            "",
            &draft.name,
            None,
        ),
    ];
    if draft.provider == Provider::Custom {
        fields.push(ui::field_row(
            palette,
            hook::id("devices", "endpoint.url"),
            "Base URL",
            "Ends in /v1",
            &draft.url,
            None,
        ));
    }
    let saved = state.editing_id().is_some_and(|id| {
        state
            .storage
            .secrets
            .endpoint_key_for(id, &draft.address(cx))
            .is_some()
    });
    fields.push(ui::field_row(
        palette,
        hook::id("devices", "endpoint.key"),
        "API key",
        if saved {
            "Saved in a private file"
        } else if shared_address(&draft.address(cx)) {
            "Key from the server owner"
        } else if draft.provider == Provider::Custom {
            "Optional"
        } else {
            "Kept in a private file"
        },
        &draft.key,
        None,
    ));
    let fetch = devices.clone();
    let heading = div()
        .flex()
        .items_center()
        .justify_between()
        .pr(px(size::ROW_PADDING))
        .child(ui::heading(
            palette,
            hook::id("devices", "endpoint.roles.heading"),
            "Use this service for",
        ))
        .child(ui::button(
            palette,
            hook::id("devices", "endpoint.fetch"),
            if draft.fetching.is_some() {
                "Loading…"
            } else {
                "Load Model List"
            },
            Kind::Plain,
            Some(&state.focus.get("endpoint.fetch", cx)),
            draft.fetching.is_none() && state.transport.is_some(),
            move |_, cx| fetch.update(cx, |state, cx| state.fetch_endpoint(cx)),
        ));
    let mut body = vec![
        sheet::section(palette, "endpoint.fields", fields, None),
        heading.into_any_element(),
    ];
    body.extend(sheet::notice(palette, state));
    body.push(sheet::section(
        palette,
        "endpoint.roles",
        vec![
            role_row(palette, devices, draft, ModelKind::Speech, cx),
            role_row(palette, devices, draft, ModelKind::Cleanup, cx),
        ],
        roles_help(draft).map(Into::into),
    ));
    let submit = |remove| {
        let devices = devices.clone();
        move |window: &mut Window, cx: &mut App| {
            let saved = devices.update(cx, |state, cx| match state.persist_endpoint(remove, cx) {
                Ok(()) => true,
                Err(reason) => {
                    state.notice = Some(reason);
                    cx.notify();
                    false
                }
            });
            if saved {
                sheet::close(&devices, window, cx);
            }
        }
    };
    let cancel = devices.clone();
    let title = if editing {
        "Edit API Service"
    } else {
        "Add API Service"
    };
    sheet::Page {
        title: title.into(),
        label: title.into(),
        subtitle: "The service receives audio for speech and text for cleanup.".into(),
        body,
        left: editing.then(|| {
            ui::button(
                palette,
                hook::id("devices", "endpoint.remove"),
                "Remove",
                Kind::Plain,
                Some(&state.focus.get("endpoint.remove", cx)),
                true,
                submit(true),
            )
            .into_any_element()
        }),
        right: ui::same_width(None, || {
            vec![
                ui::button(
                    palette,
                    hook::id("devices", "endpoint.cancel"),
                    "Cancel",
                    Kind::Plain,
                    Some(&state.focus.get(focus::DONE, cx)),
                    true,
                    move |window, cx| sheet::close(&cancel, window, cx),
                )
                .into_any_element(),
                ui::button(
                    palette,
                    hook::id("devices", "endpoint.save"),
                    if editing { "Save" } else { "Add API Service" },
                    Kind::Default,
                    Some(&state.focus.get("endpoint.save", cx)),
                    draft.speech.enabled || draft.cleanup.enabled,
                    submit(false),
                )
                .into_any_element(),
            ]
        }),
    }
}
