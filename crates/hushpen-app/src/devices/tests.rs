use super::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Role, TestAppContext, WindowOptions};
use hushpen_core::remote::{DeviceKind, PairFailure, Serves, THIS_COMPUTER};
use std::sync::Arc;

fn rig(cx: &mut TestAppContext) -> (tempfile::TempDir, Rc<Storage>, Entity<Devices>) {
    let dir = tempfile::tempdir().unwrap();
    let storage = Rc::new(
        crate::storage::open(
            hushpen_store::data_dir::DataDir::open(dir.path().join("data")).unwrap(),
        )
        .unwrap(),
    );
    let mut devices = None;
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::install(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            let state = cx.new(|cx| Devices::new(Rc::clone(&storage), window, cx));
            devices = Some(state.clone());
            cx.new(|cx| {
                let mut shell = crate::shell::Shell::new(window, cx);
                shell.attach_devices(state, cx);
                shell
            })
        })
        .unwrap();
    });
    (dir, storage, devices.unwrap())
}

fn phone(id: &str, os: Os) -> RemoteDevice {
    RemoteDevice {
        device: Device {
            id: id.into(),
            name: id.into(),
            kind: DeviceKind::Phone,
            os,
            serves: Serves {
                speech: true,
                cleanup: true,
            },
        },
        address: "phone.invalid:7342".into(),
        static_public_key: [1; 32],
        transport: Transport::Lan,
        unload_rule: if os == Os::Ios {
            UnloadRule::WhileServerModeOpen
        } else {
            UnloadRule::KeepLoaded
        },
        speech_model: None,
    }
}

#[gpui_kit::test]
fn switches_routes_and_forgetting_persist_without_changing_off_defaults(cx: &mut TestAppContext) {
    let (_dir, storage, devices) = rig(cx);
    assert!(!storage.settings.remote().enabled);
    devices.update(cx, |state, cx| {
        state.add_paired(phone("android", Os::Android), cx).unwrap();
        state.add_paired(phone("ios", Os::Ios), cx).unwrap();
        assert!(state.settings.enabled, "adding a device turns this on");
        state
            .move_device(ModelKind::Speech, "android", true, cx)
            .unwrap();
        assert_eq!(
            state.settings.routes.speech,
            ["android", "ios", THIS_COMPUTER]
        );
        state
            .move_device(ModelKind::Speech, THIS_COMPUTER, true, cx)
            .unwrap();
        assert_eq!(
            state.settings.routes.speech,
            ["android", THIS_COMPUTER, "ios"]
        );
        state.set_enabled(true, cx).unwrap();
        state.set_no_local(true, cx).unwrap();
        assert!(
            !state
                .settings
                .routes
                .speech
                .iter()
                .any(|id| id == THIS_COMPUTER)
        );
        state.set_no_local(false, cx).unwrap();
        state.forget("android", cx).unwrap();
    });
    let saved = storage.settings.remote();
    assert_eq!(saved.routes.speech, ["ios"]);
    assert_eq!(saved.routes.cleanup, ["ios"]);
}

#[gpui_kit::test]
fn route_edits_keep_pairings_and_the_other_route(cx: &mut TestAppContext) {
    let (_dir, storage, devices) = rig(cx);
    devices.update(cx, |state, cx| {
        state.add_paired(phone("ios", Os::Ios), cx).unwrap();
        state
            .remove_from_route(ModelKind::Speech, "ios", cx)
            .unwrap();
        let saved = storage.settings.remote();
        assert_eq!(saved.devices, [phone("ios", Os::Ios)]);
        assert_eq!(saved.routes.speech, [THIS_COMPUTER]);
        assert_eq!(saved.routes.cleanup, ["ios", THIS_COMPUTER]);
        state
            .add_to_route(ModelKind::Speech, "ios", None, cx)
            .unwrap();
        state
            .add_to_route(ModelKind::Cleanup, ONLINE, Some(0), cx)
            .unwrap();
        state
            .remove_from_route(ModelKind::Cleanup, ONLINE, cx)
            .unwrap();
        assert!(!state.has_online());
        state
            .add_to_route(ModelKind::Cleanup, ONLINE, Some(1), cx)
            .unwrap();
    });
    let saved = storage.settings.remote();
    assert_eq!(saved.routes.speech, [THIS_COMPUTER, "ios"]);
    assert_eq!(saved.routes.cleanup, ["ios", ONLINE, THIS_COMPUTER]);
}

#[gpui_kit::test]
fn device_edits_reject_invalid_names_rules_and_replaced_pins(cx: &mut TestAppContext) {
    let (_dir, storage, devices) = rig(cx);
    devices.update(cx, |state, cx| {
        state.add_paired(phone("ios", Os::Ios), cx).unwrap();
        assert!(state.rename("ios", " ", cx).is_err());
        assert!(state.unload("ios", UnloadRule::KeepLoaded, cx).is_err());
        let mut replacement = phone("ios", Os::Ios);
        replacement.static_public_key = [2; 32];
        assert!(state.add_paired(replacement, cx).is_err());
        state.rename("ios", "Phone", cx).unwrap();
    });
    let saved = storage.settings.remote();
    assert_eq!(saved.devices[0].device.name, "Phone");
    assert_eq!(saved.devices[0].static_public_key, [1; 32]);
    assert_eq!(
        saved.devices[0].unload_rule,
        UnloadRule::WhileServerModeOpen
    );
}

#[gpui_kit::test]
fn re_adding_an_ssh_host_replaces_its_old_key(cx: &mut TestAppContext) {
    let (_dir, storage, devices) = rig(cx);
    let server = |id: &str, key: u8| {
        let mut device = phone(id, Os::Linux);
        device.device.kind = DeviceKind::Server;
        device.static_public_key = [key; 32];
        device.transport = Transport::Ssh {
            host: "lin1".into(),
            tunnel: false,
        };
        device
    };
    devices.update(cx, |state, cx| {
        state.add_paired(server("old", 1), cx).unwrap();
        state.add_paired(server("old", 1), cx).unwrap();
        state.add_paired(server("new", 2), cx).unwrap();
    });
    let saved = storage.settings.remote();
    assert_eq!(saved.devices.len(), 1);
    assert_eq!(saved.devices[0].device.id, "new");
    assert_eq!(saved.routes.speech, ["new", THIS_COMPUTER]);
}

#[gpui_kit::test]
fn closing_clears_pairing_and_snapshot_never_contains_the_offer(cx: &mut TestAppContext) {
    let (_dir, _storage, devices) = rig(cx);
    devices.update(cx, |state, cx| {
        state.set_offer(
            "secret-pairing-payload".into(),
            vec![vec![true]],
            "12345678".into(),
            now() + 60,
            cx,
        );
        let snapshot = state.snapshot().to_string();
        assert!(!snapshot.contains("secret-pairing-payload") && !snapshot.contains("12345678"));
        // Looking for phones leaves the offer up; any other request replaces it.
        state.request(Request::Discover, cx);
        assert!(matches!(state.pairing, Pairing::Offered { .. }));
        state.request(Request::Probe, cx);
        assert_eq!(state.pairing, Pairing::Idle);
        assert!(state.qr.is_empty() && state.code.is_empty());
        state.set_offer(
            "new-payload".into(),
            vec![vec![true]],
            "87654321".into(),
            now() + 60,
            cx,
        );
        state.busy = true;
        state.progress.push("working".into());
        state.close(cx);
        assert!(!state.busy);
        assert!(state.progress.is_empty());
        assert_eq!(state.pairing, Pairing::Idle);
        assert!(state.qr.is_empty() && state.code.is_empty());
    });
}

#[gpui_kit::test]
fn the_number_needs_pair_here_and_cancel_shows_the_offer_again(cx: &mut TestAppContext) {
    let (_dir, _storage, devices) = rig(cx);
    devices.update(cx, |state, cx| {
        state.set_offer(
            "payload".into(),
            vec![vec![true]],
            "12345678".into(),
            now() + 60,
            cx,
        );
        state.set_confirming("482913".into(), "MacBook Pro".into(), cx);
        assert!(matches!(
            state.pairing,
            Pairing::Confirming {
                local_confirmed: false,
                ..
            }
        ));
        state.confirm(true, cx);
        assert!(matches!(
            state.pairing,
            Pairing::Confirming {
                local_confirmed: true,
                ..
            }
        ));
        state.pairing = Pairing::Idle;
        state.set_offer(
            "payload".into(),
            vec![vec![true]],
            "12345678".into(),
            now() + 60,
            cx,
        );
        state.set_confirming("111222".into(), "MacBook Pro".into(), cx);
        state.confirm(false, cx);
        assert!(matches!(state.pairing, Pairing::Offered { .. }));
        state.attempt_failed("That code did not match.".into(), 2, None, cx);
        assert_eq!(state.tries_left, 2);
        state.expired(cx);
        assert_eq!(state.pairing, Pairing::Failed(PairFailure::Expired));
        assert!(state.qr.is_empty() && state.code.is_empty());
    });
}

/// Devices open in a window of the app's size, with the shell around them and remote use on.
struct Screen {
    handle: gpui_kit::AnyWindowHandle,
    devices: Entity<Devices>,
    storage: Rc<Storage>,
    _dir: tempfile::TempDir,
}

fn screen(cx: &mut TestAppContext, paired: &[(&str, Os)]) -> Screen {
    let dir = tempfile::tempdir().unwrap();
    let storage = Rc::new(
        crate::storage::open(
            hushpen_store::data_dir::DataDir::open(dir.path().join("data")).unwrap(),
        )
        .unwrap(),
    );
    let mut devices = None;
    let handle: gpui_kit::AnyWindowHandle = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::install(cx);
        let options = WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                origin: gpui_kit::Point::default(),
                size: gpui_kit::size(
                    gpui_kit::px(crate::theme::space::WINDOW_WIDTH),
                    gpui_kit::px(crate::theme::space::WINDOW_HEIGHT),
                ),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            let state = cx.new(|cx| Devices::new(Rc::clone(&storage), window, cx));
            devices = Some(state.clone());
            cx.new(|cx| {
                let mut shell = crate::shell::Shell::new(window, cx);
                shell.attach_devices(state, cx);
                shell.select(crate::views::View::Devices, cx);
                shell
            })
        })
        .unwrap()
        .0
    });
    let devices = devices.unwrap();
    devices.update(cx, |state, cx| {
        state.set_enabled(true, cx).unwrap();
        for (id, os) in paired {
            state.add_paired(phone(id, *os), cx).unwrap();
        }
    });
    let view = Screen {
        handle,
        devices,
        storage,
        _dir: dir,
    };
    frame(cx, &view);
    view
}

fn frame(cx: &mut TestAppContext, view: &Screen) {
    cx.run_until_parked();
    cx.update_window(view.handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn click(cx: &mut TestAppContext, view: &Screen, id: &'static str) {
    cx.update_window(view.handle, |_, window, cx| window.click(id, cx))
        .unwrap();
    frame(cx, view);
}

fn present(cx: &mut TestAppContext, view: &Screen, id: &'static str) -> bool {
    cx.update_window(view.handle, |_, window, _| window.try_find(id).is_some())
        .unwrap()
}

fn details(cx: &mut TestAppContext, view: &Screen, id: &str) {
    let devices = view.devices.clone();
    cx.update_window(view.handle, |_, window, cx| {
        devices.update(cx, |state, cx| state.open_detail(id, window, cx))
    })
    .unwrap();
    frame(cx, view);
}

#[gpui_kit::test]
fn existing_host_failure_wraps_and_marks_pairing(cx: &mut TestAppContext) {
    use crate::device_ssh::Step;
    let view = screen(cx, &[]);
    view.devices.update(cx, |state, cx| {
        state.select_method(AddMethod::Remote, cx);
        state.set_progress(
            vec![
                Step::Connecting.label().into(),
                Step::Pairing.label().into(),
            ],
            cx,
        );
        state.failed("The model host could not pair. ".repeat(8), cx);
    });
    frame(cx, &view);
    assert!(present(cx, &view, "devices.add.step.5.status"));
    assert!(!present(cx, &view, "devices.add.step.1"));
    cx.update_window(view.handle, |_, window, _| {
        let notice = window.find("devices.sheet.notice").bounds();
        let step = window.find("devices.add.step.0").bounds();
        assert!(notice.size.height > step.size.height, "Wrap long failures");
    })
    .unwrap();
}

#[gpui_kit::test]
fn enter_on_the_initial_sheet_focus_never_approves_pairing(cx: &mut TestAppContext) {
    let view = screen(cx, &[]);
    view.devices.update(cx, |state, cx| {
        state.open_add(cx);
        state.set_offer(
            "payload".into(),
            vec![vec![true]],
            "12345678".into(),
            now() + 60,
            cx,
        );
    });
    frame(cx, &view);
    let answers = Rc::new(std::cell::RefCell::new(Vec::new()));
    let received = Rc::clone(&answers);
    cx.update(|cx| {
        cx.subscribe(&view.devices, move |_, request, _| {
            if let Request::Confirm { accept, .. } = request {
                received.borrow_mut().push(*accept);
            }
        })
        .detach()
    });
    view.devices.update(cx, |state, cx| {
        state.set_confirming("482913".into(), "Actual phone".into(), cx)
    });
    frame(cx, &view);
    cx.update_window(view.handle, |_, window, cx| {
        assert_eq!(window.find("devices.pair").focused(), Some(false));
        window.press("enter", cx);
    })
    .unwrap();
    frame(cx, &view);
    assert!(!answers.borrow().contains(&true));
    assert!(view.devices.read_with(cx, |state, _| !matches!(
        state.pairing,
        Pairing::Confirming {
            local_confirmed: true,
            ..
        }
    )));
}

#[gpui_kit::test]
fn a_new_number_drops_the_previous_pair_button_focus(cx: &mut TestAppContext) {
    let view = screen(cx, &[]);
    view.devices.update(cx, |state, cx| {
        state.open_add(cx);
        state.set_offer(
            "payload".into(),
            vec![vec![true]],
            "12345678".into(),
            now() + 60,
            cx,
        );
        state.set_confirming("482913".into(), "Actual phone".into(), cx);
    });
    frame(cx, &view);
    cx.update_window(view.handle, |_, window, cx| {
        let pair = view.devices.read(cx).focus.get("pair", cx);
        window.focus(&pair, cx);
    })
    .unwrap();
    frame(cx, &view);
    cx.update_window(view.handle, |_, window, _| {
        assert_eq!(window.find("devices.pair").focused(), Some(true))
    })
    .unwrap();
    view.devices.update(cx, |state, cx| {
        state.attempt_failed("Cancelled".into(), 3, Some("482913"), cx);
        state.set_confirming("482913".into(), "Actual phone".into(), cx);
    });
    frame(cx, &view);
    cx.update_window(view.handle, |_, window, cx| {
        assert_eq!(window.find("devices.pair").focused(), Some(false));
        window.press("enter", cx);
    })
    .unwrap();
    frame(cx, &view);
    assert!(view.devices.read_with(cx, |state, _| !matches!(
        state.pairing,
        Pairing::Confirming {
            local_confirmed: true,
            ..
        }
    )));
}

#[gpui_kit::test]
fn a_code_failure_does_not_replace_the_active_number(cx: &mut TestAppContext) {
    let (_dir, _storage, devices) = rig(cx);
    devices.update(cx, |state, cx| {
        state.set_offer(
            "payload".into(),
            vec![vec![true]],
            "12345678".into(),
            now() + 60,
            cx,
        );
        state.set_confirming("482913".into(), "Actual phone".into(), cx);
        state.attempt_failed("That code did not match.".into(), 2, None, cx);
        assert_eq!(state.tries_left, 2);
        state.attempt_failed("Pairing did not finish.".into(), 3, None, cx);
        assert_eq!(state.tries_left, 2);
        assert!(matches!(&state.pairing, Pairing::Confirming { number, .. } if number == "482913"));
    });
}

#[gpui_kit::test]
fn the_arrows_move_a_device_in_one_route_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android), ("ios", Os::Ios)]);
    let routes = || {
        let saved = view.storage.settings.remote().routes;
        (saved.speech.join(","), saved.cleanup.join(","))
    };
    let start = routes();
    assert_eq!(start.0, "ios,android,this-computer");
    click(cx, &view, "devices.speech.ios.up");
    click(cx, &view, "devices.speech.this-computer.down");
    assert_eq!(routes(), start);
    click(cx, &view, "devices.speech.android.up");
    assert_eq!(
        routes(),
        ("android,ios,this-computer".into(), start.1.clone()),
        "only the speech route changes"
    );
    click(cx, &view, "devices.speech.ios.down");
    assert_eq!(routes().0, "android,this-computer,ios");
    click(cx, &view, "devices.speech.this-computer.up");
    assert_eq!(routes().0, "this-computer,android,ios");
    cx.update_window(view.handle, |_, window, _| {
        assert_eq!(
            window.find("devices.speech.this-computer.status").label(),
            Some("Ready")
        );
        assert_eq!(
            window.find("devices.cleanup.this-computer.status").label(),
            Some("Backup")
        );
    })
    .unwrap();
}

fn drag(cx: &mut TestAppContext, view: &Screen, from: &'static str, to: &'static str) {
    cx.update_window(view.handle, |_, window, cx| window.drag_to(from, to, cx))
        .unwrap();
    frame(cx, view);
}

fn right_click(cx: &mut TestAppContext, view: &Screen, id: &'static str) {
    cx.update_window(view.handle, |_, window, cx| window.right_click(id, cx))
        .unwrap();
    frame(cx, view);
}

fn hover_device(cx: &mut TestAppContext, view: &Screen) {
    cx.update_window(view.handle, |_, window, cx| {
        window.hover("devices.device.oc2", cx)
    })
    .unwrap();
    frame(cx, view);
}

pub(super) fn fixture_reply(
    request: hushpen_core::remote::manage::ModelsRequest,
) -> Result<hushpen_core::remote::manage::ModelsReply, String> {
    use hushpen_core::remote::manage::{ModelsReply, ModelsRequest, Networks, ShareStatus};
    let new_key = match request {
        ModelsRequest::Share => None,
        ModelsRequest::ShareAdd { name } if name == "Desk" => Some("fixture-key".to_owned()),
        _ => return Err("No fixture for this request".into()),
    };
    Ok(ModelsReply::Share {
        share: ShareStatus {
            on: true,
            legacy_all: false,
            networks: Networks {
                home: true,
                tailscale: false,
            },
            urls: vec!["https://192.168.1.24:47322/hushpen-tls/example/v1".into()],
            people: vec![],
            new_key,
        },
    })
}

#[gpui_kit::test]
fn share_opens_on_the_managed_server_row(cx: &mut TestAppContext) {
    let view = screen(cx, &[]);
    view.devices.update(cx, |state, cx| {
        let mut server = phone("desk", Os::Linux);
        server.device.kind = DeviceKind::Server;
        state.add_paired(server, cx).unwrap();
    });
    frame(cx, &view);
    click(cx, &view, "devices.device.desk.share");
    view.devices.update(cx, |state, _| {
        assert!(matches!(&state.sheet, Some(Sheet::Share(id)) if id == "desk"));
    });
    assert!(present(cx, &view, "devices.share.home"));
    assert!(present(cx, &view, "devices.share.tailscale"));
    assert!(!present(cx, &view, "devices.share.all"));
    assert!(present(cx, &view, "devices.share.name.help"));
    cx.update_window(view.handle, |_, window, cx| {
        view.devices
            .read(cx)
            .share_name
            .clone()
            .update(cx, |input, cx| input.set_value("Desk", window, cx))
    })
    .unwrap();
    frame(cx, &view);
    click(cx, &view, "devices.share.add");
    assert!(present(cx, &view, "devices.share.key.copy"));
    view.devices.update(cx, |state, cx| {
        assert_eq!(state.share.new_key.as_ref().unwrap().0, "Desk");
        state.share.status.as_mut().unwrap().urls = vec!["http://192.168.1.24:47322/v1".into()];
        state.share.new_key = None;
        cx.notify();
    });
    frame(cx, &view);
    assert!(present(cx, &view, "devices.share.urls.update"));
    assert!(!present(cx, &view, "devices.share.add"));
}

#[gpui_kit::test]
fn short_hosts_leave_more_room_for_the_model(cx: &mut TestAppContext) {
    let view = screen(cx, &[("oc2", Os::Android)]);
    cx.update_window(view.handle, |_, window, _| {
        let short = window.find("devices.speech.oc2.model").bounds();
        let local = window.find("devices.speech.this-computer.model").bounds();
        assert!(short.size.width > gpui_kit::px(112.0));
        assert!(short.size.width > local.size.width);
        assert_eq!(short.right(), local.right());
    })
    .unwrap();
}

#[gpui_kit::test]
fn hover_swaps_status_for_add_without_moving_the_row(cx: &mut TestAppContext) {
    let view = screen(cx, &[("oc2", Os::Android)]);
    view.devices.update(cx, |state, cx| {
        state
            .remove_from_route(ModelKind::Speech, "oc2", cx)
            .unwrap()
    });
    frame(cx, &view);
    let bounds = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(view.handle, |_, window, _| {
            (
                window.find(id).bounds(),
                window.find("devices.device.oc2.info").bounds(),
            )
        })
        .unwrap()
    };
    let (status, info) = bounds(cx, "devices.device.oc2.status");
    hover_device(cx, &view);
    let (add, after) = bounds(cx, "devices.device.oc2.add");
    assert_eq!(
        add.size.width,
        gpui_kit::px(crate::theme::size::DEVICE_STATUS_WIDTH)
    );
    assert_eq!(add.size.width, status.size.width);
    assert_eq!(add.origin.x, status.origin.x);
    assert_eq!(info, after);
    click(cx, &view, "devices.device.oc2.add");
    assert_eq!(
        view.storage.settings.remote().routes.speech,
        [THIS_COMPUTER, "oc2"]
    );
    assert!(present(cx, &view, "devices.device.oc2.status"));
}

#[gpui_kit::test]
fn local_membership_can_be_restored_by_hover_menu_or_drag(cx: &mut TestAppContext) {
    let view = screen(cx, &[]);
    let row = "devices.device.this-computer";
    assert!(present(cx, &view, row));
    right_click(cx, &view, "devices.speech.this-computer");
    assert!(!present(cx, &view, "devices.context.details"));
    click(cx, &view, "devices.context.removeSpeech");
    let saved = view.storage.settings.remote();
    assert!(!saved.local_allowed_for(ModelKind::Speech));
    assert!(saved.local_allowed_for(ModelKind::Cleanup));
    assert!(present(cx, &view, "devices.speech.empty"));
    cx.update_window(view.handle, |_, window, cx| window.hover(row, cx))
        .unwrap();
    frame(cx, &view);
    click(cx, &view, "devices.device.this-computer.add");
    assert!(present(cx, &view, "devices.speech.this-computer"));
    right_click(cx, &view, row);
    assert!(!present(cx, &view, "devices.context.forget"));
    click(cx, &view, "devices.context.removeSpeech");
    drag(cx, &view, row, "devices.speech.empty");
    assert_eq!(
        view.storage.settings.remote().routes.speech,
        [THIS_COMPUTER]
    );
    right_click(cx, &view, row);
    click(cx, &view, "devices.context.removeSpeech");
    right_click(cx, &view, row);
    click(cx, &view, "devices.context.addSpeech");
    assert_eq!(
        view.storage.settings.remote().routes.speech,
        [THIS_COMPUTER]
    );
}

#[gpui_kit::test]
fn local_device_menu_recovers_only_empty_routes(cx: &mut TestAppContext) {
    let view = screen(cx, &[("oc2", Os::Android)]);
    let row = "devices.device.this-computer";
    right_click(cx, &view, "devices.speech.oc2");
    click(cx, &view, "devices.context.removeSpeech");
    right_click(cx, &view, row);
    click(cx, &view, "devices.context.disableLocal");
    view.devices.update(cx, |state, cx| {
        assert!(
            state
                .add_to_route(ModelKind::Speech, THIS_COMPUTER, None, cx)
                .is_err()
        );
    });
    assert!(view.storage.settings.remote().routes.speech.is_empty());
    right_click(cx, &view, row);
    assert!(!present(cx, &view, "devices.context.addSpeech"));
    click(cx, &view, "devices.context.allowLocal");
    let saved = view.storage.settings.remote();
    assert_eq!(saved.routes.speech, [THIS_COMPUTER]);
    assert_eq!(saved.routes.cleanup, ["oc2"]);
}

#[gpui_kit::test]
fn device_drop_inserts_before_a_row_and_appends_to_an_empty_route(cx: &mut TestAppContext) {
    let view = screen(cx, &[("oc2", Os::Android)]);
    view.devices.update(cx, |state, cx| {
        for kind in [ModelKind::Speech, ModelKind::Cleanup] {
            state.remove_from_route(kind, "oc2", cx).unwrap();
        }
    });
    frame(cx, &view);
    drag(
        cx,
        &view,
        "devices.device.oc2",
        "devices.speech.this-computer",
    );
    assert_eq!(
        view.storage.settings.remote().routes.speech,
        ["oc2", THIS_COMPUTER]
    );
    view.devices
        .update(cx, |state, cx| state.set_no_local(true, cx).unwrap());
    frame(cx, &view);
    drag(cx, &view, "devices.device.oc2", "devices.cleanup.empty");
    assert_eq!(view.storage.settings.remote().routes.cleanup, ["oc2"]);
}

#[gpui_kit::test]
fn row_context_menus_remove_and_restore_a_paired_device(cx: &mut TestAppContext) {
    let view = screen(cx, &[("oc2", Os::Android)]);
    right_click(cx, &view, "devices.speech.oc2");
    cx.update_window(view.handle, |_, window, _| {
        let host = window.find("devices.context.host");
        assert_eq!(host.role(), Some(Role::Group));
        assert_eq!(host.focused(), Some(true));
    })
    .unwrap();
    click(cx, &view, "devices.context.removeSpeech");
    assert!(!present(cx, &view, "devices.speech.oc2"));
    assert!(present(cx, &view, "devices.device.oc2"));
    right_click(cx, &view, "devices.device.oc2");
    click(cx, &view, "devices.context.addSpeech");
    assert!(present(cx, &view, "devices.speech.oc2"));
    right_click(cx, &view, "devices.device.oc2");
    cx.update_window(view.handle, |_, window, cx| window.press("escape", cx))
        .unwrap();
    frame(cx, &view);
    assert!(!present(cx, &view, "devices.context"));
    right_click(cx, &view, "devices.speech.oc2");
    click(cx, &view, "devices.context.top");
    assert_eq!(
        view.storage.settings.remote().routes.speech,
        ["oc2", THIS_COMPUTER]
    );
    right_click(cx, &view, "devices.device.oc2");
    click(cx, &view, "devices.enabled");
    assert!(!present(cx, &view, "devices.context"));
    assert!(view.storage.settings.remote().enabled);
    right_click(cx, &view, "devices.device.oc2");
    click(cx, &view, "devices.context.forget");
    assert!(present(cx, &view, "devices.forget.ask"));
    assert_eq!(view.storage.settings.remote().devices.len(), 1);
}

#[gpui_kit::test]
fn online_stays_available_for_cleanup_only_until_forgotten(cx: &mut TestAppContext) {
    let view = screen(cx, &[]);
    view.devices.update(cx, |state, cx| {
        state
            .add_to_route(ModelKind::Cleanup, ONLINE, Some(0), cx)
            .unwrap();
    });
    frame(cx, &view);
    right_click(cx, &view, "devices.cleanup.online");
    click(cx, &view, "devices.context.removeCleanup");
    assert!(present(cx, &view, "devices.device.online"));
    let reopened =
        hushpen_store::settings::SettingsStore::open(&view.storage.data.config_dir()).unwrap();
    assert_eq!(reopened.get(KEEP_ONLINE), Some(json!(true)));
    drag(
        cx,
        &view,
        "devices.device.online",
        "devices.speech.this-computer",
    );
    assert_eq!(
        view.storage.settings.remote().routes.speech,
        [THIS_COMPUTER]
    );
    drag(
        cx,
        &view,
        "devices.device.online",
        "devices.cleanup.this-computer",
    );
    assert_eq!(
        view.storage.settings.remote().routes.cleanup,
        [ONLINE, THIS_COMPUTER]
    );
    right_click(cx, &view, "devices.device.online");
    assert!(!present(cx, &view, "devices.context.addSpeech"));
    click(cx, &view, "devices.context.forget");
    assert!(!present(cx, &view, "devices.device.online"));
    assert!(!present(cx, &view, "devices.cleanup.online"));
}

#[gpui_kit::test]
fn add_menu_can_restore_both_routes(cx: &mut TestAppContext) {
    let view = screen(cx, &[("oc2", Os::Android)]);
    view.devices.update(cx, |state, cx| {
        for kind in [ModelKind::Speech, ModelKind::Cleanup] {
            state.remove_from_route(kind, "oc2", cx).unwrap();
        }
    });
    frame(cx, &view);
    hover_device(cx, &view);
    click(cx, &view, "devices.device.oc2.add");
    click(cx, &view, "devices.addRoute.both");
    assert!(present(cx, &view, "devices.speech.oc2"));
    assert!(present(cx, &view, "devices.cleanup.oc2"));
}

#[gpui_kit::test]
fn a_dragged_row_can_move_this_computer_to_the_top(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android), ("ios", Os::Ios)]);
    let routes = || {
        let saved = view.storage.settings.remote().routes;
        (saved.speech.join(","), saved.cleanup.join(","))
    };
    let start = routes();
    assert_eq!(start.0, "ios,android,this-computer");
    drag(
        cx,
        &view,
        "devices.speech.ios.grip",
        "devices.speech.this-computer",
    );
    assert_eq!(
        routes(),
        ("android,ios,this-computer".into(), start.1.clone()),
        "only the speech route changes"
    );
    drag(
        cx,
        &view,
        "devices.speech.this-computer.grip",
        "devices.speech.android",
    );
    assert_eq!(routes().0, "this-computer,android,ios");
    drag(
        cx,
        &view,
        "devices.speech.ios.grip",
        "devices.heading.speech",
    );
    assert_eq!(routes().0, "ios,this-computer,android");
    assert!(!cx.update(|cx| cx.has_active_drag()), "the drag ends");
}

/// A pointer that reports only where a drag starts and where it ends, as assistive tools and some
/// drivers do: the first move that leaves the start picks the row up, and nothing moves after it.
#[gpui_kit::test]
fn a_drag_that_jumps_straight_to_its_drop_places_the_row_on_release(cx: &mut TestAppContext) {
    use gpui_kit::{
        InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point, px,
    };
    let view = screen(cx, &[("android", Os::Android), ("ios", Os::Ios)]);
    let routes = || view.storage.settings.remote().routes.speech.join(",");
    assert_eq!(routes(), "ios,android,this-computer");
    cx.update_window(view.handle, |_, window, cx| {
        let from = window.find("devices.speech.ios").bounds();
        let over = window.find("devices.speech.android").bounds();
        let start = from.center();
        let end = point(over.center().x, over.bottom() - px(6.0));
        let moved = |position, pressed_button| {
            MouseMoveEvent {
                position,
                pressed_button,
                modifiers: Default::default(),
            }
            .to_platform_input()
        };
        window.dispatch_event(moved(start, None), cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        window.dispatch_event(moved(start, Some(MouseButton::Left)), cx);
        window.dispatch_event(moved(end, Some(MouseButton::Left)), cx);
        window.render_frame(cx);
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: end,
                modifiers: Default::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    frame(cx, &view);
    assert_eq!(routes(), "android,ios,this-computer");
    assert!(!cx.update(|cx| cx.has_active_drag()), "the drag ends");
}

#[gpui_kit::test]
fn a_release_in_the_near_half_of_the_next_row_leaves_the_order(cx: &mut TestAppContext) {
    use gpui_kit::{
        InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point, px,
    };
    let view = screen(cx, &[("android", Os::Android), ("ios", Os::Ios)]);
    cx.update_window(view.handle, |_, window, cx| {
        let from = window.find("devices.speech.ios").bounds();
        let over = window.find("devices.speech.android").bounds();
        let start = from.center();
        let end = point(over.center().x, over.top() + px(6.0));
        let moved = |position, pressed_button| {
            MouseMoveEvent {
                position,
                pressed_button,
                modifiers: Default::default(),
            }
            .to_platform_input()
        };
        window.dispatch_event(moved(start, None), cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: start,
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
        window.dispatch_event(moved(end, Some(MouseButton::Left)), cx);
        window.render_frame(cx);
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: end,
                modifiers: Default::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    frame(cx, &view);
    assert_eq!(
        view.storage.settings.remote().routes.speech.join(","),
        "ios,android,this-computer",
        "a row that has not passed the middle of the next one stays where it was"
    );
}

#[gpui_kit::test]
fn route_rows_name_the_model_each_device_runs(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android), ("ios", Os::Ios)]);
    let catalog = hushpen_core::catalog::embedded();
    let local_speech = catalog.chosen_speech("").map(|entry| entry.name.clone());
    let local_cleanup = catalog
        .chosen_llm("")
        .map(|entry| entry.name.replace(" by Superwhisper", ""));
    let mut model = |id: &'static str| {
        cx.update_window(view.handle, |_, window, _| {
            window.find(id).label().map(str::to_owned)
        })
        .unwrap()
    };
    assert_eq!(model("devices.speech.android.model"), local_speech);
    assert_eq!(model("devices.speech.this-computer.model"), local_speech);
    assert_eq!(
        model("devices.cleanup.android.model").as_deref(),
        Some("Gemini Nano")
    );
    assert_eq!(
        model("devices.cleanup.ios.model").as_deref(),
        Some("Apple Intelligence")
    );
    assert_eq!(model("devices.cleanup.this-computer.model"), local_cleanup);
}

fn cleanup_screen(cx: &mut TestAppContext) -> Screen {
    use gpui_kit::{px, size};
    let view = screen(cx, &[]);
    cx.simulate_window_resize(
        view.handle,
        size(px(crate::theme::space::WINDOW_WIDTH), px(1200.0)),
    );
    frame(cx, &view);
    view
}

#[gpui_kit::test]
fn cleanup_timeout_no_limit_saves_zero(cx: &mut TestAppContext) {
    let view = cleanup_screen(cx);
    click(cx, &view, "devices.wait");
    click(cx, &view, "devices.wait.0");
    assert_eq!(view.storage.settings.get(WAIT_SETTING), Some(json!(0)));
    cx.update_window(view.handle, |_, window, _| {
        assert_eq!(
            window.find("devices.wait").label(),
            Some("Cleanup timeout: No limit")
        );
    })
    .unwrap();
    click(cx, &view, "devices.wait");
    click(cx, &view, "devices.wait.custom");
    assert_eq!(
        view.devices
            .read_with(cx, |state, cx| state.wait_input.read(cx).value()),
        "15"
    );
}

#[gpui_kit::test]
fn custom_cleanup_timeout_returns_to_a_preset(cx: &mut TestAppContext) {
    let view = cleanup_screen(cx);
    click(cx, &view, "devices.wait");
    click(cx, &view, "devices.wait.custom");
    assert!(present(cx, &view, "devices.wait.customInput"));
    cx.simulate_keystrokes(view.handle, "4 5");
    frame(cx, &view);
    assert_eq!(view.storage.settings.get(WAIT_SETTING), Some(json!(45_000)));
    click(cx, &view, "devices.wait");
    click(cx, &view, "devices.wait.10000");
    assert!(!present(cx, &view, "devices.wait.customInput"));
    assert_eq!(view.storage.settings.get(WAIT_SETTING), Some(json!(10_000)));
}

#[gpui_kit::test]
fn invalid_cleanup_timeout_restores_saved_seconds(cx: &mut TestAppContext) {
    let view = cleanup_screen(cx);
    // GPUI only dispatches blur events in the active test window.
    cx.update_window(view.handle, |_, window, _| window.activate_window())
        .unwrap();
    frame(cx, &view);
    click(cx, &view, "devices.wait");
    click(cx, &view, "devices.wait.custom");
    for text in [" 1.5 ", "0", "9999", ""] {
        cx.update_window(view.handle, |_, window, cx| {
            let input = view.devices.read(cx).wait_input.clone();
            input.update(cx, |input, cx| input.replace_all(text, window, cx));
        })
        .unwrap();
        frame(cx, &view);
        assert_eq!(view.storage.settings.get(WAIT_SETTING), Some(json!(1500)));
    }
    click(cx, &view, "devices.wait");
    assert_eq!(
        view.devices
            .read_with(cx, |state, cx| state.wait_input.read(cx).value()),
        "1.5"
    );
}

#[gpui_kit::test]
fn disabling_local_models_hides_the_local_cleanup_options(cx: &mut TestAppContext) {
    let view = cleanup_screen(cx);
    right_click(cx, &view, "devices.cleanup.this-computer");
    click(cx, &view, "devices.context.removeCleanup");
    assert!(!present(cx, &view, "devices.unload"));
    view.devices.update(cx, |state, cx| {
        state.set_setting("cleanup.fallback", serde_json::json!("local"), cx);
    });
    assert!(present(cx, &view, "devices.unload"));
    click(cx, &view, "devices.noLocal");
    assert!(!present(cx, &view, "devices.unload"));
    cx.update_window(view.handle, |_, window, _| {
        assert_eq!(
            window.find("devices.fallback").label(),
            Some("If cleanup fails: Try the next device")
        );
    })
    .unwrap();
    click(cx, &view, "devices.fallback");
    assert!(present(cx, &view, "devices.fallback.next"));
    assert!(!present(cx, &view, "devices.fallback.local"));
}

#[gpui_kit::test]
fn only_adding_a_device_works_while_remote_use_is_off(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android)]);
    view.devices
        .update(cx, |state, cx| state.set_enabled(false, cx).unwrap());
    frame(cx, &view);
    click(cx, &view, "devices.noLocal");
    assert!(!view.storage.settings.remote().no_local_models);
    click(cx, &view, "devices.add");
    assert!(view.devices.read_with(cx, |state, _| state.sheet.is_some()));
    view.devices.update(cx, |state, cx| state.close(cx));
    frame(cx, &view);
    click(cx, &view, "devices.enabled");
    assert!(view.storage.settings.remote().enabled);
    click(cx, &view, "devices.noLocal");
    assert!(view.storage.settings.remote().no_local_models);
}

#[gpui_kit::test]
fn the_details_offer_only_the_unload_rules_the_system_allows(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android), ("ios", Os::Ios)]);
    details(cx, &view, "ios");
    click(cx, &view, "devices.rule");
    assert!(
        !present(cx, &view, "devices.rule.list"),
        "an iPhone has one rule"
    );
    details(cx, &view, "android");
    click(cx, &view, "devices.rule");
    for option in [
        "devices.rule.KeepLoaded",
        "devices.rule.AfterIdle",
        "devices.rule.WhenMemoryLow",
        "devices.rule.WhileServerModeOpen",
    ] {
        assert!(present(cx, &view, option), "{option}");
    }
    assert!(!present(cx, &view, "devices.idleTime"));
    click(cx, &view, "devices.rule.AfterIdle");
    let saved = view.storage.settings.remote();
    assert_eq!(saved.devices[0].unload_rule, UnloadRule::AfterIdle(15));
    assert!(present(cx, &view, "devices.idleTime"));
}

#[gpui_kit::test]
fn remove_device_asks_in_a_row_before_it_forgets(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android)]);
    details(cx, &view, "android");
    click(cx, &view, "devices.remove");
    assert!(present(cx, &view, "devices.forget.ask"));
    click(cx, &view, "devices.forget.cancel");
    assert!(!present(cx, &view, "devices.forget.ask"));
    assert_eq!(view.storage.settings.remote().devices.len(), 1);
    click(cx, &view, "devices.remove");
    click(cx, &view, "devices.forget");
    assert!(view.storage.settings.remote().devices.is_empty());
    assert!(!present(cx, &view, "devices.sheet"));
}

#[test]
fn the_machine_search_matches_every_word_in_any_case() {
    let ssh = "Host lin1\n  HostName 100.64.0.7\n";
    let tailscale = r#"{"Peer":{"b":{"HostName":"home-nas","DNSName":"home-nas.tail1234.ts.net.","TailscaleIPs":["100.88.3.17"]}}}"#;
    let hosts = hushpen_core::remote::remote_hosts(ssh, tailscale).expect("a Tailscale status");
    let names = |query: &str| -> Vec<String> {
        hosts
            .iter()
            .filter(|host| add::host_matches(host, query))
            .map(|host| host.name.clone())
            .collect()
    };
    assert_eq!(names("").len(), 2, "an empty search keeps every machine");
    assert_eq!(names("NAS"), ["home-nas"]);
    assert_eq!(names("100.64"), ["lin1"], "the address counts");
    assert_eq!(
        names("tailscale nas"),
        ["home-nas"],
        "where it was found counts"
    );
    assert!(names("lin1 nas").is_empty(), "every word must match");
}

/// Every focusable node of every Devices sheet is painted, so `focused()` answers. A machine the
/// search hides keeps only its room: a hidden Set Up button was a tab stop nobody could see, and
/// its unread focus made the pixel scan panic on `devices.add.ssh.studio`.
#[gpui_kit::test]
fn every_sheet_node_reports_its_focus(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android)]);
    let check = |cx: &mut TestAppContext, view: &Screen, what: &str| {
        cx.update_window(view.handle, |_, window, _| {
            for node in gpui_kit::base::test_support::snapshots(window) {
                let path = node.path().to_vec();
                let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| node.focused()));
                assert!(ok.is_ok(), "{what}: no focus binding for {path:?}");
            }
        })
        .unwrap();
    };
    check(cx, &view, "page");
    attach_online(&view, cx);
    for method in [AddMethod::Nearby, AddMethod::Online, AddMethod::Remote] {
        view.devices
            .update(cx, |state, cx| state.select_method(method, cx));
        frame(cx, &view);
        check(cx, &view, "add");
    }
    let ssh = "Host studio\n  HostName studio.local\n";
    let tailscale = r#"{"Peer":{"b":{"HostName":"home-nas","DNSName":"home-nas.tail1234.ts.net.","TailscaleIPs":["100.88.3.17"]}}}"#;
    let hosts = hushpen_core::remote::remote_hosts(ssh, tailscale).expect("a Tailscale status");
    let devices = view.devices.clone();
    cx.update_window(view.handle, |_, window, cx| {
        devices.update(cx, |state, cx| {
            state.set_hosts(hosts, cx);
            state
                .search
                .update(cx, |input, cx| input.set_value("nas", window, cx));
        })
    })
    .unwrap();
    frame(cx, &view);
    assert!(present(cx, &view, "devices.add.room.studio"));
    check(cx, &view, "add, search hides a machine");
    view.devices.update(cx, |state, cx| state.close(cx));
    details(cx, &view, "android");
    check(cx, &view, "details");
}

/// Answers `GET /models` with the fixture of OpenRouter, and keeps the address and key of every
/// request it gets.
#[derive(Default)]
struct Models {
    asked: std::sync::Mutex<Vec<(String, Option<String>)>>,
}

impl Models {
    fn asked(&self) -> Vec<(String, Option<String>)> {
        self.asked.lock().unwrap().clone()
    }
}

impl crate::net::endpoint::Transport for Models {
    fn test_connection(
        &self,
        config: &crate::net::endpoint::Config,
    ) -> Result<(), crate::net::endpoint::Failure> {
        self.models(config).map(|_| ())
    }

    fn models(
        &self,
        config: &crate::net::endpoint::Config,
    ) -> Result<String, crate::net::endpoint::Failure> {
        self.asked
            .lock()
            .unwrap()
            .push((config.url.clone(), config.key.clone()));
        Ok(include_str!("../../../hushpen-core/tests/fixtures/openrouter-models.json").into())
    }

    fn complete(
        &self,
        _: &crate::net::endpoint::Config,
        _: &str,
        _: &str,
        _: u32,
    ) -> Result<String, crate::net::endpoint::Failure> {
        unreachable!("Devices never asks for a completion")
    }
}

fn attach_online(view: &Screen, cx: &mut TestAppContext) -> Arc<Models> {
    let models = Arc::new(Models::default());
    let transport = Arc::clone(&models);
    view.devices
        .update(cx, |state, _| state.attach_transport(transport));
    models
}

/// Types into one of the Online sheet's fields.
fn type_online(
    cx: &mut TestAppContext,
    view: &Screen,
    field: fn(&Devices) -> Entity<InputState>,
    text: &str,
) {
    let devices = view.devices.clone();
    let text = text.to_owned();
    cx.update_window(view.handle, |_, window, cx| {
        let input = field(devices.read(cx));
        input.update(cx, |input, cx| input.set_value(text, window, cx));
    })
    .unwrap();
    frame(cx, view);
}

/// Everything saved: the settings and the secrets file.
fn saved(view: &Screen) -> (serde_json::Map<String, serde_json::Value>, String) {
    let secrets = std::fs::read_to_string(view.storage.secrets.path()).unwrap_or_default();
    (view.storage.settings.values(), secrets)
}

#[gpui_kit::test]
fn endpoint_sheet_saves_edits_and_removes_both_routes(cx: &mut TestAppContext) {
    let view = screen(cx, &[]);
    let models = attach_online(&view, cx);
    click(cx, &view, "devices.add-endpoint");
    click(cx, &view, "devices.endpoint.fetch");
    assert!(present(cx, &view, "devices.sheet.notice"));
    type_online(
        cx,
        &view,
        |s| s.endpoint.as_ref().unwrap().key.clone(),
        "test-key",
    );
    click(cx, &view, "devices.endpoint.fetch");
    let provider = hushpen_core::online::EndpointProvider::ChatGpt;
    assert_eq!(
        models.asked(),
        [(provider.base_url().into(), Some("test-key".into()))]
    );
    click(cx, &view, "devices.endpoint.save");
    let remote = view.storage.settings.remote();
    let endpoint = &remote.endpoints[0];
    let id = &endpoint.id;
    assert_eq!(remote.routes.speech, [id.as_str(), THIS_COMPUTER]);
    assert_eq!(remote.routes.cleanup, [id.as_str(), THIS_COMPUTER]);
    assert_eq!(
        view.storage.secrets.endpoint_key(id).as_deref(),
        Some("test-key")
    );
    let edit = |cx: &mut TestAppContext| {
        cx.update_window(view.handle, |_, window, cx| {
            window.click(crate::hook::id("devices", &format!("device.{id}.info")), cx);
        })
        .unwrap();
        frame(cx, &view);
    };
    edit(cx);
    click(cx, &view, "devices.endpoint.provider");
    click(cx, &view, "devices.endpoint.provider.claude");
    click(cx, &view, "devices.endpoint.speech.enabled");
    assert!(present(cx, &view, "devices.endpoint.roles.help"));
    click(cx, &view, "devices.endpoint.save");
    assert!(
        present(cx, &view, "devices.sheet.notice"),
        "the previous key cannot follow a provider change"
    );
    type_online(
        cx,
        &view,
        |s| s.endpoint.as_ref().unwrap().key.clone(),
        "claude-key",
    );
    click(cx, &view, "devices.endpoint.save");
    let edited = view.storage.settings.remote();
    assert_eq!(edited.endpoints[0].name, "Claude");
    assert!(!edited.endpoints[0].serves.speech);
    assert_eq!(edited.routes.speech, [THIS_COMPUTER]);
    assert_eq!(edited.routes.cleanup, remote.routes.cleanup);
    view.devices.update(cx, |state, cx| {
        state.remove_from_route(ModelKind::Cleanup, id, cx).unwrap()
    });
    frame(cx, &view);
    for target in [
        "devices.speech.this-computer",
        "devices.cleanup.this-computer",
    ] {
        cx.update_window(view.handle, |_, window, cx| {
            window.drag_to(
                crate::hook::id("devices", &format!("device.{id}")),
                target,
                cx,
            );
        })
        .unwrap();
        frame(cx, &view);
    }
    assert_eq!(view.storage.settings.remote().routes, edited.routes);
    edit(cx);
    click(cx, &view, "devices.endpoint.remove");
    let removed = view.storage.settings.remote();
    assert!(removed.endpoints.is_empty());
    assert_eq!(removed.routes.cleanup, [THIS_COMPUTER]);
    assert!(view.storage.secrets.endpoint_key(id).is_none());
}

#[gpui_kit::test]
fn endpoint_model_buttons_align_and_search_accepts_unlisted_ids(cx: &mut TestAppContext) {
    let view = screen(cx, &[]);
    click(cx, &view, "devices.add-endpoint");
    let speech = "devices.endpoint.speech";
    let cleanup = "devices.endpoint.cleanup";
    cx.update_window(view.handle, |_, window, _| {
        let speech = window.find(speech).bounds();
        let cleanup = window.find(cleanup).bounds();
        assert_eq!(
            speech.size.width,
            gpui_kit::px(crate::theme::size::FIELD_WIDTH)
        );
        assert_eq!(speech.size.width, cleanup.size.width);
        assert_eq!(speech.left(), cleanup.left());
    })
    .unwrap();
    for (button, search, custom) in [
        (
            speech,
            "devices.endpoint.speech.list.search",
            "devices.endpoint.speech.list.custom",
        ),
        (
            cleanup,
            "devices.endpoint.cleanup.list.search",
            "devices.endpoint.cleanup.list.custom",
        ),
    ] {
        click(cx, &view, button);
        cx.update_window(view.handle, |_, window, cx| {
            assert_eq!(window.find(search).focused(), Some(true));
            window.input("vendor/My-Model:1", cx);
        })
        .unwrap();
        frame(cx, &view);
        assert!(present(cx, &view, custom));
        if button == speech {
            click(cx, &view, custom);
        } else {
            cx.update_window(view.handle, |_, window, cx| window.press("enter", cx))
                .unwrap();
            frame(cx, &view);
        }
        assert!(!present(cx, &view, search));
        cx.update_window(view.handle, |_, window, _| {
            assert!(
                window
                    .find(button)
                    .label()
                    .unwrap()
                    .ends_with("vendor/My-Model:1")
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn online_cleanup_lists_free_models_and_joins_the_cleanup_route(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android)]);
    let models = attach_online(&view, cx);
    view.devices
        .update(cx, |state, cx| state.select_method(AddMethod::Online, cx));
    frame(cx, &view);
    // The list loads once, from the fixture, and only free text models show.
    assert!(present(cx, &view, "devices.online.model.0"));
    assert!(present(cx, &view, "devices.online.model.3"));
    assert!(!present(cx, &view, "devices.online.model.4"));
    assert!(
        view.devices
            .read_with(cx, |state, _| state.online.fetched_at > 0)
    );
    // A key is still missing, so Add waits.
    click(cx, &view, "devices.online.model.0");
    click(cx, &view, "devices.online.add");
    assert!(!view.devices.read_with(cx, |state, _| state.has_online()));
    type_online(cx, &view, |state| state.online_key.clone(), "sk-or-test");
    click(cx, &view, "devices.online.add");
    let url = hushpen_core::endpoint::OPENROUTER_URL;
    assert_eq!(
        view.storage.secrets.online_api_key(url).as_deref(),
        Some("sk-or-test")
    );
    // Settings > Cleanup's endpoint is not touched.
    assert_eq!(view.storage.secrets.endpoint_api_key(), None);
    assert_eq!(
        view.storage.settings.get("cleanup.llm.endpointUrl"),
        Some(serde_json::json!(""))
    );
    // The free list is public: it never carries a key.
    assert!(!models.asked().is_empty());
    assert!(
        models
            .asked()
            .iter()
            .all(|(to, key)| to == url && key.is_none())
    );
    let remote = view.storage.settings.remote();
    assert_eq!(remote.routes.cleanup, ["android", ONLINE, THIS_COMPUTER]);
    assert_eq!(
        view.devices.read_with(cx, |state, _| state.online_model()),
        "nvidia/nemotron-3.5-lightning:free"
    );
    assert!(present(cx, &view, "devices.cleanup.online.badge"));
    assert!(present(cx, &view, "devices.device.online"));
    // The options save the rule and the unload time; Remove takes online cleanup out again.
    // The options sit below the window's fold, so their saves run straight.
    view.devices.update(cx, |state, cx| {
        state.set_setting("cleanup.fallback", serde_json::json!("skip"), cx);
        state.set_setting("cleanup.llm.unloadMinutes", serde_json::json!(5), cx);
        assert_eq!(state.notice, None);
    });
    assert_eq!(
        view.storage.settings.get("cleanup.fallback"),
        Some(serde_json::json!("skip"))
    );
    assert_eq!(
        view.storage.settings.get("cleanup.llm.unloadMinutes"),
        Some(serde_json::json!(5))
    );
    view.devices
        .update(cx, |state, cx| state.select_method(AddMethod::Online, cx));
    frame(cx, &view);
    click(cx, &view, "devices.online.remove");
    assert_eq!(
        view.storage.settings.remote().routes.cleanup,
        ["android", THIS_COMPUTER]
    );
}

#[gpui_kit::test]
fn opening_and_closing_the_online_sheet_saves_nothing(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android)]);
    attach_online(&view, cx);
    let before = saved(&view);
    view.devices
        .update(cx, |state, cx| state.select_method(AddMethod::Online, cx));
    frame(cx, &view);
    click(cx, &view, "devices.online.model.1");
    view.devices
        .update(cx, |state, cx| state.set_service(Service::Custom, cx));
    type_online(
        cx,
        &view,
        |state| state.online_url.clone(),
        "https://box.example/v1",
    );
    type_online(cx, &view, |state| state.online_key.clone(), "sk-typed");
    type_online(cx, &view, |state| state.online_model_input.clone(), "m");
    click(cx, &view, "devices.online.cancel");
    assert_eq!(saved(&view), before);
    // A typed key that was not added is dropped from the field.
    view.devices
        .update(cx, |state, cx| state.select_method(AddMethod::Online, cx));
    frame(cx, &view);
    assert_eq!(
        view.devices.read_with(cx, |state, cx| state
            .online_key
            .read(cx)
            .value()
            .to_string()),
        ""
    );
    assert_eq!(
        view.devices.read_with(cx, |state, _| state.online_service),
        Service::OpenRouter
    );
}

#[gpui_kit::test]
fn a_new_service_never_gets_the_key_of_the_old_one(cx: &mut TestAppContext) {
    let view = screen(cx, &[("android", Os::Android)]);
    let models = attach_online(&view, cx);
    let openrouter = hushpen_core::endpoint::OPENROUTER_URL;
    let other = "https://other.example/v1";
    view.storage
        .secrets
        .set_online_api_key(Some("sk-or-old"), openrouter)
        .unwrap();
    view.devices
        .update(cx, |state, cx| state.select_method(AddMethod::Online, cx));
    frame(cx, &view);
    view.devices
        .update(cx, |state, cx| state.set_service(Service::Custom, cx));
    type_online(cx, &view, |state| state.online_url.clone(), other);
    type_online(cx, &view, |state| state.online_model_input.clone(), "m");
    assert!(
        !view
            .devices
            .read_with(cx, |state, cx| state.draft_key_saved(cx)),
        "the sheet does not offer the old key for the new address"
    );
    click(cx, &view, "devices.online.add");
    assert!(view.devices.read_with(cx, |state, _| state.has_online()));
    assert_eq!(view.storage.secrets.online_api_key(other), None);
    assert_eq!(
        view.storage.secrets.online_api_key(openrouter),
        None,
        "the old key is dropped with its address"
    );
    assert!(
        models
            .asked()
            .iter()
            .all(|(to, key)| to != other && key.is_none())
    );
}
