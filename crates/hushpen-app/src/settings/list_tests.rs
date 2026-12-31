//! The Settings list in a window: the headings, the search field in the toolbar, the empty
//! result, Esc, Cmd+F or Ctrl+F, and the slider.

use super::Section;
use super::tests::{Rig, read, rig, value};
use super::{SettingsPage, slots};
use crate::shell::Shell;
use crate::shortcuts::Shortcuts;
use crate::theme;
use crate::views::View;
use gpui_kit::component::input::InputState;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Focusable as _, Point, ScrollDelta,
    TestAppContext, WindowBounds, WindowOptions, point, px, size,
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

fn has(cx: &mut TestAppContext, shown: &Shown, id: &'static str) -> bool {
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

fn leak(id: String) -> &'static str {
    Box::leak(id.into_boxed_str())
}

fn top(cx: &mut TestAppContext, shown: &Shown, id: &'static str) -> f32 {
    cx.update_window(shown.handle, |_, window, _| {
        f32::from(window.find(id).bounds().origin.y)
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, shown: &Shown, id: &'static str) {
    cx.update_window(shown.handle, |_, window, cx| window.click(id, cx))
        .unwrap();
    frame(cx, shown);
}

fn page(cx: &TestAppContext, shown: &Shown) -> SettingsPage {
    read(cx, &shown.rig, |me| me.page)
}

#[gpui_kit::test]
fn each_page_shows_only_its_own_sections_and_names_the_others(cx: &mut TestAppContext) {
    let shown = shown(cx);
    assert_eq!(page(cx, &shown), SettingsPage::General, "General first");
    for at in SettingsPage::ALL {
        click(cx, &shown, leak(format!("sidebar.settings.{}", at.key())));
        assert_eq!(page(cx, &shown), at);
        for section in Section::ALL {
            let group = leak(format!("settings.{}", section.key()));
            if section.page() != at {
                assert!(!has(cx, &shown, group), "{section:?} is not on {at:?}");
            }
        }
    }
    // A page's own section has no heading; the others on it do, in order.
    click(cx, &shown, "sidebar.settings.general");
    assert!(has(cx, &shown, "settings.general"));
    assert!(!has(cx, &shown, "settings.general.heading"));
    assert!(
        top(cx, &shown, "settings.flowbar.heading") < top(cx, &shown, "settings.updates.heading")
    );
    click(cx, &shown, "sidebar.settings.audio");
    assert!(
        has(cx, &shown, "settings.audio.mic"),
        "the one microphone row"
    );
    assert!(has(cx, &shown, "home.mic.picker") && has(cx, &shown, "home.mic.record"));
    click(cx, &shown, "sidebar.settings.dictation");
    assert_eq!(
        label(cx, &shown, "settings.recording.heading").as_deref(),
        Some("Recording")
    );
    assert!(has(cx, &shown, "settings.storage.retention"));
    assert!(!has(cx, &shown, "settings.audio.maxMinutes"));
    click(cx, &shown, "settings.advanced.rows.toggle");
    assert!(has(cx, &shown, "settings.audio.maxMinutes"));
    click(cx, &shown, "sidebar.settings.advanced");
    assert!(
        top(cx, &shown, "settings.engine.heading") < top(cx, &shown, "settings.storage.heading")
    );
    assert!(!has(cx, &shown, "settings.sections"), "no tab bar");
}

#[gpui_kit::test]
fn the_sidebar_swaps_to_the_pages_and_back_returns_the_main_list(cx: &mut TestAppContext) {
    let shown = shown(cx);
    let active = |cx: &mut TestAppContext| shown.shell.read_with(cx, |shell, _| shell.active());
    assert!(has(cx, &shown, "sidebar.back"));
    assert!(!has(cx, &shown, "sidebar.home"), "the main list is gone");
    click(cx, &shown, "sidebar.settings.cleanup");
    click(cx, &shown, "sidebar.back");
    assert_eq!(
        active(cx),
        View::Home,
        "Back lands on the view before Settings"
    );
    assert!(has(cx, &shown, "sidebar.home"));
    assert!(!has(cx, &shown, "sidebar.back"));

    // The page is remembered, in the store too, for the menu bar's Settings and Cmd+,.
    click(cx, &shown, "sidebar.settings");
    assert_eq!(page(cx, &shown), SettingsPage::Cleanup);
    assert_eq!(
        shown.rig.storage.settings.get(super::LAST_PAGE),
        Some(json!("cleanup"))
    );
    // The store refuses a key it does not know, so every page key must be one it takes.
    for at in SettingsPage::ALL {
        assert!(
            shown
                .rig
                .storage
                .settings
                .set_internal(super::LAST_PAGE, json!(at.key()))
                .is_ok(),
            "add {:?} to SETTINGS_PAGES in the store registry",
            at
        );
    }
}

#[gpui_kit::test]
fn enter_in_the_search_opens_the_page_of_the_first_hit_and_shows_its_row(cx: &mut TestAppContext) {
    let shown = shown(cx);
    press(cx, &shown, find_key());
    cx.update_window(shown.handle, |_, window, cx| {
        window.input("data folder", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert!(
        has(cx, &shown, "settings.storage.dataFolder"),
        "found on Advanced"
    );
    press(cx, &shown, "enter");
    frame(cx, &shown);
    assert_eq!(page(cx, &shown), SettingsPage::Advanced);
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

    // "Show in Dictation" beside a heading opens that page too.
    search(cx, &shown, "keep");
    click(cx, &shown, "settings.recording.open");
    assert_eq!(page(cx, &shown), SettingsPage::Dictation);
    assert!(has(cx, &shown, "settings.storage.retention"));
}

#[gpui_kit::test]
fn the_search_field_sits_at_the_right_of_the_toolbar_and_is_300_wide(cx: &mut TestAppContext) {
    let shown = shown(cx);
    let (field, toolbar, margin) = cx
        .update_window(shown.handle, |_, window, _| {
            (
                window.find("settings.search").bounds(),
                window.find("toolbar.drag").bounds(),
                f32::from(crate::window_chrome::page_margin(window)),
            )
        })
        .unwrap();
    assert!(f32::from(field.size.width) >= 300.0, "{field:?}");
    let right_gap =
        f32::from(toolbar.origin.x + toolbar.size.width - field.origin.x - field.size.width);
    assert!(
        (right_gap - margin).abs() < 0.5,
        "the field ends at the page margin: {right_gap}"
    );
    let center = f32::from(field.origin.y) + f32::from(field.size.height) / 2.0;
    assert!(
        (center - theme::size::CHROME_CENTER).abs() < 0.5,
        "on the chrome line: {center}"
    );
}

#[gpui_kit::test]
fn typing_filters_to_the_matching_rows_under_their_headings(cx: &mut TestAppContext) {
    let shown = shown(cx);
    search(cx, &shown, "input");
    assert!(has(cx, &shown, "settings.audio.mic"));
    assert!(has(cx, &shown, "settings.audio.inputGain"));
    assert!(has(cx, &shown, "settings.audio.heading"));
    assert!(!has(cx, &shown, "settings.audio.sounds"));
    assert!(!has(cx, &shown, "settings.general.heading"));
    assert!(!has(cx, &shown, "settings.general.launchAtLogin"));
    let state = cx.read(|app| shown.rig.settings.read(app).hook_state_json(app));
    assert_eq!(state["query"], "input");
    assert_eq!(state["rows"], json!(["audio.mic", "audio.inputGain"]));
    assert_eq!(state["sections"], json!(["audio"]));

    search(cx, &shown, "autostart");
    assert!(has(cx, &shown, "settings.general.launchAtLogin"));
    assert!(!has(cx, &shown, "settings.audio.mic"));

    // An empty search shows the open page again.
    search(cx, &shown, "");
    assert!(!has(cx, &shown, "settings.audio.mic"));
    assert!(has(cx, &shown, "settings.general.launchAtLogin"));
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
    search(cx, &shown, "music");
    assert!(has(cx, &shown, "settings.audio.muteWhileDictating"));
    assert!(!has(cx, &shown, "settings.engine.idlePolicy"));
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.audio.muteWhileDictating", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert_eq!(value(&shown.rig, "audio.muteWhileDictating"), json!(false));

    search(cx, &shown, "memory");
    assert!(!has(cx, &shown, "settings.engine.idlePolicy"));
    click(cx, &shown, "settings.models.open");
    assert!(has(cx, &shown, "settings.cleanup.aiModel"));
    let page_out = hushpen_core::os::Os::current()
        .capabilities(false, false)
        .page_out;
    // Keep in memory is the Load before you speak switch (D-59): on writes `keep` and dims both
    // pickers; off goes back to the default rule of the system.
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.engine.loadBeforeSpeak", cx)
    })
    .unwrap();
    frame(cx, &shown);
    let flipped = value(&shown.rig, "engine.idlePolicy");
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.engine.loadBeforeSpeak", cx)
    })
    .unwrap();
    frame(cx, &shown);
    let last = value(&shown.rig, "engine.idlePolicy");
    let mut written = [flipped, last.clone()];
    written.sort_by_key(|value| value != &json!("keep"));
    assert_eq!(written, [json!("keep"), json!("unload")]);
    assert_eq!(value(&shown.rig, "engine.idleMinutes"), json!(15));
    if last == json!("keep") {
        cx.update_window(shown.handle, |_, window, cx| {
            window.click("settings.engine.loadBeforeSpeak", cx)
        })
        .unwrap();
        frame(cx, &shown);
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
        cx.update_window(shown.handle, |_, window, cx| {
            window.click("settings.engine.idlePolicy", cx)
        })
        .unwrap();
        frame(cx, &shown);
        for choice in choices {
            assert!(
                cx.update_window(shown.handle, |_, window, _| {
                    window
                        .try_find(format!("settings.engine.idlePolicy.option.{choice}"))
                        .is_some()
                })
                .unwrap()
            );
        }
        cx.update_window(shown.handle, |_, window, cx| {
            window.click(format!("settings.engine.idlePolicy.option.{policy}"), cx)
        })
        .unwrap();
        frame(cx, &shown);
        assert_eq!(value(&shown.rig, "engine.idlePolicy"), json!(policy));
        assert!(has(cx, &shown, "settings.engine.idleMinutes"));
    }
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.engine.idleMinutes", cx)
    })
    .unwrap();
    frame(cx, &shown);
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.engine.idleMinutes.option.30", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert_eq!(value(&shown.rig, "engine.idleMinutes"), json!(30));
}

#[gpui_kit::test]
fn a_query_with_no_match_says_so_and_clear_brings_the_list_back(cx: &mut TestAppContext) {
    let shown = shown(cx);
    search(cx, &shown, "zebra");
    assert_eq!(
        label(cx, &shown, "settings.search.empty").as_deref(),
        Some("No settings match \"zebra\"")
    );
    assert!(!has(cx, &shown, "settings.general.heading"));
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.search.clear", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert_eq!(read(cx, &shown.rig, |me| me.query.clone()), "");
    assert_eq!(
        input(cx, &shown).read_with(cx, |input, _| input.value().to_string()),
        ""
    );
    assert!(!has(cx, &shown, "settings.search.empty"));
    assert!(has(cx, &shown, "settings.general.launchAtLogin"));
}

#[gpui_kit::test]
fn secondary_f_focuses_the_search_and_esc_clears_then_leaves_it(cx: &mut TestAppContext) {
    let shown = shown(cx);
    assert!(!search_focused(cx, &shown));
    press(cx, &shown, find_key());
    assert!(
        search_focused(cx, &shown),
        "Cmd+F or Ctrl+F puts the caret in the field"
    );

    cx.update_window(shown.handle, |_, window, cx| window.input("sounds", cx))
        .unwrap();
    frame(cx, &shown);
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
}

#[gpui_kit::test]
fn a_search_typed_on_about_opens_the_hits_and_about_still_opens_after_it(cx: &mut TestAppContext) {
    let shown = shown(cx);
    let open_about = |cx: &mut TestAppContext| {
        cx.update_window(shown.handle, |_, window, cx| {
            window.click("sidebar.about", cx)
        })
        .unwrap();
        frame(cx, &shown);
        shown.shell.read_with(cx, |shell, _| shell.active())
    };
    assert_eq!(open_about(cx), View::About);
    press(cx, &shown, find_key());
    assert!(search_focused(cx, &shown), "the field stays on About");
    cx.update_window(shown.handle, |_, window, cx| window.input("sounds", cx))
        .unwrap();
    frame(cx, &shown);
    assert_eq!(
        shown.shell.read_with(cx, |shell, _| shell.active()),
        View::Settings
    );
    assert!(search_focused(cx, &shown), "the caret stays in the field");
    assert!(has(cx, &shown, "settings.audio.sounds"));
    assert_eq!(open_about(cx), View::About, "with the words still typed");
}

#[gpui_kit::test]
fn secondary_f_still_works_after_a_search_hides_the_focused_row(cx: &mut TestAppContext) {
    let shown = shown(cx);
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
fn a_new_query_puts_the_list_back_at_the_top(cx: &mut TestAppContext) {
    let shown = shown(cx);
    cx.update_window(shown.handle, |_, window, cx| {
        window.scroll(
            "content.scroll",
            ScrollDelta::Pixels(point(px(0.0), px(-400.0))),
            cx,
        )
    })
    .unwrap();
    frame(cx, &shown);
    let offset = || {
        read(cx, &shown.rig, |me| {
            me.scroll.as_ref().map(|scroll| scroll.offset().y)
        })
    };
    assert!(offset().is_some_and(|y| y < px(0.0)), "the list scrolled");
    search(cx, &shown, "updates");
    assert_eq!(
        read(cx, &shown.rig, |me| me
            .scroll
            .as_ref()
            .map(|s| s.offset().y)),
        Some(px(0.0))
    );
}

#[gpui_kit::test]
fn the_volume_slider_follows_a_press_and_the_arrow_keys(cx: &mut TestAppContext) {
    let shown = shown(cx);
    search(cx, &shown, "volume");
    assert_eq!(
        reading(cx, &shown, "audio.cueVolume").as_deref(),
        Some("5%"),
        "the default"
    );
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.audio.cueVolume", cx)
    })
    .unwrap();
    frame(cx, &shown);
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

#[gpui_kit::test]
fn the_boost_slider_runs_from_100_to_200_percent(cx: &mut TestAppContext) {
    let shown = shown(cx);
    search(cx, &shown, "boost");
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.audio.inputGain", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert_eq!(
        value(&shown.rig, "audio.inputGain"),
        json!(1.5),
        "a press in the middle"
    );
    assert_eq!(
        reading(cx, &shown, "audio.inputGain").as_deref(),
        Some("150%")
    );
    press(cx, &shown, "right");
    assert_eq!(value(&shown.rig, "audio.inputGain"), json!(1.55));
    assert_eq!(
        reading(cx, &shown, "audio.inputGain").as_deref(),
        Some("155%")
    );
    press(cx, &shown, "end");
    assert_eq!(value(&shown.rig, "audio.inputGain"), json!(2.0));
    assert_eq!(
        reading(cx, &shown, "audio.inputGain").as_deref(),
        Some("200%")
    );
    press(cx, &shown, "home");
    assert_eq!(value(&shown.rig, "audio.inputGain"), json!(1.0));
    assert_eq!(
        reading(cx, &shown, "audio.inputGain").as_deref(),
        Some("100%")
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
        assert!(has(cx, &shown, "settings.shortcuts.help"));
        label(cx, &shown, "settings.shortcut.row.pasteLast.detail").unwrap()
    };
    let help = |cx: &TestAppContext| shortcuts.read_with(cx, |me, _| me.off_help());
    let described = detail(cx);
    assert_eq!(help(cx), "");
    shortcuts
        .update(cx, |me, cx| me.set_on(Slot::PasteLast, false, cx))
        .unwrap();
    assert_eq!(detail(cx), described);
    assert!(help(cx).contains("Turn a shortcut on"));
}

#[gpui_kit::test]
fn the_length_picker_offers_the_range_of_the_store(cx: &mut TestAppContext) {
    let shown = shown(cx);
    search(cx, &shown, "maximum");
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.audio.maxMinutes", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.2"));
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.60"));
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.audio.maxMinutes.option.30", cx)
    })
    .unwrap();
    frame(cx, &shown);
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
    search(cx, &shown, "maximum");
    assert_eq!(
        label(cx, &shown, "settings.audio.maxMinutes").as_deref(),
        Some("Maximum length: Never")
    );
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.audio.maxMinutes", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.120"));
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.180"));
    assert!(has(cx, &shown, "settings.audio.maxMinutes.option.0"));
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.audio.maxMinutes.option.240", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert_eq!(value(&shown.rig, "dictation.maxMinutes"), json!(240));
    assert_eq!(
        label(cx, &shown, "settings.audio.maxMinutes").as_deref(),
        Some("Maximum length: 4 hours")
    );
}

#[gpui_kit::test]
fn esc_closes_a_picker_and_its_button_keeps_the_focus(cx: &mut TestAppContext) {
    let shown = shown(cx);
    search(cx, &shown, "maximum");
    cx.update_window(shown.handle, |_, window, cx| {
        window.click("settings.audio.maxMinutes", cx)
    })
    .unwrap();
    frame(cx, &shown);
    assert!(has(cx, &shown, "settings.audio.maxMinutes.list"));
    press(cx, &shown, "escape");
    assert!(!has(cx, &shown, "settings.audio.maxMinutes.list"));
    let focused = cx
        .update_window(shown.handle, |_, window, _| {
            window.find("settings.audio.maxMinutes").focused()
        })
        .unwrap();
    assert_eq!(focused, Some(true));
    assert!(
        !has(cx, &shown, "settings.audio.cueVolume"),
        "the Esc that closes the menu leaves the search as it was"
    );
}
