//! Quick settings on Home, with the speech models of the controller rig.

use super::{AiParts, Parts, Settings};
use crate::controller::testkit::{PARAKEET_ID, Rig, SMALL_ID, rig, settle};
use crate::history::History;
use crate::shell::Shell;
use crate::theme::{self, space};
use crate::views::View;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds,
    WindowOptions, px, size,
};
use serde_json::json;
use std::rc::Rc;

struct Home {
    rig: Rig,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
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
        shell.attach_settings(settings, cx);
        shell.select(View::Home, cx);
    });
    let home = Home { rig, handle, shell };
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
fn home_changes_the_same_settings_as_the_pages(cx: &mut TestAppContext) {
    let home = home(cx, &[PARAKEET_ID, SMALL_ID]);
    let stored = |key: &str| home.rig.storage.settings.get(key);
    for id in [
        "settings.quick.heading",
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
fn without_a_speech_model_home_opens_models(cx: &mut TestAppContext) {
    let home = home(cx, &[]);
    assert!(!present(cx, &home, "settings.quick.model"));
    click(cx, &home, "settings.quick.models");
    let shown = home.shell.read_with(cx, |shell, _| shell.active());
    assert_eq!(shown, View::Models);
}
