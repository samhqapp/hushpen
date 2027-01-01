//! Quick settings on Home, with the speech models of the controller rig.

use super::{AiParts, Parts, Settings};
use crate::controller::testkit::{PARAKEET_ID, Rig, SMALL_ID, click_scrolled, rig, settle};
use crate::devices::tests::host;
use crate::history::History;
use crate::mic::MicEvent;
use crate::shell::Shell;
use crate::theme::{self, space};
use crate::views::View;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds,
    WindowOptions, px, size,
};
use hushpen_audio::InputDevice;
use hushpen_core::os::Os;
use hushpen_core::remote::THIS_COMPUTER;
use hushpen_store::settings::RemoteSettings;
use serde_json::json;
use std::rc::Rc;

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

#[gpui_kit::test]
fn the_card_shows_all_its_settings_at_once(cx: &mut TestAppContext) {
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
    for id in controls {
        assert!(present(cx, &home, id), "{id}");
    }
    let bounds = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(home.handle, |_, window, _| window.find(id).bounds())
            .unwrap()
    };
    let (quick, recent) = (bounds(cx, "settings.quick"), bounds(cx, "home.recent"));
    assert_eq!(quick.top(), recent.top(), "the two cards are in one row");
    assert_eq!(quick.bottom(), recent.bottom(), "and as high as each other");
    for id in controls.into_iter().filter(|id| !id.ends_with("row")) {
        let control = bounds(cx, id);
        assert!(control.right() <= quick.right(), "{id} stays in the card");
    }
}

#[gpui_kit::test]
fn record_is_in_the_title_bar_and_nothing_else_asks_for_an_answer(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID]);
    let record = cx
        .update_window(home.handle, |_, window, _| {
            window.find("home.record").bounds()
        })
        .unwrap();
    assert!(record.bottom() <= px(space::TOOLBAR_HEIGHT));
    home.shell
        .update(cx, |shell, cx| shell.select(View::Models, cx));
    frame(cx, &home);
    assert!(!present(cx, &home, "home.record"), "only on Home");
}

#[gpui_kit::test]
fn a_notice_shows_above_the_numbers(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID]);
    home.settings.update(cx, |me, cx| {
        me.notice = Some("The speech model could not be changed.".into());
        cx.notify();
    });
    home.shell.update(cx, |_, cx| cx.notify());
    frame(cx, &home);
    let (notice, numbers) = cx
        .update_window(home.handle, |_, window, _| {
            (
                window.find("settings.quick.notice").bounds(),
                window.find("home.words").bounds(),
            )
        })
        .unwrap();
    assert!(notice.bottom() <= numbers.top());
}

#[gpui_kit::test]
fn home_changes_the_same_settings_as_the_pages(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID, SMALL_ID]);
    let stored = |key: &str| home.rig.storage.settings.get(key);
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
    let leads_to_devices = |cx: &mut TestAppContext, remote: &RemoteSettings| {
        home.rig.storage.settings.set_remote(remote).unwrap();
        home.shell.update(cx, |_, cx| cx.notify());
        frame(cx, &home);
        assert!(present(cx, &home, "settings.quick.devices"));
        assert!(!present(cx, &home, "settings.quick.model"));
    };
    leads_to_devices(cx, &remote);

    remote.routes.speech = vec![THIS_COMPUTER.into()];
    remote.no_local_models = true;
    leads_to_devices(cx, &remote);
    assert!(
        present(cx, &home, "settings.quick.no-device"),
        "and says what is missing"
    );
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
    assert!(present(cx, &home, "home.notice"), "and says why");
    assert!(!present(cx, &home, "settings.quick.model"));
    click(cx, &home, "settings.quick.models");
    let shown = home.shell.read_with(cx, |shell, _| shell.active());
    assert_eq!(shown, View::Models);
}

/// The things people change most, each from Home with real clicks. The new hold key is pressed,
/// not clicked, so that one is in the tests of the shortcuts.
#[gpui_kit::test]
fn the_common_changes_take_three_clicks_at_most(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID, SMALL_ID]);
    let mics = ["one", "two"].map(|id| InputDevice {
        id: id.into(),
        name: format!("Microphone {id}"),
        is_default: id == "one",
        ..InputDevice::default()
    });
    home.rig.mic.update(cx, |mic, cx| {
        mic.handle(MicEvent::Devices(Ok(mics.to_vec())), cx)
    });
    // A press in the middle of the slider gives its first value again, so it starts elsewhere.
    let quiet = json!(1.0);
    home.rig
        .storage
        .settings
        .set("audio.inputGain", quiet)
        .unwrap();
    const SETTINGS: &str = "sidebar.settings";
    let mut tasks = vec![
        (
            vec!["settings.cleanup.ai"],
            "cleanup.llm.enabled",
            json!(true),
        ),
        (
            vec!["settings.audio.sounds"],
            "audio.cueSounds",
            json!(false),
        ),
        (
            vec!["home.mic.picker", "home.mic.device.2"],
            "audio.inputDeviceId",
            json!("two"),
        ),
        (
            vec!["home.language", "home.language.option.en"],
            "dictation.language",
            json!("en"),
        ),
        (
            vec![
                "settings.quick.model",
                "settings.quick.model.option.small-q5_1",
            ],
            "dictation.modelId",
            json!(SMALL_ID),
        ),
        (
            vec![SETTINGS, "settings.audio.inputGain"],
            "audio.inputGain",
            json!(1.5),
        ),
        (
            vec![SETTINGS, "settings.general.bar.top"],
            "overlay.position",
            json!("top"),
        ),
        (
            vec![
                SETTINGS,
                "settings.general.profile",
                "settings.general.profile.option.email",
            ],
            "cleanup.profile",
            json!("email"),
        ),
        (
            vec![
                SETTINGS,
                "settings.path.cleanup",
                "settings.cleanup.spokenPunctuation",
            ],
            "cleanup.spokenPunctuation",
            json!(false),
        ),
    ];
    let calls = hushpen_platform::meeting_probe::supported();
    if calls {
        let off = vec![SETTINGS, "settings.meetings.mode.off"];
        tasks.push((off, "meetings.mode", json!("off")));
    }
    // The page and the field of the hold key.
    let mut clicks = 2 + if calls { 0 } else { 2 };
    for (steps, key, wanted) in tasks {
        home.shell
            .update(cx, |shell, cx| shell.select(View::Home, cx));
        frame(cx, &home);
        assert_ne!(home.rig.storage.settings.get(key), Some(wanted.clone()));
        clicks += steps.len();
        for id in steps {
            if id.contains(".option.") || id.contains(".device.") {
                click(cx, &home, id);
            } else {
                click_scrolled(cx, home.handle, id);
            }
        }
        settle(cx, &home.rig);
        assert_eq!(
            home.rig.storage.settings.get(key),
            Some(wanted),
            "{key} after its clicks"
        );
    }
    assert_eq!(clicks, 22, "for the eleven changes");
}
