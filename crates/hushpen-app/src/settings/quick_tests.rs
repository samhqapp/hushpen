//! Quick settings on Home, with the speech models of the controller rig.

use super::{AiParts, Parts, Settings};
use crate::controller::testkit::{PARAKEET_ID, Rig, SMALL_ID, rig, settle};
use crate::devices::tests::host;
use crate::history::History;
use crate::motion;
use crate::shell::Shell;
use crate::theme::{self, space};
use crate::views::View;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds,
    WindowOptions, px, size,
};
use hushpen_core::os::Os;
use hushpen_core::remote::THIS_COMPUTER;
use hushpen_store::settings::RemoteSettings;
use serde_json::json;
use std::rc::Rc;
use std::time::Duration;

struct Home {
    rig: Rig,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    settings: Entity<Settings>,
}

fn home(cx: &mut TestAppContext, models: &[&str]) -> Home {
    let rig = rig(cx, models, PARAKEET_ID);
    cx.update(gpui_kit::init);
    cx.update(theme::install);
    let (handle, shell) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(space::WINDOW_WIDTH), px(space::WINDOW_HEIGHT)),
                })),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Shell::new(window, cx)),
        )
        .expect("open test window")
    });
    let settings = cx.new(|cx| {
        Settings::new(
            Parts {
                storage: Rc::clone(&rig.storage),
                mic: rig.mic.clone(),
                login: None,
                default_data_dir: None,
                restart: None,
            },
            cx,
        )
    });
    settings.update(cx, |settings, cx| {
        settings.attach_ai(
            AiParts {
                models: rig.models.clone(),
                catalog: hushpen_core::catalog::embedded(),
                loading: Rc::new(|| false),
            },
            cx,
        )
    });
    let (storage, controller) = (Rc::clone(&rig.storage), rig.controller.clone());
    let history = cx
        .update_window(handle, |_, window, cx| {
            cx.new(|cx| History::new(storage, controller, window, cx))
        })
        .unwrap();
    shell.update(cx, |shell, cx| {
        shell.attach_dictation(rig.dictation.clone(), cx);
        shell.attach_history(history, cx);
        shell.attach_settings(settings.clone(), cx);
        shell.select(View::Home, cx);
    });
    let home = Home {
        rig,
        handle,
        shell,
        settings,
    };
    frame(cx, &home);
    home
}

fn frame(cx: &mut TestAppContext, home: &Home) {
    cx.run_until_parked();
    cx.update_window(home.handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn click(cx: &mut TestAppContext, home: &Home, id: &'static str) {
    cx.update_window(home.handle, |_, window, cx| window.click(id, cx))
        .unwrap();
    frame(cx, home);
}

fn present(cx: &mut TestAppContext, home: &Home, id: &'static str) -> bool {
    cx.update_window(home.handle, |_, window, _| window.try_find(id).is_some())
        .unwrap()
}

fn open(cx: &mut TestAppContext, home: &Home) {
    click(cx, home, "settings.quick.toggle");
}

fn summary(cx: &mut TestAppContext, home: &Home) -> String {
    cx.update_window(home.handle, |_, window, _| {
        let summary = window.find("settings.quick.summary");
        summary.label().unwrap().to_owned()
    })
    .unwrap()
}

#[gpui_kit::test]
fn the_card_sums_up_the_settings_and_opens_on_all_of_them(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID]);
    let controls = [
        "home.language",
        "settings.quick.model",
        "settings.cleanup.ai",
        "settings.quick.mic.row",
        "settings.audio.sounds",
        "settings.audio.muteWhileDictating",
    ];
    assert!(present(cx, &home, "settings.quick.heading"));
    assert!(summary(cx, &home).starts_with("Auto \u{b7} "));
    for expanded in [false, true, false] {
        for id in controls {
            assert_eq!(present(cx, &home, id), expanded, "{id}");
        }
        open(cx, &home);
    }
}

#[gpui_kit::test]
fn a_notice_shows_while_the_card_is_folded(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID]);
    home.settings.update(cx, |me, cx| {
        me.notice = Some("The speech model could not be changed.".into());
        cx.notify();
    });
    home.shell.update(cx, |_, cx| cx.notify());
    frame(cx, &home);
    assert!(present(cx, &home, "settings.quick.notice"));
    assert!(!present(cx, &home, "home.language"));
}

#[gpui_kit::test]
fn the_card_grows_in_place_and_reduce_motion_opens_it_at_once(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID]);
    let height = |cx: &mut TestAppContext| {
        cx.update_window(home.handle, |_, window, _| {
            window.find("settings.quick").bounds().size.height
        })
        .unwrap()
    };
    let later = |cx: &mut TestAppContext, time: Duration| {
        cx.executor().advance_clock(time);
        cx.update_window(home.handle, |_, window, cx| {
            window.simulate_next_frame(cx);
        })
        .unwrap();
        frame(cx, &home);
    };
    let folded = height(cx);
    cx.update(|cx| cx.set_global(motion::tests::Play));
    open(cx, &home);
    later(cx, motion::BASE / 4);
    let halfway = height(cx);
    later(cx, motion::BASE);
    let full = height(cx);
    assert!(
        folded < halfway && halfway < full,
        "{folded} {halfway} {full}"
    );

    cx.update(|cx| cx.set_reduce_motion(true));
    open(cx, &home);
    assert_eq!(height(cx), folded);
    open(cx, &home);
    assert_eq!(height(cx), full);
}

#[gpui_kit::test]
fn home_changes_the_same_settings_as_the_pages(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID, SMALL_ID]);
    let stored = |key: &str| home.rig.storage.settings.get(key);
    open(cx, &home);
    for id in [
        "home.language",
        "settings.quick.model",
        "settings.quick.mic.row",
    ] {
        assert!(present(cx, &home, id), "{id}");
    }

    click(cx, &home, "home.language");
    click(cx, &home, "home.language.option.en");
    assert_eq!(stored("dictation.language"), Some(json!("en")));

    click(cx, &home, "settings.quick.model");
    click(cx, &home, "settings.quick.model.option.small-q5_1");
    settle(cx, &home.rig);
    assert_eq!(stored("dictation.modelId"), Some(json!(SMALL_ID)));

    let shown = |cx: &mut TestAppContext| home.shell.read_with(cx, |shell, _| shell.active());
    assert_eq!(shown(cx), View::Home);
    click(cx, &home, "settings.quick.model");
    click(cx, &home, "settings.quick.model.option.more");
    assert_eq!(shown(cx), View::Models);
}

#[gpui_kit::test]
fn with_this_computer_as_the_backup_home_names_devices(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID, SMALL_ID]);
    let mut remote = home.rig.storage.settings.remote();
    remote.enabled = true;
    remote.devices = vec![host("server", Os::Linux)];
    remote.routes.speech = vec!["server".into(), THIS_COMPUTER.into()];
    open(cx, &home);
    let detail = |cx: &mut TestAppContext, remote: &RemoteSettings| {
        home.rig.storage.settings.set_remote(remote).unwrap();
        home.shell.update(cx, |_, cx| cx.notify());
        frame(cx, &home);
        assert!(present(cx, &home, "settings.quick.devices"));
        assert!(!present(cx, &home, "settings.quick.model"));
        cx.update_window(home.handle, |_, window, _| {
            let detail = window.find("settings.quick.model.row.detail");
            detail.label().unwrap().to_owned()
        })
        .unwrap()
    };
    assert!(detail(cx, &remote).contains("set in Devices"));

    remote.routes.speech = vec![THIS_COMPUTER.into()];
    remote.no_local_models = true;
    assert_eq!(detail(cx, &remote), "No device is set for speech");
}

#[gpui_kit::test]
fn a_notice_waits_until_a_view_shows_it_and_then_stays_there(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID]);
    let go = |cx: &mut TestAppContext, view| {
        home.shell.update(cx, |shell, cx| shell.select(view, cx));
        frame(cx, &home);
    };
    go(cx, View::History);
    home.settings.update(cx, |me, cx| {
        me.notice = Some("The data folder could not be moved.".into());
        cx.notify();
    });
    go(cx, View::Dictionary);
    go(cx, View::Settings);
    assert!(present(cx, &home, "settings.notice"));
    go(cx, View::Home);
    assert!(!present(cx, &home, "settings.quick.notice"));
}

#[gpui_kit::test]
fn without_a_speech_model_home_opens_models(cx: &mut TestAppContext) {
    let home = home(cx, &[]);
    assert!(summary(cx, &home).contains("No speech model"));
    open(cx, &home);
    assert!(!present(cx, &home, "settings.quick.model"));
    click(cx, &home, "settings.quick.models");
    let shown = home.shell.read_with(cx, |shell, _| shell.active());
    assert_eq!(shown, View::Models);
}
