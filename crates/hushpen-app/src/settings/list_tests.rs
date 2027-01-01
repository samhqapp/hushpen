//! The Settings pages in a window: what each page holds, the ways to General and back, the search
//! and its hits, Esc, Cmd+F or Ctrl+F, the sliders and the pickers.

use super::search::{self, ROWS};
use super::tests::{Rig, read, rig, value};
use super::{Place, Section, SettingsPage, slots};
use crate::controller::testkit;
use crate::shell::Shell;
use crate::shortcuts::Shortcuts;
use crate::theme;
use crate::views::View;
use gpui_kit::component::input::InputState;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Focusable as _, Point, ScrollDelta,
    SharedString, TestAppContext, WindowBounds, WindowOptions, point, px, size,
};
use hushpen_core::shortcut::{Platform, Slot};
use serde_json::json;

struct Shown {
    rig: Rig,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
}

fn shown(cx: &mut TestAppContext) -> Shown {
    let rig = rig(cx);
    show_rig(cx, rig)
}

fn show_rig(cx: &mut TestAppContext, rig: Rig) -> Shown {
    cx.update(gpui_kit::init);
    cx.update(theme::install);
    let (handle, shell) = cx.update(|cx| {
        let window = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(940.0), px(600.0)),
                })),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Shell::new(window, cx)),
        );
        window.expect("open test window")
    });
    let settings = rig.settings.clone();
    cx.update_window(handle, |_, window, cx| {
        settings.update(cx, |settings, cx| settings.attach_search(window, cx))
    })
    .unwrap();
    shell.update(cx, |shell, cx| {
        shell.attach_settings(rig.settings.clone(), cx);
        shell.select(View::Settings, cx);
    });
    let shown = Shown { rig, handle, shell };
    frame(cx, &shown);
    shown
}

fn frame(cx: &mut TestAppContext, shown: &Shown) {
    cx.run_until_parked();
    cx.update_window(shown.handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn has(cx: &mut TestAppContext, shown: &Shown, id: impl Into<SharedString>) -> bool {
    let id = id.into();
    cx.update_window(shown.handle, |_, window, _| window.try_find(id).is_some())
        .unwrap()
}

fn label(cx: &mut TestAppContext, shown: &Shown, id: &'static str) -> Option<String> {
    cx.update_window(shown.handle, |_, window, _| {
        window
            .try_find(id)
            .and_then(|found| found.label().map(str::to_owned))
    })
    .unwrap()
}

/// The reading left of the slider `key`, and the value the slider gives the accessibility tree.
/// A row that disagrees with itself reads as `None`.
fn reading(cx: &mut TestAppContext, shown: &Shown, key: &str) -> Option<String> {
    cx.update_window(shown.handle, |_, window, _| {
        let id = format!("settings.{key}");
        let shown = window
            .try_find(format!("{id}.value"))
            .and_then(|found| found.label().map(str::to_owned));
        let value = window
            .try_find(id)
            .and_then(|found| found.value().map(str::to_owned));
        shown.filter(|shown| value.as_ref() == Some(shown))
    })
    .unwrap()
}

fn search(cx: &mut TestAppContext, shown: &Shown, query: &str) {
    let settings = shown.rig.settings.clone();
    cx.update_window(shown.handle, |_, window, cx| {
        settings.update(cx, |settings, cx| settings.search_for(query, window, cx))
    })
    .unwrap();
    frame(cx, shown);
}

fn typed(cx: &mut TestAppContext, shown: &Shown, text: &str) {
    cx.update_window(shown.handle, |_, window, cx| window.input(text, cx))
        .unwrap();
    frame(cx, shown);
}

fn press(cx: &mut TestAppContext, shown: &Shown, key: &str) {
    cx.update_window(shown.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    frame(cx, shown);
}

/// Cmd+F on macOS, Ctrl+F on Linux.
fn find_key() -> &'static str {
    if hushpen_core::os::Os::current() == hushpen_core::os::Os::Mac {
        "cmd-f"
    } else {
        "ctrl-f"
    }
}

fn input(cx: &TestAppContext, shown: &Shown) -> Entity<InputState> {
    read(cx, &shown.rig, |me| me.search.clone()).expect("the search field is attached")
}

fn search_focused(cx: &mut TestAppContext, shown: &Shown) -> bool {
    let input = input(cx, shown);
    cx.update_window(shown.handle, |_, window, cx| {
        input.read(cx).focus_handle(cx).is_focused(window)
    })
    .unwrap()
}

/// Scrolls to the control and clicks it.
fn click(cx: &mut TestAppContext, shown: &Shown, id: impl Into<SharedString>) {
    testkit::click_scrolled(cx, shown.handle, id);
}

fn page(cx: &TestAppContext, shown: &Shown) -> SettingsPage {
    read(cx, &shown.rig, |me| me.page)
}

fn active(cx: &TestAppContext, shown: &Shown) -> View {
    shown.shell.read_with(cx, |shell, _| shell.active())
}

fn go(cx: &mut TestAppContext, shown: &Shown, page: SettingsPage) {
    shown
        .shell
        .update(cx, |shell, cx| shell.open_settings(page, cx));
    frame(cx, shown);
}

#[gpui_kit::test]
fn the_list_on_general_opens_every_place_and_each_page_has_only_its_own_cards(
    cx: &mut TestAppContext,
) {
    let shown = shown(cx);
    assert_eq!(page(cx, &shown), SettingsPage::General, "General first");
    for place in Place::LISTS.into_iter().flatten() {
        go(cx, &shown, SettingsPage::General);
        click(cx, &shown, format!("settings.list.{}", place.key()));
        match place {
            Place::Page(at) => {
                assert_eq!((active(cx, &shown), page(cx, &shown)), (View::Settings, at));
                for section in Section::ALL {
                    if section.place() != place {
                        let card = format!("settings.{}.heading", section.key());
                        assert!(!has(cx, &shown, card), "{section:?} is not on {at:?}");
                    }
                }
            }
            Place::View(view) => assert_eq!(active(cx, &shown), view),
        }
    }

    go(cx, &shown, SettingsPage::Sound);
    assert!(has(cx, &shown, "settings.audio.mic"), "one microphone row");
    assert!(has(cx, &shown, "home.mic.picker") && has(cx, &shown, "home.mic.record"));
    go(cx, &shown, SettingsPage::Dictation);
    assert_eq!(
        label(cx, &shown, "settings.speech.heading").as_deref(),
        Some("Speech")
    );
    assert!(has(cx, &shown, "settings.audio.maxMinutes"));
    go(cx, &shown, SettingsPage::Calls);
    assert!(has(cx, &shown, "settings.storage.retention"));
    assert!(has(cx, &shown, "settings.storage.dataFolder"));
    go(cx, &shown, SettingsPage::App);
    assert!(has(cx, &shown, "settings.general.launchAtLogin"));
}

#[gpui_kit::test]
fn settings_opens_on_general_whatever_page_was_open_before(cx: &mut TestAppContext) {
    let rig = rig(cx);
    // A file of an older version holds the page that was open last.
    rig.storage
        .settings
        .set_internal("ui.lastSettingsPage", json!("cleanup"))
        .unwrap();
    let shown = show_rig(cx, rig);
    assert_eq!(page(cx, &shown), SettingsPage::General);

    go(cx, &shown, SettingsPage::Cleanup);
    click(cx, &shown, "sidebar.home");
    assert_eq!(active(cx, &shown), View::Home);
    click(cx, &shown, "sidebar.settings");
    assert_eq!(
        (active(cx, &shown), page(cx, &shown)),
        (View::Settings, SettingsPage::General)
    );
    assert!(!has(cx, &shown, "settings.back"), "General is the first");
    assert!(has(cx, &shown, "sidebar.home"), "the sidebar stays");

    go(cx, &shown, SettingsPage::Cleanup);
    click(cx, &shown, "settings.back");
    assert_eq!(page(cx, &shown), SettingsPage::General);
}

/// Each row of the search table: a search for its name finds it, and the hit opens the place
/// the row lives on.
#[gpui_kit::test]
fn every_setting_is_found_by_its_name_and_its_hit_opens_its_page(cx: &mut TestAppContext) {
    let shown = shown(cx);
    for meta in ROWS.iter().filter(|meta| meta.here()) {
        go(cx, &shown, SettingsPage::App);
        search(cx, &shown, meta.label);
        assert!(
            search::visible(meta.label).contains(&meta.id),
            "{}",
            meta.key
        );
        click(cx, &shown, format!("settings.hit.{}", meta.key));
        match meta.id.place() {
            Place::Page(at) => assert_eq!(
                (active(cx, &shown), page(cx, &shown)),
                (View::Settings, at),
                "{}",
                meta.key
            ),
            Place::View(view) => assert_eq!(active(cx, &shown), view, "{}", meta.key),
        }
        assert_eq!(read(cx, &shown.rig, |me| me.query.clone()), "");
    }
}

#[gpui_kit::test]
fn enter_in_the_search_opens_the_page_of_the_first_hit_and_shows_its_row(cx: &mut TestAppContext) {
    let shown = shown(cx);
    press(cx, &shown, find_key());
    typed(cx, &shown, "data folder");
    assert!(has(cx, &shown, "settings.hit.storage.dataFolder"));
    press(cx, &shown, "enter");
    frame(cx, &shown);
    assert_eq!(page(cx, &shown), SettingsPage::Calls);
    assert_eq!(read(cx, &shown.rig, |me| me.query.clone()), "");
    let (row, pane) = cx
        .update_window(shown.handle, |_, window, _| {
            (
                window.find("settings.storage.dataFolder").bounds(),
                window.find("content.scroll").bounds(),
            )
        })
        .unwrap();
    assert!(
        row.top() >= pane.top() && row.bottom() <= pane.bottom(),
        "the row is in view: {row:?} in {pane:?}"
    );
}

#[gpui_kit::test]
fn the_search_field_sits_at_the_right_of_the_toolbar_on_a_page_and_over_the_list_on_general(
    cx: &mut TestAppContext,
) {
    let shown = shown(cx);
    let bounds = |cx: &mut TestAppContext| {
        cx.update_window(shown.handle, |_, window, _| {
            (
                window.find("settings.search").bounds(),
                window.find("toolbar.drag").bounds(),
                f32::from(crate::window_chrome::page_margin(window)),
            )
        })
        .unwrap()
    };
    let (field, toolbar, _) = bounds(cx);
    assert!(field.top() > toolbar.bottom(), "in the page on General");

    go(cx, &shown, SettingsPage::Sound);
    let (field, toolbar, margin) = bounds(cx);
    assert!(f32::from(field.size.width) >= 300.0, "{field:?}");
    let right_gap = f32::from(toolbar.right() - field.right());
    assert!(
        (right_gap - margin).abs() < 0.5,
        "the field ends at the page margin: {right_gap}"
    );
    let center = f32::from(field.center().y);
    assert!(
        (center - theme::size::CHROME_CENTER).abs() < 0.5,
        "on the chrome line: {center}"
    );
}

#[gpui_kit::test]
fn typing_lists_the_matching_rows_with_the_page_of_each(cx: &mut TestAppContext) {
    let shown = shown(cx);
    search(cx, &shown, "input");
    assert_eq!(
        label(cx, &shown, "settings.hit.audio.mic").as_deref(),
        Some("Microphone, Microphone & sounds")
    );
    assert!(has(cx, &shown, "settings.hit.audio.inputGain"));
    assert!(!has(cx, &shown, "settings.hit.audio.sounds"));
    assert!(
        !has(cx, &shown, "settings.list.sound"),
        "the hits take the place of the list"
    );
    assert!(
        has(cx, &shown, "settings.path"),
        "the rest of General stays"
    );
    let state = cx.read(|app| shown.rig.settings.read(app).hook_state_json(app));
    assert_eq!(state["query"], "input");
    assert_eq!(state["rows"], json!(["audio.mic", "audio.inputGain"]));

    go(cx, &shown, SettingsPage::Sound);
    search(cx, &shown, "autostart");
    assert!(has(cx, &shown, "settings.hit.general.launchAtLogin"));
    assert!(!has(cx, &shown, "settings.audio.mic"), "not the page");

    // An empty search shows the open page again.
    search(cx, &shown, "");
    assert!(has(cx, &shown, "settings.audio.mic"));
    assert!(!has(cx, &shown, "settings.hits"));
}

#[gpui_kit::test]
fn the_output_mute_switch_and_idle_pickers_write_the_selected_values(cx: &mut TestAppContext) {
    let ai = super::tests::ai_rig(cx);
    let shown = show_rig(cx, ai.rig);
    let models = shown
        .rig
        .settings
        .read_with(cx, |me, _| me.ai.as_ref().unwrap().models.clone());
    shown
        .shell
        .update(cx, |shell, cx| shell.attach_models(models, cx));
    go(cx, &shown, SettingsPage::Sound);
    click(cx, &shown, "settings.audio.muteWhileDictating");
    assert_eq!(value(&shown.rig, "audio.muteWhileDictating"), json!(false));

    search(cx, &shown, "when idle");
    click(cx, &shown, "settings.hit.engine.idlePolicy");
    assert_eq!(active(cx, &shown), View::Models);
    assert!(has(cx, &shown, "settings.cleanup.aiModel"));
    let page_out = hushpen_core::os::Os::current()
        .capabilities(false, false)
        .page_out;
    // Keep in memory is the Load before you speak switch (D-59): on writes `keep` and dims both
    // pickers; off goes back to the default rule of the system.
    click(cx, &shown, "settings.engine.loadBeforeSpeak");
    let flipped = value(&shown.rig, "engine.idlePolicy");
    click(cx, &shown, "settings.engine.loadBeforeSpeak");
    let last = value(&shown.rig, "engine.idlePolicy");
    let mut written = [flipped, last.clone()];
    written.sort_by_key(|value| value != &json!("keep"));
    assert_eq!(written, [json!("keep"), json!("unload")]);
    assert_eq!(value(&shown.rig, "engine.idleMinutes"), json!(15));
    if last == json!("keep") {
        click(cx, &shown, "settings.engine.loadBeforeSpeak");
    }
    let choices: &[&str] = if page_out {
        &["pageout", "unload"]
    } else {
        // Unload is the only rule there, so it is plain text and opens no menu.
        assert_eq!(
            label(cx, &shown, "settings.engine.idlePolicy").as_deref(),
            Some("Unload")
        );
        &[]
    };
    for policy in choices {
        click(cx, &shown, "settings.engine.idlePolicy");
        for choice in choices {
            let option = format!("settings.engine.idlePolicy.option.{choice}");
            assert!(has(cx, &shown, option), "{choice}");
        }
        pick(
            cx,
            &shown,
            format!("settings.engine.idlePolicy.option.{policy}"),
        );
        assert_eq!(value(&shown.rig, "engine.idlePolicy"), json!(policy));
        assert!(has(cx, &shown, "settings.engine.idleMinutes"));
    }
    click(cx, &shown, "settings.engine.idleMinutes");
    pick(cx, &shown, "settings.engine.idleMinutes.option.30");
    assert_eq!(value(&shown.rig, "engine.idleMinutes"), json!(30));
}

/// The row says size and language. What a model can do is in the menu, where one compares them.
#[gpui_kit::test]
fn the_ai_model_menu_says_what_each_model_can_do(cx: &mut TestAppContext) {
    let ai = super::tests::ai_rig(cx);
    let shown = show_rig(cx, ai.rig);
    go(cx, &shown, SettingsPage::Cleanup);
    let row = label(cx, &shown, "settings.cleanup.aiModel.row.detail").unwrap();
    assert!(row.ends_with(" MB · English only"), "{row}");
    click(cx, &shown, "settings.cleanup.aiModel");
    for (id, name, line) in [
        (
            "settings.cleanup.aiModel.option.s1-mini",
            "S1-mini, ",
            "You pick the tone and the format",
        ),
        (
            "settings.cleanup.aiModel.option.qwen3.5-2b",
            "Qwen3.5 2B, ",
            "edits by voice",
        ),
    ] {
        let option = label(cx, &shown, id).unwrap_or_else(|| panic!("no option {id}"));
        assert!(option.starts_with(name), "{option}");
        assert!(option.contains("B. "), "the size: {option}");
        assert!(option.ends_with(line), "{option}");
    }
}

/// The menus and buttons under each other in one card stand on one line at both ends.
#[gpui_kit::test]
fn the_controls_of_a_card_have_one_width(cx: &mut TestAppContext) {
    let ai = super::tests::ai_rig(cx);
    let shown = show_rig(cx, ai.rig);
    go(cx, &shown, SettingsPage::Cleanup);
    let edges = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(shown.handle, |_, window, _| {
            let bounds = window.find(id).bounds();
            (bounds.left(), bounds.right())
        })
        .unwrap()
    };
    let model = edges(cx, "settings.cleanup.aiModel");
    let place = edges(cx, "settings.cleanup.where");
    assert_eq!(model, place);
}

/// Clicks an option of an open menu, which a scroll would close.
fn pick(cx: &mut TestAppContext, shown: &Shown, id: impl Into<SharedString>) {
    let id = id.into();
    cx.update_window(shown.handle, |_, window, cx| window.click(id, cx))
        .unwrap();
    frame(cx, shown);
}

#[gpui_kit::test]
fn a_query_with_no_match_says_so_and_an_empty_one_brings_the_page_back(cx: &mut TestAppContext) {
    let shown = shown(cx);
    for at in [SettingsPage::General, SettingsPage::App] {
        go(cx, &shown, at);
        press(cx, &shown, find_key());
        typed(cx, &shown, "zebra");
        assert!(has(cx, &shown, "settings.search.empty"), "{at:?}");
        press(cx, &shown, "enter");
        assert_eq!(page(cx, &shown), at, "Enter has nowhere to go");
        press(cx, &shown, "escape");
        assert_eq!(read(cx, &shown.rig, |me| me.query.clone()), "");
        assert_eq!(
            input(cx, &shown).read_with(cx, |input, _| input.value().to_string()),
            ""
        );
        assert!(!has(cx, &shown, "settings.search.empty"));
    }
    assert!(has(cx, &shown, "settings.general.launchAtLogin"));
}

#[gpui_kit::test]
fn secondary_f_focuses_the_search_and_esc_clears_leaves_it_and_goes_back(cx: &mut TestAppContext) {
    let shown = shown(cx);
    go(cx, &shown, SettingsPage::Sound);
    assert!(!search_focused(cx, &shown));
    press(cx, &shown, find_key());
    assert!(
        search_focused(cx, &shown),
        "Cmd+F or Ctrl+F puts the caret in the field"
    );

    typed(cx, &shown, "sounds");
    assert_eq!(read(cx, &shown.rig, |me| me.query.clone()), "sounds");

    press(cx, &shown, "escape");
    assert_eq!(
        read(cx, &shown.rig, |me| me.query.clone()),
        "",
        "the first Esc clears"
    );
    assert!(search_focused(cx, &shown), "and keeps the caret");
    press(cx, &shown, "escape");
    assert!(!search_focused(cx, &shown), "the next Esc leaves the field");
    assert_eq!(page(cx, &shown), SettingsPage::Sound);
    press(cx, &shown, "escape");
    assert_eq!(
        page(cx, &shown),
        SettingsPage::General,
        "and the one after it goes back"
    );
}

#[gpui_kit::test]
fn on_general_secondary_f_scrolls_to_the_field_over_the_list(cx: &mut TestAppContext) {
    let shown = shown(cx);
    press(cx, &shown, find_key());
    frame(cx, &shown);
    assert!(search_focused(cx, &shown));
    let (field, pane) = cx
        .update_window(shown.handle, |_, window, _| {
            (
                window.find("settings.search").bounds(),
                window.find("content.scroll").bounds(),
            )
        })
        .unwrap();
    assert!(
        field.top() >= pane.top() && field.bottom() <= pane.bottom(),
        "{field:?} in {pane:?}"
    );
}

#[gpui_kit::test]
fn a_search_typed_on_about_or_devices_shows_the_hits(cx: &mut TestAppContext) {
    let shown = shown(cx);
    for view in [View::About, View::Devices] {
        shown.shell.update(cx, |shell, cx| shell.select(view, cx));
        frame(cx, &shown);
        press(cx, &shown, find_key());
        assert!(search_focused(cx, &shown), "{view:?} has the field");
        typed(cx, &shown, "beep");
        assert!(search_focused(cx, &shown), "the caret stays in the field");
        assert!(has(cx, &shown, "settings.hit.audio.sounds"), "{view:?}");
        press(cx, &shown, "enter");
        assert_eq!(
            (active(cx, &shown), page(cx, &shown)),
            (View::Settings, SettingsPage::Sound)
        );
        shown
            .shell
            .update(cx, |shell, cx| shell.select(View::About, cx));
        frame(cx, &shown);
        assert_eq!(active(cx, &shown), View::About, "it still opens after that");
    }
}

#[gpui_kit::test]
fn secondary_f_still_works_after_a_search_hides_the_focused_row(cx: &mut TestAppContext) {
    let shown = shown(cx);
    go(cx, &shown, SettingsPage::App);
    let login = read(cx, &shown.rig, |me| me.control_focus[slots::LOGIN].clone());
    cx.update_window(shown.handle, |_, window, cx| window.focus(&login, cx))
        .unwrap();
    frame(cx, &shown);
    search(cx, &shown, "audio");
    assert!(!has(cx, &shown, "settings.general.launchAtLogin"));
    press(cx, &shown, find_key());
    assert!(
        search_focused(cx, &shown),
        "the keys still reach the shell once the focused row is gone"
    );
}

#[gpui_kit::test]
fn a_new_query_puts_a_page_back_at_the_top(cx: &mut TestAppContext) {
    let shown = shown(cx);
    go(cx, &shown, SettingsPage::Cleanup);
    cx.update_window(shown.handle, |_, window, cx| {
        window.scroll(
            "content.scroll",
            ScrollDelta::Pixels(point(px(0.0), px(-400.0))),
            cx,
        )
    })
    .unwrap();
    frame(cx, &shown);
    let offset = |cx: &TestAppContext| {
        read(cx, &shown.rig, |me| {
            me.scroll.as_ref().map(|scroll| scroll.offset().y)
        })
    };
    assert!(offset(cx).is_some_and(|y| y < px(0.0)), "the page scrolled");
    search(cx, &shown, "updates");
    assert_eq!(offset(cx), Some(px(0.0)));
}

#[gpui_kit::test]
fn the_volume_slider_follows_a_press_and_the_arrow_keys(cx: &mut TestAppContext) {
    let shown = shown(cx);
    go(cx, &shown, SettingsPage::Sound);
    assert_eq!(
        reading(cx, &shown, "audio.cueVolume").as_deref(),
        Some("5%"),
        "the default"
    );
    click(cx, &shown, "settings.audio.cueVolume");
    assert_eq!(
        value(&shown.rig, "audio.cueVolume"),
        json!(0.5),
        "a press in the middle"
    );
    assert_eq!(
        reading(cx, &shown, "audio.cueVolume").as_deref(),
        Some("50%")
    );
    press(cx, &shown, "right");
    assert_eq!(value(&shown.rig, "audio.cueVolume"), json!(0.55));
    assert_eq!(
        reading(cx, &shown, "audio.cueVolume").as_deref(),
        Some("55%")
    );
    press(cx, &shown, "home");
    assert_eq!(value(&shown.rig, "audio.cueVolume"), json!(0.0));
    assert_eq!(
        reading(cx, &shown, "audio.cueVolume").as_deref(),
        Some("0%")
    );
}

/// The slider is on General and on its own page, and both move the same setting.
#[gpui_kit::test]
fn the_boost_slider_runs_from_100_to_200_percent(cx: &mut TestAppContext) {
    let shown = shown(cx);
    for at in [SettingsPage::General, SettingsPage::Sound] {
        go(cx, &shown, at);
        click(cx, &shown, "settings.audio.inputGain");
        assert_eq!(
            value(&shown.rig, "audio.inputGain"),
            json!(1.5),
            "a press in the middle"
        );
        for (key, gain, says) in [
            ("right", 1.55, "155%"),
            ("end", 2.0, "200%"),
            ("home", 1.0, "100%"),
        ] {
            press(cx, &shown, key);
            assert_eq!(value(&shown.rig, "audio.inputGain"), json!(gain));
            assert_eq!(
                reading(cx, &shown, "audio.inputGain").as_deref(),
                Some(says)
            );
        }
    }
}

/// The small screen: a click on an edge moves the bar, the keys too, and it stays when the bar is
/// off.
#[gpui_kit::test]
fn the_small_screen_moves_the_bar_by_click_and_by_key(cx: &mut TestAppContext) {
    let shown = shown(cx);
    go(cx, &shown, SettingsPage::Dictation);
    click(cx, &shown, "settings.flowbar.position.top");
    assert_eq!(value(&shown.rig, "overlay.position"), json!("top"));
    press(cx, &shown, "tab");
    press(cx, &shown, "space");
    assert_eq!(value(&shown.rig, "overlay.position"), json!("bottom"));
    press(cx, &shown, "shift-tab");
    press(cx, &shown, "enter");
    assert_eq!(value(&shown.rig, "overlay.position"), json!("top"));

    click(cx, &shown, "settings.flowbar.enabled");
    assert_eq!(value(&shown.rig, "overlay.enabled"), json!(false));
    assert!(!has(cx, &shown, "settings.flowbar.idle"));
    click(cx, &shown, "settings.flowbar.position.bottom");
    assert_eq!(value(&shown.rig, "overlay.position"), json!("bottom"));
    assert_eq!(
        value(&shown.rig, "overlay.enabled"),
        json!(false),
        "a place for later"
    );
}

#[gpui_kit::test]
fn an_off_shortcut_keeps_its_description_and_the_help_says_how_to_change_it(
    cx: &mut TestAppContext,
) {
    let shown = shown(cx);
    let storage = std::rc::Rc::clone(&shown.rig.storage);
    let shortcuts = cx.new(|cx| Shortcuts::new(storage, Platform::Linux, cx));
    shown.shell.update(cx, |shell, cx| {
        shell.attach_shortcuts(shortcuts.clone(), cx);
        shell.open_settings(SettingsPage::Shortcuts, cx);
    });
    let detail = |cx: &mut TestAppContext| {
        frame(cx, &shown);
        assert!(has(cx, &shown, "settings.dictate.help"));
        (
            label(cx, &shown, "settings.shortcut.row.handsFree.detail").unwrap(),
            label(cx, &shown, "settings.dictate.help").unwrap(),
        )
    };
    let (described, help) = detail(cx);
    assert!(help.starts_with("Click a shortcut"), "{help}");
    shortcuts
        .update(cx, |me, cx| me.set_on(Slot::HandsFree, false, cx))
        .unwrap();
    let (still, help) = detail(cx);
    assert_eq!(still, described);
    assert!(help.starts_with("Turn a shortcut on"), "{help}");
}

#[gpui_kit::test]
fn the_length_picker_offers_the_range_of_the_store(cx: &mut TestAppContext) {
    let shown = shown(cx);
    go(cx, &shown, SettingsPage::Dictation);
    click(cx, &shown, "settings.audio.maxMinutes");
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.2"));
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.60"));
    pick(cx, &shown, "settings.audio.maxMinutes.option.30");
    assert_eq!(value(&shown.rig, "dictation.maxMinutes"), json!(30));
    assert_eq!(
        label(cx, &shown, "settings.audio.maxMinutes").as_deref(),
        Some("Maximum length: 30 minutes")
    );
}

#[gpui_kit::test]
fn the_length_picker_reopens_on_never_and_can_switch_to_four_hours(cx: &mut TestAppContext) {
    let rig = rig(cx);
    rig.settings.update(cx, |me, cx| me.set_max_minutes(0, cx));
    let shown = show_rig(cx, rig);
    go(cx, &shown, SettingsPage::Dictation);
    assert_eq!(
        label(cx, &shown, "settings.audio.maxMinutes").as_deref(),
        Some("Maximum length: Never")
    );
    click(cx, &shown, "settings.audio.maxMinutes");
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.120"));
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.180"));
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.0"));
    pick(cx, &shown, "settings.audio.maxMinutes.option.240");
    assert_eq!(value(&shown.rig, "dictation.maxMinutes"), json!(240));
    assert_eq!(
        label(cx, &shown, "settings.audio.maxMinutes").as_deref(),
        Some("Maximum length: 4 hours")
    );
}

#[gpui_kit::test]
fn esc_closes_a_picker_and_its_button_keeps_the_focus(cx: &mut TestAppContext) {
    let shown = shown(cx);
    go(cx, &shown, SettingsPage::Dictation);
    click(cx, &shown, "settings.audio.maxMinutes");
    assert!(has(cx, &shown, "settings.audio.maxMinutes.list"));
    press(cx, &shown, "escape");
    assert!(!has(cx, &shown, "settings.audio.maxMinutes.list"));
    let focused = cx
        .update_window(shown.handle, |_, window, _| {
            window.find("settings.audio.maxMinutes").focused()
        })
        .unwrap();
    assert_eq!(focused, Some(true));
    assert_eq!(
        page(cx, &shown),
        SettingsPage::Dictation,
        "the Esc that closes the menu does not go back"
    );
}
