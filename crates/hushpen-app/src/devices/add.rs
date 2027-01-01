//! Add a Device: Remote | Online cleanup. Remote lists the SSH and Tailscale machines and sets
//! one up over SSH, showing each step.

use super::sheet::{self, Page};
use super::{AddMethod, Devices, Request, focus};
use crate::device_ssh::Step;
use crate::hook;
use crate::theme::{Palette, size, space};
use crate::ui::{self, Kind};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, div, px, svg,
};
use hushpen_core::remote::RemoteHost;
use hushpen_store::settings::Transport;

const METHODS: [(AddMethod, &str, &str); 2] = [
    (AddMethod::Remote, "remote", "Remote"),
    (AddMethod::Online, "online", "Online cleanup"),
];

/// The steps of a server setup, in the order the service reports them.
const STEPS: [Step; 6] = [
    Step::Connecting,
    Step::Downloading,
    Step::Verifying,
    Step::Installing,
    Step::Starting,
    Step::Pairing,
];

pub(super) fn render(
    palette: Palette,
    devices: &Entity<Devices>,
    method: AddMethod,
    cx: &App,
) -> Page {
    let state = devices.read(cx);
    let mut body = vec![methods(palette, devices, method, cx)];
    body.extend(sheet::notice(palette, state));
    match method {
        AddMethod::Remote => body.extend(remote(palette, devices, cx)),
        AddMethod::Online => body.extend(super::online::body(palette, devices, cx)),
    }
    let online = method == AddMethod::Online;
    let failed = !online && state.setup_failed();
    let right = ui::same_width(None, || {
        if online {
            return super::online::buttons(palette, devices, cx);
        }
        let retry = failed.then(|| {
            let press = Devices::retry_setup;
            setup_button(palette, devices, "add.retry", "Try Again", press, cx)
        });
        let done = sheet::done(palette, devices, cx);
        retry.into_iter().chain([done]).collect()
    });
    Page {
        title: "Add a Device".into(),
        subtitle: if online {
            "A server you own, or an online cleanup service.".into()
        } else {
            "Pick where to look. Hushpen sets up what it finds.".into()
        },
        label: "Add a Device".into(),
        body,
        left: if online {
            super::online::remove(palette, devices, cx)
        } else {
            failed.then(|| {
                let press = Devices::show_hosts;
                setup_button(palette, devices, "add.back", "Back", press, cx)
            })
        },
        right,
    }
}

/// A button under the steps of a failed setup. Done takes the focus, since the button goes away.
fn setup_button(
    palette: Palette,
    devices: &Entity<Devices>,
    key: &str,
    label: &'static str,
    press: fn(&mut Devices, &mut Context<Devices>),
    cx: &App,
) -> AnyElement {
    let focus = devices.read(cx).focus.get(key, cx);
    let devices = devices.clone();
    ui::button(
        palette,
        hook::id("devices", key),
        label,
        Kind::Plain,
        Some(&focus),
        true,
        move |window, cx| {
            devices.update(cx, |state, cx| {
                press(state, cx);
                window.focus(&state.focus.get(focus::DONE, cx), cx);
            })
        },
    )
    .into_any_element()
}

/// Remote and Online cleanup, centered over the groups. Picking the open tab looks again.
fn methods(palette: Palette, devices: &Entity<Devices>, method: AddMethod, cx: &App) -> AnyElement {
    let chosen = METHODS
        .iter()
        .find(|(each, ..)| *each == method)
        .map_or("remote", |(_, key, _)| *key);
    let choices = METHODS.map(|(_, key, label)| (key, label));
    let devices = devices.clone();
    let focus = devices.read(cx).focus.get("method", cx);
    div()
        .flex()
        .justify_center()
        .child(ui::segmented(
            palette,
            hook::id("devices", "method"),
            "Kind of device to add",
            &choices,
            size::SEGMENT_WIDTH,
            chosen,
            &focus,
            move |key, _, cx| {
                let Some(&(next, ..)) = METHODS.iter().find(|(_, each, _)| *each == key) else {
                    return;
                };
                devices.update(cx, |state, cx| {
                    if next == method {
                        match next {
                            AddMethod::Remote => state.request(Request::Hosts, cx),
                            AddMethod::Online => state.refresh_models(true, cx),
                        }
                    } else {
                        state.select_method(next, cx);
                    }
                });
            },
        ))
        .into_any_element()
}

/// A machine: its icon, its name over where it was found, and an action.
fn device_line(
    palette: Palette,
    key: &str,
    icon: IconName,
    name: String,
    detail: String,
    trailing: AnyElement,
) -> AnyElement {
    ui::row(palette)
        .id(hook::id("devices", key))
        .test_support()
        .child(ui::icon(palette, icon))
        .child(ui::named_lines(
            palette,
            hook::id("devices", &format!("{key}.title")),
            name,
            Some((hook::id("devices", &format!("{key}.detail")), detail)),
        ))
        .child(trailing)
        .into_any_element()
}

/// The SSH target of a machine: its alias, else its address.
fn target(host: &RemoteHost) -> String {
    host.ssh_alias
        .clone()
        .unwrap_or_else(|| host.address.clone())
}

/// Every machine Hushpen can reach, and a field for any other, or the steps of the setup once
/// one runs.
fn remote(palette: Palette, devices: &Entity<Devices>, cx: &App) -> Vec<AnyElement> {
    let state = devices.read(cx);
    if state.busy || !state.progress.is_empty() {
        return vec![steps(palette, state)];
    }
    let setup = |control: String, host: String| {
        let devices = devices.clone();
        ui::button(
            palette,
            hook::id("devices", &control),
            "Set Up",
            Kind::Plain,
            Some(&state.focus.get(&control, cx)),
            !state.busy && !host.is_empty(),
            move |window, cx| {
                devices.update(cx, |state, cx| {
                    state.request(Request::SetupSsh { host: host.clone() }, cx);
                    window.focus(&state.focus.get(focus::DONE, cx), cx);
                })
            },
        )
        .into_any_element()
    };
    let saved = |host: &str| {
        state.settings.devices.iter().any(
            |device| matches!(&device.transport, Transport::Ssh { host: saved, .. } if saved == host),
        )
    };
    let query = state.search.read(cx).value().to_string();
    // `room`: the row only holds the place of a machine the search hides, so it gets no Set Up.
    // A hidden button is never painted, yet it stayed a tab stop nobody could see.
    let host_line = |host: &RemoteHost, key: &str, room: bool| {
        let target = target(host);
        let trailing = if saved(&target) {
            ui::value(palette).child("Added").into_any_element()
        } else if room {
            div()
                .flex_none()
                .h(px(size::BUTTON_HEIGHT))
                .into_any_element()
        } else {
            setup(format!("add.ssh.{}", host.name), target)
        };
        device_line(
            palette,
            &format!("{key}.{}", host.name),
            IconName::Server,
            host.name.clone(),
            host.secondary_line(),
            trailing,
        )
    };
    let (shown, hidden): (Vec<&RemoteHost>, Vec<&RemoteHost>) = state
        .hosts
        .iter()
        .partition(|host| host_matches(host, &query));
    let mut rows: Vec<AnyElement> = shown
        .iter()
        .map(|host| host_line(host, "add.host", false))
        .collect();
    // A machine the search hides keeps its room under the list, so the sheet, which sits in
    // the middle of the window, does not move while you type.
    let room = div()
        .w_full()
        .flex()
        .flex_col()
        .invisible()
        .children(hidden.iter().flat_map(|host| {
            [
                ui::line(palette).into_any_element(),
                host_line(host, "add.room", true),
            ]
        }));
    let typed = RemoteHost::typed(state.host.read(cx).value().as_ref()).map(|host| host.address);
    // The label and its line need room, so the field is narrower than a field row's.
    rows.push(ui::labeled_row(
        palette,
        hook::id("devices", "host.row"),
        "Another machine",
        Some("Host name or address".into()),
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(div().w(px(size::HOST_FIELD_WIDTH)).child(ui::field(
                palette,
                hook::id("devices", "host"),
                "Another machine",
                &state.host,
            )))
            .child(setup("add.ssh.typed".into(), typed.unwrap_or_default())),
    ));
    // With no match the help line says so, in place, so nothing moves.
    let help = if shown.is_empty() && !hidden.is_empty() {
        format!("No machines match \"{}\".", query.trim())
    } else {
        "From your SSH config and Tailscale. A machine in both is listed once.".into()
    };
    let list = sheet::section(palette, "add.hosts", rows, Some(help));
    if state.hosts.is_empty() {
        return vec![list];
    }
    let search = div().w_full().child(ui::search_field(
        palette,
        hook::id("devices", "add.search"),
        "Search machines",
        &state.search,
    ));
    let list = div().w_full().flex().flex_col().child(list).child(room);
    vec![search.into_any_element(), list.into_any_element()]
}

/// Whether every word of `query` is in the machine's name, address, SSH alias, or where it was
/// found. Case does not matter; an empty query keeps every machine.
pub(super) fn host_matches(host: &RemoteHost, query: &str) -> bool {
    let haystack = format!(
        "{} {} {} {}",
        host.name,
        host.address,
        host.ssh_alias.as_deref().unwrap_or_default(),
        host.secondary_line()
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|word| haystack.contains(&word.to_lowercase()))
}

/// The steps of a server setup, with the failed one marked.
fn steps(palette: Palette, state: &Devices) -> AnyElement {
    let current = STEPS
        .iter()
        .position(|step| state.progress.last().is_some_and(|s| s == step.label()))
        .unwrap_or(0);
    let failed = !state.busy && state.notice.is_some();
    let rows = STEPS
        .iter()
        .enumerate()
        .filter(|(index, step)| {
            *index >= current || state.progress.iter().any(|s| s == step.label())
        })
        .map(|(index, step)| {
            let waiting = index > current || (index == current && !state.busy && !failed);
            let (icon, tone) = match index.cmp(&current) {
                std::cmp::Ordering::Less => (IconName::Check, palette.label_secondary),
                std::cmp::Ordering::Equal if state.busy => {
                    (IconName::LoaderCircle, palette.label_secondary)
                }
                std::cmp::Ordering::Equal if failed => {
                    (IconName::CircleAlert, palette.label_secondary)
                }
                _ => (IconName::Circle, palette.label_tertiary),
            };
            let key = format!("add.step.{index}");
            let label = step.label();
            ui::row(palette)
                .id(hook::id("devices", &key))
                .test_support()
                .child(
                    svg()
                        .path(icon.path())
                        .size(px(size::NAV_ICON))
                        .flex_none()
                        .text_color(tone),
                )
                .child(
                    ui::text_column().child(
                        ui::title(palette)
                            .id(hook::id("devices", &format!("{key}.title")))
                            .test_support()
                            .aria_label(label)
                            .text_color(if waiting {
                                palette.label_tertiary
                            } else {
                                palette.label
                            })
                            .child(label),
                    ),
                )
                .children((index == current && failed).then(|| {
                    ui::value(palette)
                        .id(hook::id("devices", &format!("{key}.status")))
                        .test_support()
                        .role(Role::Status)
                        .aria_label("Failed")
                        .text_color(palette.error)
                        .child("Failed")
                }))
                .into_any_element()
        })
        .collect();
    sheet::section(
        palette,
        "add.steps",
        rows,
        Some("The server uses port 47321. The pairing key, not SSH, encrypts the audio.".into()),
    )
}
