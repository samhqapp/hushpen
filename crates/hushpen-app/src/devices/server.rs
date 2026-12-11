//! The parts of the Details sheet only a server has (D-59): what it holds in memory, with Load
//! and Unload, and the Load before you speak switch over its unload rule.

use super::Devices;
use super::sheet;
use crate::hook;
use crate::theme::{Palette, space};
use crate::ui::{self, Kind};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, Rgba, Role,
    SharedString, StatefulInteractiveElement, Styled, div, px,
};
use hushpen_core::remote::UnloadRule;
use hushpen_core::remote::manage::{InMemory, MemoryState, Part};
use hushpen_store::settings::RemoteDevice;

/// "1.1 GB", as the sheet shows memory.
pub(super) fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// The short name of the catalog model with this file, such as "S1-mini".
fn model_name(file: &str) -> Option<String> {
    hushpen_core::catalog::embedded()
        .models()
        .find(|entry| entry.files.iter().any(|item| item.file == file))
        .map(|entry| {
            let name = entry.name.as_str();
            name.split_once(" by ")
                .map_or(name, |(model, _)| model)
                .to_owned()
        })
}

/// What one part runs on the server: its model name and the memory it needs.
fn part_model(state: &Devices, id: &str, part: Part) -> (String, u64) {
    let memory = state.memory.status.as_ref().map(|status| match part {
        Part::Speech => &status.speech,
        Part::Cleanup => &status.cleanup,
    });
    let file = memory
        .and_then(|memory| memory.file.clone())
        .or_else(|| state.memory_file(id, part));
    let need = memory.map_or(0, |memory| memory.need.max(memory.bytes));
    let need = if need > 0 {
        need
    } else {
        let catalog = hushpen_core::catalog::embedded();
        file.as_deref()
            .and_then(|file| {
                catalog
                    .models()
                    .find(|entry| entry.files.iter().any(|item| item.file == file))
            })
            .map_or(0, |entry| entry.bytes())
    };
    let name = file
        .as_deref()
        .and_then(model_name)
        .unwrap_or_else(|| "No model".into());
    (name, need)
}

/// One row: a title, a line under it in `tone`, then `trailing`.
fn line(
    palette: Palette,
    id: SharedString,
    title: &'static str,
    detail: String,
    tone: Rgba,
    trailing: AnyElement,
) -> AnyElement {
    ui::row(palette)
        .id(id.clone())
        .test_support()
        .child(
            ui::text_column()
                .child(ui::title(palette).child(title))
                .child(
                    ui::secondary(palette)
                        .id(SharedString::from(format!("{id}.detail")))
                        .test_support()
                        // It says what the model does now, and turns into the failure.
                        .role(Role::Status)
                        .aria_label(detail.clone())
                        .text_color(tone)
                        .child(detail),
                ),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(trailing),
        )
        .into_any_element()
}

fn word(palette: Palette, id: SharedString, text: &'static str, tone: Rgba) -> AnyElement {
    ui::value(palette)
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(text)
        .text_color(tone)
        .child(text)
        .into_any_element()
}

/// In memory: for speech and cleanup, the model, its memory, its state, and Load or Unload.
/// Load always forces: it ignores the 10% rule.
pub(super) fn in_memory(
    palette: Palette,
    devices: &Entity<Devices>,
    device: &RemoteDevice,
    cx: &App,
) -> AnyElement {
    let state = devices.read(cx);
    let id = device.device.id.clone();
    let name = device.device.name.clone();
    let rows = match (&state.memory.status, &state.memory.error) {
        (None, Some(error)) => vec![ui::notice_row(
            palette,
            hook::id("devices", "memory.error"),
            error.clone(),
            ui::Notice::Failure,
            None,
        )],
        (None, None) => vec![ui::notice_row(
            palette,
            hook::id("devices", "memory.reading"),
            format!("Reading what {name} holds in memory\u{2026}"),
            ui::Notice::Info,
            None,
        )],
        (Some(status), _) => [
            (Part::Speech, "Speech to Text", &status.speech),
            (Part::Cleanup, "Text cleanup", &status.cleanup),
        ]
        .into_iter()
        .map(|(part, title, memory)| part_row(palette, devices, &id, part, title, memory, cx))
        .chain(state.memory.failed.clone().map(|failed| {
            ui::notice_row(
                palette,
                hook::id("devices", "memory.failed"),
                failed,
                ui::Notice::Failure,
                None,
            )
        }))
        .collect(),
    };
    ui::titled_section(
        palette,
        hook::id("devices", "memory.heading"),
        "In memory",
        ui::group(hook::id("devices", "memory"), palette, rows),
        None,
    )
}

fn part_row(
    palette: Palette,
    devices: &Entity<Devices>,
    id: &str,
    part: Part,
    title: &'static str,
    memory: &InMemory,
    cx: &App,
) -> AnyElement {
    let state = devices.read(cx);
    let key = match part {
        Part::Speech => "speech",
        Part::Cleanup => "cleanup",
    };
    let (model, need) = part_model(state, id, part);
    let pending = state.memory.pending.filter(|(pending, _)| *pending == part);
    let shown = match pending {
        Some((_, true)) => MemoryState::Loading,
        Some((_, false)) => MemoryState::NotLoaded,
        None => memory.state,
    };
    let (detail, tone) = match shown {
        MemoryState::Loaded => (
            format!(
                "{model} \u{b7} {} in memory",
                gigabytes(memory.bytes.max(need))
            ),
            palette.label_secondary,
        ),
        MemoryState::Failed => (
            memory
                .detail
                .clone()
                .unwrap_or_else(|| format!("{model} could not load.")),
            palette.error,
        ),
        _ => (
            format!("{model} \u{b7} needs {}", gigabytes(need)),
            palette.label_secondary,
        ),
    };
    let (status, status_tone, action, load) = match shown {
        MemoryState::Loaded => ("Loaded", palette.success, "Unload", false),
        MemoryState::Loading => ("Loading\u{2026}", palette.label_secondary, "Cancel", false),
        MemoryState::Failed => ("Failed", palette.error, "Try Again", true),
        MemoryState::NotLoaded => ("Not loaded", palette.label_secondary, "Load", true),
    };
    let button = {
        let (devices, id) = (devices.clone(), id.to_owned());
        let cancel = shown == MemoryState::Loading;
        ui::button(
            palette,
            hook::id("devices", &format!("memory.{key}.action")),
            action,
            Kind::Plain,
            Some(&state.focus.get(&format!("memory.{key}"), cx)),
            // A pending Unload has nothing to stop.
            !matches!(pending, Some((_, false))),
            move |_, cx| {
                devices.update(cx, |state, cx| {
                    if cancel {
                        state.memory_cancel(&id, part, cx);
                    } else {
                        state.memory_action(&id, part, load, cx);
                    }
                })
            },
        )
        .into_any_element()
    };
    line(
        palette,
        hook::id("devices", &format!("memory.{key}")),
        title,
        detail,
        tone,
        div()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(word(
                palette,
                hook::id("devices", &format!("memory.{key}.state")),
                status,
                status_tone,
            ))
            .child(button)
            .into_any_element(),
    )
}

/// The Load before you speak switch: on keeps the speech model in memory at all times.
pub(super) fn keep_row(
    palette: Palette,
    devices: &Entity<Devices>,
    device: &RemoteDevice,
    cx: &App,
) -> AnyElement {
    let state = devices.read(cx);
    let id = device.device.id.clone();
    let on = device.unload_rule == UnloadRule::KeepLoaded;
    let (model, need) = part_model(state, &id, Part::Speech);
    let speech = state.memory.status.as_ref().map(|status| &status.speech);
    let loading = state.memory.pending == Some((Part::Speech, true))
        || speech.is_some_and(|speech| speech.state == MemoryState::Loading);
    let failed = speech.is_some_and(|speech| speech.state == MemoryState::Failed);
    let free = state
        .memory
        .status
        .as_ref()
        .map_or(0, |status| status.available);
    let (detail, tone) = match (on, loading, failed) {
        (false, _, _) => (
            format!(
                "Dictation starts at once. Uses about {} while on.",
                gigabytes(need)
            ),
            palette.label_secondary,
        ),
        (true, true, _) => (
            format!("Loading {model}\u{2026} uses about {}", gigabytes(need)),
            palette.label_secondary,
        ),
        (true, false, true) => (
            format!(
                "Could not load: {} free, it needs {}.",
                gigabytes(free),
                gigabytes(need)
            ),
            palette.error,
        ),
        (true, false, false) => (
            format!("{model} is ready. Uses about {} while on.", gigabytes(need)),
            palette.label_secondary,
        ),
    };
    let retry = (on && failed && !loading).then(|| {
        let (devices, id) = (devices.clone(), id.clone());
        ui::button(
            palette,
            hook::id("devices", "keep.retry"),
            "Try Again",
            Kind::Plain,
            Some(&state.focus.get("keep.retry", cx)),
            true,
            move |_, cx| devices.update(cx, |state, cx| state.retry_keep(&id, cx)),
        )
        .into_any_element()
    });
    let switch = {
        let devices = devices.clone();
        ui::switch(
            palette,
            hook::id("devices", "keep"),
            "Load before you speak",
            on,
            !state.busy,
            &state.focus.get("keep", cx),
            move |_, cx| devices.update(cx, |state, cx| state.set_keep(&id, !on, cx)),
        )
        .into_any_element()
    };
    line(
        palette,
        hook::id("devices", "keep.row"),
        "Load before you speak",
        detail,
        tone,
        div()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .children(retry)
            .child(switch)
            .into_any_element(),
    )
}

/// While Load before you speak is on, When idle reads "Keep in memory" and both rows are dim.
pub(super) fn kept_rows(palette: Palette, devices: &Entity<Devices>, cx: &App) -> Vec<AnyElement> {
    let state = devices.read(cx);
    let rows = [
        (
            "rule",
            "When idle",
            "Keep in memory",
            "Stays loaded while Load before you speak is on",
        ),
        (
            "idleTime",
            "Idle time",
            "15 minutes",
            "How long it waits before it unloads",
        ),
    ];
    rows.into_iter()
        .map(|(key, label, current, detail)| {
            ui::menu_row(
                palette,
                detail,
                ui::PopUp {
                    id: hook::id("devices", key),
                    label,
                    current: current.to_owned(),
                    enabled: false,
                    focus: &state.focus.get(key, cx),
                    menu: None,
                },
                sheet::close_menu(devices),
            )
        })
        .collect()
}
