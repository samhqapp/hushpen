use super::*;
use crate::actions::*;
use crate::controller::testkit::*;
use crate::main_window::testkit::{install_fake, install_reentrant};
use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext, WindowOptions};
use hushpen_core::dictation::State;
use std::rc::Rc;

fn names(listening: bool) -> Vec<String> {
    menu_items(listening)
        .into_iter()
        .map(|item| match item {
            MenuItem::Action { name, .. } => name.to_string(),
            _ => panic!("the tray menu holds only actions"),
        })
        .collect()
}

#[test]
fn the_menu_has_six_entries_in_the_promised_order() {
    assert_eq!(
        names(false),
        [
            "Start dictation",
            "Paste last transcript",
            "Show Hushpen",
            "Settings",
            "About Hushpen",
            "Quit"
        ]
    );
}

#[test]
fn only_the_first_entry_changes_while_a_dictation_listens() {
    let idle = names(false);
    let listening = names(true);
    assert_eq!(listening[0], "Stop dictation");
    assert_eq!(idle[1..], listening[1..]);
}

#[test]
fn the_hook_model_reports_the_same_labels() {
    let model = menu_json(true, true);
    let labels: Vec<_> = model["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["label"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(labels, names(true));
    assert_eq!(model["created"], true);
    assert_eq!(menu_json(false, false)["created"], false);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_dark_panel_gets_the_white_glyph_and_a_light_panel_the_black_one() {
    assert_eq!(glyph_for(WindowAppearance::Dark, None), GLYPH_WHITE);
    assert_eq!(glyph_for(WindowAppearance::VibrantDark, None), GLYPH_WHITE);
    assert_eq!(glyph_for(WindowAppearance::Light, None), GLYPH_BLACK);
    assert_eq!(glyph_for(WindowAppearance::VibrantLight, None), GLYPH_BLACK);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_always_gets_the_menu_bar_glyph_that_the_system_tints() {
    for appearance in [WindowAppearance::Dark, WindowAppearance::Light] {
        assert_eq!(
            glyph_for(appearance, Some("lady")),
            menu_bar_glyph(Some("lady"))
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_menu_bar_shows_the_glyph_with_no_name_beside_it() {
    assert_eq!(panel_title(), None);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_linux_panel_item_is_named_hushpen() {
    assert_eq!(panel_title(), Some("Hushpen"));
}

/// Every `menubar.icon` value the store accepts has its own bundled glyph; a missing or unknown
/// value, such as one from a newer build, falls back to the soft default.
#[test]
fn every_menu_bar_icon_setting_has_its_glyph_and_unknown_values_get_soft() {
    use hushpen_store::settings::MENU_BAR_ICONS;
    let keys: Vec<&str> = MENU_BAR_GLYPHS.iter().map(|(key, _)| *key).collect();
    assert_eq!(keys, MENU_BAR_ICONS);
    for (key, glyph) in MENU_BAR_GLYPHS {
        assert_eq!(menu_bar_glyph(Some(key)), glyph, "{key}");
    }
    let soft = MENU_BAR_GLYPHS[0].1;
    assert_eq!(MENU_BAR_ICONS[0], "soft");
    assert_eq!(menu_bar_glyph(None), soft);
    assert_eq!(menu_bar_glyph(Some("quill")), soft);
}

#[test]
fn every_menu_bar_glyph_is_16_points_tall_at_2x() {
    for (key, glyph) in MENU_BAR_GLYPHS {
        let be = |at: usize| u32::from_be_bytes(glyph[at..at + 4].try_into().unwrap());
        assert_eq!(&glyph[12..16], b"IHDR", "{key}");
        assert_eq!(be(20), 32, "{key}");
        assert!((24..=32).contains(&be(16)), "{key}");
    }
}

#[gpui_kit::test]
fn every_glyph_becomes_an_icon(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for appearance in [WindowAppearance::Dark, WindowAppearance::Light] {
        let icon = cx.update(|cx| icon_for(appearance, None, cx));
        assert!(icon.is_some(), "{appearance:?}");
    }
}

/// The status item gets this image as it is; a macOS menu bar tints only a template image, and
/// draws a 1x image of this pixel size twice as big as the 16 points of a menu bar glyph.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn the_macos_icon_is_a_template_image_16_points_tall(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for (key, _) in MENU_BAR_GLYPHS {
        let icon = cx
            .update(|cx| icon_for(WindowAppearance::Dark, Some(key), cx))
            .expect("the glyph becomes an icon");
        let image = icon.to_ns_image().expect("the icon becomes an NSImage");
        assert!(image.isTemplate(), "{key}");
        assert_eq!(image.size().height, 16.0, "{key}");
    }
}

/// VoiceOver and other accessibility clients find the menu bar item by this name.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn the_macos_icon_is_named_hushpen_for_accessibility(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let icon = cx
        .update(|cx| icon_for(WindowAppearance::Dark, None, cx))
        .expect("the glyph becomes an icon");
    let image = icon.to_ns_image().expect("the icon becomes an NSImage");
    assert_eq!(
        image
            .accessibilityDescription()
            .map(|name| name.to_string()),
        Some("Hushpen".to_owned())
    );
}

struct Fixture {
    rig: Rig,
    shell: Entity<Shell>,
    window: AnyWindowHandle,
    calls: Rc<crate::main_window::testkit::Calls>,
    /// The actions hold the bar weakly, so the test keeps it alive.
    _flow_bar: Entity<FlowBar>,
}

fn fixture(cx: &mut TestAppContext, files: &[&str]) -> Fixture {
    cx.update(gpui_kit::init);
    let rig = rig(cx, files, "base");
    let (window, shell) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Shell::new(window, cx))
        })
        .expect("open test window")
    });
    let calls = cx.update(|cx| install_fake(cx, window, true));
    let flow_bar = cx.new(|_| {
        FlowBar::new(
            Rc::clone(&rig.storage),
            rig.controller.clone(),
            rig.mic.clone(),
        )
    });
    let surfaces = Surfaces {
        controller: rig.controller.clone(),
        flow_bar: flow_bar.clone(),
        shell: shell.clone(),
    };
    cx.update(|cx| register_actions(cx, &surfaces));
    Fixture {
        rig,
        shell,
        window,
        calls,
        _flow_bar: flow_bar,
    }
}

/// What a click on a tray entry does: the action goes through GPUI's own dispatch.
fn click(cx: &mut TestAppContext, action: &dyn Action) {
    cx.update(|cx| cx.dispatch_action(action));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_dictation_entry_starts_and_then_stops_a_dictation(cx: &mut TestAppContext) {
    let fixture = fixture(cx, &["base"]);
    say(&fixture.rig, outcome_text("hello there", "en"));

    fixture.rig.now.set(11_000);
    click(cx, &ToggleDictation);
    assert_eq!(machine_state(cx, &fixture.rig), State::Listening);
    assert!(cx.update(|cx| listening(&fixture.rig.controller, cx)));

    fixture.rig.now.set(14_000);
    click(cx, &ToggleDictation);
    settle(cx, &fixture.rig);
    assert_eq!(machine_state(cx, &fixture.rig), State::Done);
    assert!(!cx.update(|cx| listening(&fixture.rig.controller, cx)));
}

#[gpui_kit::test]
fn a_start_that_preflight_refuses_leaves_the_pipeline_idle(cx: &mut TestAppContext) {
    let fixture = fixture(cx, &[]);
    fixture.rig.now.set(11_000);
    click(cx, &ToggleDictation);
    assert_eq!(machine_state(cx, &fixture.rig), State::Idle);
    assert_eq!(
        menu_json(false, true)["items"][0]["label"],
        "Start dictation"
    );
}

#[gpui_kit::test]
fn the_paste_entry_sends_paste_last_into_the_pipeline(cx: &mut TestAppContext) {
    let fixture = fixture(cx, &["base"]);
    click(cx, &PasteLastTranscript);
    settle(cx, &fixture.rig);
    let code = fixture
        .rig
        .controller
        .read_with(cx, |c, _| c.notice().map(|notice| notice.code));
    assert_eq!(code, Some("INSERT_NO_TRANSCRIPT"));
}

#[gpui_kit::test]
fn a_click_by_hook_id_runs_the_entry_and_an_unknown_id_names_the_valid_ones(
    cx: &mut TestAppContext,
) {
    let fixture = fixture(cx, &["base"]);
    cx.update(|cx| super::click("paste-last", cx)).unwrap();
    cx.run_until_parked();
    settle(cx, &fixture.rig);
    let code = fixture
        .rig
        .controller
        .read_with(cx, |c, _| c.notice().map(|notice| notice.code));
    assert_eq!(code, Some("INSERT_NO_TRANSCRIPT"));

    cx.update(|cx| super::click("settings", cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(
        fixture.shell.read_with(cx, |shell, _| shell.active()),
        View::Settings
    );

    let error = cx.update(|cx| super::click("nope", cx)).unwrap_err();
    assert_eq!(
        error,
        "'nope' is not a tray entry; use one of: toggle-dictation, paste-last, show, settings, about, quit"
    );
}

#[gpui_kit::test]
fn the_settings_entry_opens_settings_and_shows_the_window(cx: &mut TestAppContext) {
    let fixture = fixture(cx, &["base"]);
    cx.update(crate::main_window::step_aside);
    click(cx, &ShowSettings);
    assert_eq!(
        fixture.shell.read_with(cx, |shell, _| shell.active()),
        View::Settings
    );
    assert_eq!(fixture.calls.shown.get(), 1);
    assert_eq!(cx.update(|cx| crate::main_window::away(cx)), None);
}

#[gpui_kit::test]
fn the_show_entry_brings_the_window_back_on_the_view_it_had(cx: &mut TestAppContext) {
    let fixture = fixture(cx, &["base"]);
    fixture
        .shell
        .update(cx, |shell, cx| shell.select(View::Models, cx));
    cx.update(crate::main_window::step_aside);
    click(cx, &ShowHushpen);
    assert_eq!(fixture.calls.shown.get(), 1);
    assert_eq!(
        fixture.shell.read_with(cx, |shell, _| shell.active()),
        View::Models
    );
    let _ = fixture.window;
}

#[gpui_kit::test]
fn the_show_and_settings_entries_make_their_native_calls_after_the_app_is_free(
    cx: &mut TestAppContext,
) {
    let fixture = fixture(cx, &["base"]);
    let native = cx.update(|cx| install_reentrant(cx, fixture.window, true, cx.to_async()));
    click(cx, &ShowHushpen);
    assert_eq!(native.calls.get(), 2, "the order front and the activation");
    click(cx, &ShowSettings);
    assert_eq!(native.calls.get(), 4);
}

#[gpui_kit::test]
fn the_hide_entry_hides_the_app_after_the_app_is_free(cx: &mut TestAppContext) {
    let fixture = fixture(cx, &["base"]);
    click(cx, &HideHushpen);
    assert_eq!(fixture.calls.app_hidden.get(), 1);
    let native = cx.update(|cx| install_reentrant(cx, fixture.window, true, cx.to_async()));
    click(cx, &HideHushpen);
    assert_eq!(native.calls.get(), 1);
}
