//! Add a Device > Online cleanup: the service, its API key in the secrets file, and the free
//! models of OpenRouter with the last cleanup time of each. Add puts online cleanup into the
//! Text cleanup route before this computer.

use super::sheet;
use super::{Devices, Picker, focus};
use crate::hook;
use crate::theme::{Palette, radius, space};
use crate::ui::{self, Kind, Notice};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::gpui::accesskit::Toggled;
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window, div, px, svg,
};
use hushpen_core::online::Service;

/// What leaves this computer, and what staying off it saves.
pub(super) const MEMORY_NOTE: &str = if cfg!(target_os = "macos") {
    "Running cleanup on a server or online saves memory on this Mac and can be faster on slower \
     computers."
} else {
    "Running cleanup on a server or online saves memory on this computer and can be faster on \
     slower computers."
};

pub(super) fn privacy_note(service: Service) -> String {
    match service {
        Service::OpenRouter => {
            "Online cleanup sends your text to OpenRouter and the company that runs the model."
                .into()
        }
        _ => "Online cleanup sends your text to the service at this address.".into(),
    }
}

pub(super) fn body(palette: Palette, devices: &Entity<Devices>, cx: &App) -> Vec<AnyElement> {
    let state = devices.read(cx);
    let preset = state.online_service;
    let openrouter = preset == Service::OpenRouter;
    let (url, key, model) = (
        state.online_url.clone(),
        state.online_key.clone(),
        state.online_model_input.clone(),
    );
    let key_set = state.draft_key_saved(cx);
    let menu = (state.menu == Some(Picker::Service)).then(|| {
        Service::ALL.iter().fold(
            ui::Menu::new(
                hook::id("devices", "service.list"),
                sheet::close_menu(devices),
            ),
            |menu, &choice| {
                let option = format!("service.{}", choice.key());
                let devices = devices.clone();
                menu.option(
                    hook::id("devices", &option),
                    choice.label(),
                    None,
                    choice == preset,
                    &state.focus.get(&option, cx),
                    move |_, cx| devices.update(cx, |state, cx| state.set_service(choice, cx)),
                )
            },
        )
    });
    let mut service = vec![ui::menu_row(
        palette,
        "Text cleanup only",
        ui::PopUp {
            id: hook::id("devices", "service"),
            label: "Service",
            current: preset.label().to_owned(),
            enabled: true,
            focus: &state.focus.get("service", cx),
            menu,
        },
        sheet::toggle(devices, Picker::Service),
    )];
    if !openrouter {
        service.push(ui::field_row(
            palette,
            hook::id("devices", "online.url"),
            "Address",
            "Ends in /v1",
            &url,
            None,
        ));
    }
    service.push(ui::field_row(
        palette,
        hook::id("devices", "online.key"),
        "API key",
        if key_set {
            "Saved in a private file"
        } else {
            "Kept in a private file"
        },
        &key,
        None,
    ));
    if !openrouter {
        service.push(ui::field_row(
            palette,
            hook::id("devices", "online.model"),
            "Model",
            "The name the service uses",
            &model,
            None,
        ));
    }
    let missing = state.draft_missing(cx).map(str::to_owned);
    let mut body = vec![sheet::section(palette, "online.service", service, missing)];
    if openrouter {
        body.push(models_heading(palette, devices, state, cx));
        body.push(sheet::section(
            palette,
            "online.models",
            model_rows(palette, devices, state, cx),
            Some("Free models allow 20 cleanups a minute and 50 a day.".into()),
        ));
    }
    body.push(sheet::section(
        palette,
        "online.note",
        vec![ui::notice_row(
            palette,
            hook::id("devices", "online.note.text"),
            format!("{MEMORY_NOTE} {}", privacy_note(preset)),
            Notice::Info,
            None,
        )],
        None,
    ));
    body
}

/// "Free models from OpenRouter" with Refresh at its end.
fn models_heading(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    cx: &App,
) -> AnyElement {
    let refresh = {
        let devices = devices.clone();
        move |_: &mut Window, cx: &mut App| {
            devices.update(cx, |state, cx| state.refresh_models(true, cx))
        }
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(crate::theme::size::ROW_PADDING))
        .child(
            ui::secondary(palette)
                .id(hook::id("devices", "online.models.heading"))
                .test_support()
                .role(Role::Heading)
                .aria_label("Free models from OpenRouter")
                .child("Free models from OpenRouter"),
        )
        .child(ui::button(
            palette,
            hook::id("devices", "online.refresh"),
            if state.fetching {
                "Loading…"
            } else {
                "Refresh"
            },
            Kind::Plain,
            Some(&state.focus.get("online.refresh", cx)),
            !state.fetching,
            refresh,
        ))
        .into_any_element()
}

/// One row for each free model: a radio, its name over its id, a Free tag, and its last time.
fn model_rows(
    palette: Palette,
    devices: &Entity<Devices>,
    state: &Devices,
    cx: &App,
) -> Vec<AnyElement> {
    let chosen = state.online_pick.clone();
    let mut rows: Vec<AnyElement> = state
        .online
        .models
        .iter()
        .enumerate()
        .map(|(at, model)| {
            let key = format!("online.model.{at}");
            let picked = model.id == chosen;
            let speed = state
                .online
                .speeds
                .get(&model.id)
                .map(|ms| format!("{:.1} s", f64::from(*ms) / 1000.0))
                .unwrap_or_default();
            let pick = {
                let (devices, id) = (devices.clone(), model.id.clone());
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    devices.update(cx, |state, cx| state.pick_online_model(&id, cx))
                }
            };
            let (radio, tone) = if picked {
                (IconName::CircleDot, palette.label)
            } else {
                (IconName::Circle, palette.label_tertiary)
            };
            let row_id = hook::id("devices", &key);
            ui::row(palette)
                .relative()
                .child(ui::hover_fill(&row_id, palette.hover(), 0.0))
                .id(row_id)
                .test_support()
                .role(Role::RadioButton)
                .aria_toggled(if picked {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .aria_label(model.name.clone())
                .track_focus(&state.focus.get(&key, cx))
                .cursor_pointer()
                .active(move |style| style.bg(palette.hover()))
                .on_click(pick)
                .child(
                    svg()
                        .path(radio.path())
                        .flex_none()
                        .size(px(crate::theme::size::NAV_ICON))
                        .text_color(tone),
                )
                .child(ui::named_lines(
                    palette,
                    hook::id("devices", &format!("{key}.title")),
                    model.name.clone(),
                    Some((hook::id("devices", &format!("{key}.id")), model.id.clone())),
                ))
                .child(free_tag(palette, &key))
                .child(
                    ui::value(palette)
                        .w(px(crate::theme::size::DEVICE_LATENCY_WIDTH))
                        .text_right()
                        .child(speed),
                )
                .into_any_element()
        })
        .collect();
    if rows.is_empty() {
        let text = if state.fetching {
            "Loading the free models…"
        } else {
            "No free models yet. Refresh loads the list."
        };
        rows.push(ui::notice_row(
            palette,
            hook::id("devices", "online.models.empty"),
            text.into(),
            Notice::Info,
            None,
        ));
    }
    rows
}

fn free_tag(palette: Palette, row: &str) -> impl IntoElement {
    let mut tint = palette.label_secondary;
    tint.a = 0.16;
    ui::secondary(palette)
        .id(hook::id("devices", &format!("{row}.free")))
        .test_support()
        .role(Role::Status)
        .aria_label("Free")
        .flex_none()
        .px(px(space::XS + space::XXS))
        .rounded(px(radius::BUTTON))
        .bg(tint)
        .child("Free")
}

/// Cancel, then Add or Save. Cancel has the focus as the sheet opens.
pub(super) fn buttons(palette: Palette, devices: &Entity<Devices>, cx: &App) -> Vec<AnyElement> {
    let state = devices.read(cx);
    let cancel = {
        let devices = devices.clone();
        move |window: &mut Window, cx: &mut App| sheet::close(&devices, window, cx)
    };
    let add = {
        let devices = devices.clone();
        move |window: &mut Window, cx: &mut App| {
            let added = devices.update(cx, |state, cx| state.add_online(cx));
            if added.is_ok() {
                sheet::close(&devices, window, cx);
            }
        }
    };
    vec![
        ui::button(
            palette,
            hook::id("devices", "online.cancel"),
            "Cancel",
            Kind::Plain,
            Some(&state.focus.get(focus::DONE, cx)),
            true,
            cancel,
        )
        .into_any_element(),
        ui::button(
            palette,
            hook::id("devices", "online.add"),
            if state.has_online() { "Save" } else { "Add" },
            Kind::Default,
            Some(&state.focus.get("online.add", cx)),
            state.draft_missing(cx).is_none(),
            add,
        )
        .into_any_element(),
    ]
}

/// Remove, at the start of the buttons while online cleanup is in the route.
pub(super) fn remove(palette: Palette, devices: &Entity<Devices>, cx: &App) -> Option<AnyElement> {
    let state = devices.read(cx);
    if !state.has_online() {
        return None;
    }
    let devices = devices.clone();
    Some(
        ui::button(
            palette,
            hook::id("devices", "online.remove"),
            "Remove",
            Kind::Plain,
            Some(&state.focus.get("online.remove", cx)),
            true,
            move |window, cx| {
                let removed = devices.update(cx, |state, cx| state.remove_online(cx));
                if removed.is_ok() {
                    sheet::close(&devices, window, cx);
                }
            },
        )
        .into_any_element(),
    )
}
