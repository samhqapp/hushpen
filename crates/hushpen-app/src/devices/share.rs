//! The Share sheet of a server (D-66): turn sharing on or off, pick the networks, and give
//! people their own API key. The server keeps the switch and the keys; this computer only
//! shows them. A new key is shown once, until the sheet closes.

use super::memory::ask;
use super::sheet::{self, Page};
use super::{Devices, LatestRequest, Sheet};
use crate::hook;
use crate::net::endpoint::shared_address;
use crate::remote_models::Server;
use crate::theme::Palette;
use crate::ui::{self, Kind};
use gpui_kit::{AnyElement, App, ClipboardItem, Context, Entity, IntoElement, Window};
use hushpen_core::remote::manage::{ModelsReply, ModelsRequest, Networks, ShareStatus};

/// What a server without the share requests gets.
const OUTDATED: &str = "Update this server to share it: run Add Device again.";

#[derive(Default)]
pub struct Share {
    pub device: String,
    pub status: Option<ShareStatus>,
    pub error: Option<String>,
    pub pending: bool,
    request: LatestRequest,
    /// The key made in this sheet and the name it is for, until the sheet closes.
    pub new_key: Option<(String, String)>,
}

impl Devices {
    pub fn open_share(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet = Some(Sheet::Share(id.into()));
        self.share = Share {
            device: id.into(),
            ..Share::default()
        };
        self.menu = None;
        self.share_name
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.share_send(ModelsRequest::Share, None, cx);
    }

    pub fn share_set(&mut self, on: bool, networks: Networks, cx: &mut Context<Self>) {
        hook::record_event("devices", &format!("share on={on}"));
        self.share_send(ModelsRequest::ShareSet { on, networks }, None, cx);
    }

    pub fn share_add(&mut self, cx: &mut Context<Self>) {
        let name = self.share_name.read(cx).value().trim().to_owned();
        if name.is_empty()
            || self.share.pending
            || !self.share.status.as_ref().is_some_and(can_generate)
        {
            return;
        }
        self.share_send(
            ModelsRequest::ShareAdd { name: name.clone() },
            Some(name),
            cx,
        );
    }

    pub fn share_revoke(&mut self, name: &str, cx: &mut Context<Self>) {
        if self
            .share
            .new_key
            .as_ref()
            .is_some_and(|(person, _)| person == name)
        {
            self.share.new_key = None;
        }
        let name = name.to_owned();
        self.share_send(ModelsRequest::ShareRevoke { name }, None, cx);
    }

    /// `added` identifies the recipient of a newly generated key.
    fn share_send(
        &mut self,
        request: ModelsRequest,
        added: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let id = self.share.device.clone();
        let server = Server::of(&self.storage, &id);
        self.share.pending = true;
        self.share.error = None;
        let current = self.share.request.begin();
        cx.spawn(async move |this, cx| {
            let reply = ask(server, request).await;
            let _ = this.update(cx, |devices, cx| {
                if devices.share.device != id || current.upgrade().is_none() {
                    return;
                }
                devices.share.pending = false;
                match reply {
                    Ok(ModelsReply::Share { mut share }) => {
                        if let (Some(name), Some(key)) = (added, share.new_key.take()) {
                            devices.share.new_key = Some((name, key));
                            let (window, input) = (devices.window, devices.share_name.clone());
                            cx.defer(move |cx| {
                                let _ = window.update(cx, |_, window, cx| {
                                    input.update(cx, |input, cx| input.set_value("", window, cx));
                                });
                            });
                        }
                        devices.share.status = Some(share);
                    }
                    Ok(ModelsReply::Failed { detail }) => devices.share.error = Some(detail),
                    // An older server closes the connection on a request it does not know.
                    Ok(_) | Err(_) if devices.share.status.is_none() => {
                        devices.share.error = Some(OUTDATED.into())
                    }
                    Ok(_) => {
                        devices.share.error = Some("The server sent an unknown answer.".into())
                    }
                    Err(error) => devices.share.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn copy_button(
    palette: Palette,
    devices: &Entity<Devices>,
    key: &str,
    text: String,
    cx: &App,
) -> AnyElement {
    let focus = devices.read(cx).focus.get(key, cx);
    ui::button(
        palette,
        hook::id("devices", key),
        "Copy",
        Kind::Plain,
        Some(&focus),
        true,
        move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
    )
    .into_any_element()
}

pub(super) fn render(
    palette: Palette,
    devices: &Entity<Devices>,
    id: &str,
    cx: &App,
) -> Option<Page> {
    let state = devices.read(cx);
    let device = state.device(id)?;
    let name = device.device.name.clone();
    let share = &state.share;
    let status = share.status.as_ref();
    let on = status.is_some_and(|status| status.on);
    let networks = status.map_or(Networks::default(), |status| status.networks);
    let ready = status.is_some() && !share.pending;
    let mut body = Vec::new();

    let toggle = |key: &'static str, next: Box<dyn Fn(Networks) -> (bool, Networks)>| {
        let devices = devices.clone();
        move |cx: &mut App| {
            devices.update(cx, |state, cx| {
                if !ready {
                    return;
                }
                let (on, networks) = next(networks);
                hook::record_event("devices", key);
                state.share_set(on, networks, cx);
            })
        }
    };
    let mut rows = vec![ui::toggle_row(
        palette,
        hook::id("devices", "share.on"),
        "Share this server",
        "A key grants access to models only.",
        on,
        &state.focus.get("share.on", cx),
        toggle(
            "share.on",
            Box::new(move |mut networks| {
                if !on && !networks.any() {
                    networks.home = true;
                }
                (!on, networks)
            }),
        ),
    )];
    // Group footers and row details are cut to one line, so every longer explanation is a row of
    // its own that wraps inside the group.
    use crate::theme::{SECONDARY, StyledType as _, space};
    use gpui_kit::{InteractiveElement as _, ParentElement as _, Styled as _, TestSupportExt as _};
    let note = |key: &str, text: String, trailing: Option<AnyElement>| -> AnyElement {
        ui::row(palette)
            .id(hook::id("devices", key))
            .test_support()
            .child(
                gpui_kit::div()
                    .flex_1()
                    .min_w_0()
                    .py(gpui_kit::px(space::XXS))
                    .text_token(SECONDARY)
                    .text_color(palette.label_secondary)
                    .child(text),
            )
            .children(trailing)
            .into_any_element()
    };

    if on {
        type Pick = fn(&mut Networks) -> &mut bool;
        let choices: [(&str, &'static str, &str, Pick); 2] = [
            (
                "share.home",
                "Local network",
                "Wi-Fi and cable, such as 192.168.1.20",
                |n| &mut n.home,
            ),
            (
                "share.tailscale",
                "Tailscale",
                "Your Tailscale network, such as 100.101.2.3",
                |n| &mut n.tailscale,
            ),
        ];
        for (key, title, detail, field) in choices {
            let mut current = networks;
            let value = *field(&mut current);
            rows.push(ui::toggle_row(
                palette,
                hook::id("devices", key),
                title,
                detail,
                value,
                &state.focus.get(key, cx),
                toggle(
                    key,
                    Box::new(move |mut networks| {
                        *field(&mut networks) = !value;
                        // Turning the last network off turns sharing off.
                        (networks.any(), networks)
                    }),
                ),
            ));
        }
    }
    // Add a Device with this server's SSH host filled in, which updates the server.
    let add_device = |key: &'static str, kind: Kind| {
        use hushpen_store::settings::Transport;
        let devices = devices.clone();
        let host = match &device.transport {
            Transport::Ssh { host, .. } => Some(host.clone()),
            _ => None,
        };
        ui::button(
            palette,
            hook::id("devices", key),
            "Add Device",
            kind,
            Some(&state.focus.get(key, cx)),
            true,
            move |window, cx| {
                let host = host.clone();
                devices.update(cx, |state, cx| {
                    state.select_method(super::AddMethod::Remote, cx);
                    if let Some(host) = host {
                        state
                            .host
                            .update(cx, |input, cx| input.set_value(host, window, cx));
                    }
                })
            },
        )
        .into_any_element()
    };
    if let Some(error) = share.error.clone() {
        let button = (error == OUTDATED).then(|| add_device("share.outdated", Kind::Plain));
        rows.push(ui::notice_row(
            palette,
            hook::id("devices", "share.error"),
            error,
            ui::Notice::Failure,
            button,
        ));
    }
    let help = if status.is_none() && share.error.is_none() {
        "Reading the server\u{2026}"
    } else {
        "Your own dictation is handled before requests from people you share with."
    };
    body.push(sheet::section(
        palette,
        "share.group",
        rows,
        Some(help.into()),
    ));

    if on {
        let urls = status.map(|status| status.urls.clone()).unwrap_or_default();
        let blocked = !status.is_some_and(can_generate);
        let mut rows: Vec<AnyElement> = if status.is_some_and(|s| s.legacy_all) {
            vec![note("share.legacy", "This server is listening on all networks. Turn sharing off, then choose a private network.".into(), None)]
        } else if urls.iter().any(|url| !shared_address(url)) {
            vec![
                note(
                    "share.urls.update",
                    "Update Hushpen on this server before generating keys. This version lacks encrypted sharing."
                        .into(),
                    None,
                ),
                note(
                    "share.urls.update.action",
                    "Reconnect over SSH after updating.".into(),
                    Some(add_device("share.update", Kind::Default)),
                ),
            ]
        } else if urls.is_empty() {
            let check = {
                let devices = devices.clone();
                ui::button(
                    palette,
                    hook::id("devices", "share.check"),
                    "Check Again",
                    Kind::Plain,
                    Some(&state.focus.get("share.check", cx)),
                    ready,
                    move |_, cx| {
                        devices.update(cx, |state, cx| {
                            state.share_send(ModelsRequest::Share, None, cx)
                        })
                    },
                )
                .into_any_element()
            };
            vec![note(
                "share.urls.none",
                "No address available. Connect the server to a selected network, then check again."
                    .into(),
                Some(check),
            )]
        } else {
            urls.iter()
                .enumerate()
                .map(|(index, url)| {
                    let key = format!("share.url.{index}");
                    ui::fact_row(
                        palette,
                        hook::id("devices", &format!("{key}.row")),
                        hook::id("devices", &key),
                        "Address",
                        Some(
                            url.split_once("/hushpen-tls/")
                                .map_or(url.as_str(), |(origin, _)| origin)
                                .to_owned(),
                        ),
                        Some(copy_button(
                            palette,
                            devices,
                            &format!("{key}.copy"),
                            url.clone(),
                            cx,
                        )),
                    )
                })
                .collect()
        };
        if !blocked {
            rows.push(note(
                "share.give.how",
                "Copy the address and key into Devices → Add API Service on the other computer."
                    .into(),
                None,
            ));
        }
        if let Some((person, key)) = &share.new_key {
            rows.push(ui::fact_row(
                palette,
                hook::id("devices", "share.key.row"),
                hook::id("devices", "share.key"),
                &format!("Key for {person}"),
                Some(key.clone()),
                Some(copy_button(
                    palette,
                    devices,
                    "share.key.copy",
                    key.clone(),
                    cx,
                )),
            ));
            rows.push(note(
                "share.key.once",
                format!(
                    "Copy this key now and send it privately to {person}. It appears only once."
                ),
                None,
            ));
        }
        body.push(sheet::section(palette, "share.give", rows, None));

        let people = status
            .map(|status| status.people.clone())
            .unwrap_or_default();
        let rows = ui::same_width(None, || {
            let mut rows: Vec<AnyElement> = people
                .iter()
                .enumerate()
                .map(|(index, person)| {
                    let key = format!("share.revoke.{index}");
                    let (devices, person_name) = (devices.clone(), person.clone());
                    ui::labeled_row(
                        palette,
                        hook::id("devices", &format!("share.person.{index}")),
                        person.clone(),
                        None,
                        ui::button(
                            palette,
                            hook::id("devices", &key),
                            "Revoke",
                            Kind::Plain,
                            Some(&state.focus.get(&key, cx)),
                            ready,
                            move |_, cx| {
                                devices.update(cx, |state, cx| state.share_revoke(&person_name, cx))
                            },
                        ),
                    )
                })
                .collect();
            if !blocked {
                let typed = !state.share_name.read(cx).value().trim().is_empty();
                rows.push(note(
                    "share.name.note",
                    "Name the person or device. You can revoke each key separately.".into(),
                    None,
                ));
                let add = {
                    let devices = devices.clone();
                    ui::button(
                        palette,
                        hook::id("devices", "share.add"),
                        "Generate key",
                        Kind::Default,
                        Some(&state.focus.get("share.add", cx)),
                        ready && typed,
                        move |_, cx| devices.update(cx, |state, cx| state.share_add(cx)),
                    )
                    .into_any_element()
                };
                rows.push(
                    ui::row(palette)
                        .id(hook::id("devices", "share.name.row"))
                        .test_support()
                        .gap(gpui_kit::px(space::SM))
                        .child(gpui_kit::div().flex_1().min_w_0().child(ui::field(
                            palette,
                            hook::id("devices", "share.name"),
                            "Person or device name",
                            &state.share_name,
                        )))
                        .child(add)
                        .into_any_element(),
                );
            }
            rows
        });
        if !rows.is_empty() {
            body.push(sheet::section(palette, "share.people", rows, None));
        }
    }

    let back = {
        let (devices, id) = (devices.clone(), id.to_owned());
        ui::button(
            palette,
            hook::id("devices", "share.back"),
            "Details",
            Kind::Plain,
            Some(&state.focus.get("share.back", cx)),
            true,
            move |window, cx| devices.update(cx, |state, cx| state.open_detail(&id, window, cx)),
        )
        .into_any_element()
    };
    Some(Page {
        title: format!("Share {name}"),
        subtitle: "Share models over your local network or Tailscale.".into(),
        label: format!("Share {name}"),
        body,
        left: Some(back),
        right: vec![sheet::done(palette, devices, cx)],
    })
}

fn can_generate(status: &ShareStatus) -> bool {
    status.on
        && !status.legacy_all
        && status.networks.any()
        && !status.urls.is_empty()
        && status.urls.iter().all(|url| shared_address(url))
}
