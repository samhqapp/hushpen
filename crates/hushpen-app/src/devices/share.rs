//! The Share sheet of a server (D-66): turn sharing on or off, pick the networks, and give
//! people their own API key. The server keeps the switch and the keys; this computer only
//! shows them. A new key is shown once, until the sheet closes.

use super::memory::ask;
use super::sheet::{self, Page};
use super::{Devices, Sheet};
use crate::hook;
use crate::net::endpoint::shared_address;
use crate::remote_models::Server;
use crate::theme::Palette;
use crate::ui::{self, Kind};
use gpui_kit::{AnyElement, App, ClipboardItem, Context, Entity, IntoElement, Window};
use hushpen_core::remote::manage::{ModelsReply, ModelsRequest, Networks, ShareStatus};

#[derive(Default)]
pub struct Share {
    pub device: String,
    pub status: Option<ShareStatus>,
    pub error: Option<String>,
    pub pending: bool,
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
        if name.is_empty() {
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

    /// `added` is the name an Add asked a key for.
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
        cx.spawn(async move |this, cx| {
            let reply = ask(server, request).await;
            let _ = this.update(cx, |devices, cx| {
                if devices.share.device != id {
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
                        devices.share.error =
                            Some("Update this server to share it: run Add Device again.".into())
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
        "People with a key use its models, not the machine.",
        on,
        &state.focus.get("share.on", cx),
        toggle("share.on", Box::new(move |networks| (!on, networks))),
    )];
    if on {
        type Pick = fn(&mut Networks) -> &mut bool;
        let choices: [(&str, &'static str, &str, Pick); 3] = [
            (
                "share.home",
                "Home network",
                "Wi-Fi and cable addresses, such as 192.168.1.20",
                |n| &mut n.home,
            ),
            (
                "share.tailscale",
                "Tailscale",
                "Your tailnet addresses, such as 100.101.2.3",
                |n| &mut n.tailscale,
            ),
            (
                "share.all",
                "All networks",
                "Every address. Callers from the internet are still refused.",
                |n| &mut n.all,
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
                        (true, networks)
                    }),
                ),
            ));
        }
    }
    let help = share.error.clone().or_else(|| {
        status
            .is_none()
            .then(|| "Reading the server\u{2026}".to_owned())
    });
    body.push(sheet::section(
        palette,
        "share.group",
        rows,
        Some(
            help.unwrap_or_else(|| "Off by default. Your own dictation always goes first.".into()),
        ),
    ));

    if on {
        let urls = status.map(|status| status.urls.clone()).unwrap_or_default();
        let outdated = urls.iter().any(|url| !shared_address(url));
        let mut rows: Vec<AnyElement> = if outdated {
            vec![ui::notice_row(
                palette,
                hook::id("devices", "share.urls.update"),
                "Update this server for encrypted sharing.".into(),
                ui::Notice::Info,
                None,
            )]
        } else if urls.is_empty() {
            vec![ui::notice_row(
                palette,
                hook::id("devices", "share.urls.none"),
                "No address on the picked networks yet.".into(),
                ui::Notice::Info,
                None,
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
        }
        body.push(sheet::section(
            palette,
            "share.give",
            rows,
            Some("Copy the address and key into Hushpen's custom endpoint. The address includes the server certificate.".into()),
        ));

        let people = status
            .map(|status| status.people.clone())
            .unwrap_or_default();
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
        let add = {
            let devices = devices.clone();
            ui::button(
                palette,
                hook::id("devices", "share.add"),
                "Add",
                Kind::Plain,
                Some(&state.focus.get("share.add", cx)),
                ready && !outdated && !state.share_name.read(cx).value().trim().is_empty(),
                move |_, cx| devices.update(cx, |state, cx| state.share_add(cx)),
            )
            .into_any_element()
        };
        rows.push(ui::field_row(
            palette,
            hook::id("devices", "share.name"),
            "New key",
            "A name for the person, such as Brother",
            &state.share_name,
            Some(add),
        ));
        body.push(sheet::section(
            palette,
            "share.people",
            rows,
            Some("Revoke stops a key at once.".into()),
        ));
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
        subtitle: "Let people on your network use this server's models".into(),
        label: format!("Share {name}"),
        body,
        left: Some(back),
        right: vec![sheet::done(palette, devices, cx)],
    })
}
