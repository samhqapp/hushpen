//! The transcript search under the Recent list of Home. It is the search of History.

use super::*;
use crate::motion;
use gpui_kit::Focusable as _;

fn open_home(cx: &mut TestAppContext) -> Fixture {
    let view = open(cx);
    for index in 0..8 {
        seed(
            &view,
            &format!("R{index}"),
            1_000 + index,
            &format!("note {index}"),
        );
    }
    seed(&view, "OLD", 500, "the lighthouse keeper");
    let controller = view.rig.controller.clone();
    controller.update(cx, |controller, cx| controller.history_changed(cx));
    view.shell
        .update(cx, |shell, cx| shell.select(View::Home, cx));
    frame(cx, &view);
    view
}

fn label(cx: &mut TestAppContext, view: &Fixture, id: &'static str) -> String {
    cx.update_window(view.handle, |_, window, _| {
        window.find(id).label().unwrap_or_default().to_owned()
    })
    .unwrap()
}

fn top(cx: &mut TestAppContext, view: &Fixture, id: &'static str) -> f32 {
    cx.update_window(view.handle, |_, window, _| {
        f32::from(window.find(id).bounds().origin.y)
    })
    .unwrap()
}

fn rows(cx: &mut TestAppContext, view: &Fixture) -> usize {
    (0..20)
        .take_while(|index| present(cx, view, &format!("home.row.{index}")))
        .count()
}

fn press(cx: &mut TestAppContext, view: &Fixture, key: &'static str) {
    cx.update_window(view.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    frame(cx, view);
}

fn search_focused(cx: &mut TestAppContext, view: &Fixture) -> bool {
    let input = view
        .history
        .read_with(cx, |history, _| history.search_input().clone());
    cx.update_window(view.handle, |_, window, cx| {
        input.read(cx).focus_handle(cx).is_focused(window)
    })
    .unwrap()
}

fn find_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    }
}

#[gpui_kit::test]
fn the_search_sits_under_the_recent_rows_and_finds_older_ones(cx: &mut TestAppContext) {
    let view = open_home(cx);
    assert_eq!(rows(cx, &view), 5);
    assert_eq!(label(cx, &view, "home.recent.heading"), "Recent");
    assert!(present(cx, &view, "home.words"), "the number tiles stay");
    assert!(present(cx, &view, "home.map"), "the day map stays");
    assert!(top(cx, &view, "home.search") > top(cx, &view, "home.row.4"));

    press(cx, &view, find_key());
    frame(cx, &view);
    assert!(search_focused(cx, &view), "Cmd+F or Ctrl+F opens it");
    let field = top(cx, &view, "home.search");
    assert!(field < space::WINDOW_HEIGHT, "and brings it on the screen");

    type_text(cx, &view, "light");
    frame(cx, &view);
    assert_eq!(rows(cx, &view), 1, "a row that is not among the newest");
    assert_eq!(label(cx, &view, "home.recent.heading"), "Results");
    assert_eq!(
        top(cx, &view, "home.search"),
        field,
        "the field stays where the person types"
    );

    type_text(cx, &view, "zzz");
    frame(cx, &view);
    assert_eq!(rows(cx, &view), 0);
    assert_eq!(
        label(cx, &view, "home.recent.empty"),
        "No transcripts match \u{201c}lightzzz\u{201d}."
    );
    assert_eq!(top(cx, &view, "home.search"), field);

    press(cx, &view, "escape");
    assert_eq!(rows(cx, &view), 5, "the first Esc clears");
    assert!(search_focused(cx, &view), "and keeps the caret");
    assert_eq!(top(cx, &view, "home.search"), field);
    press(cx, &view, "escape");
    assert!(!search_focused(cx, &view), "the next Esc leaves the field");
}

#[gpui_kit::test]
fn show_more_opens_history_on_the_same_search(cx: &mut TestAppContext) {
    let view = open_home(cx);
    press(cx, &view, find_key());
    type_text(cx, &view, "note");
    assert_eq!(rows(cx, &view), 5, "the newest five of eight");

    view.shell
        .update(cx, |shell, cx| shell.select(View::History, cx));
    frame(cx, &view);
    assert_eq!(state(cx, &view)["query"], "note");
    assert_eq!(names(cx, &view).len(), 8);
}

#[gpui_kit::test]
fn a_result_opens_its_transcript(cx: &mut TestAppContext) {
    let view = open_home(cx);
    press(cx, &view, find_key());
    type_text(cx, &view, "light");
    frame(cx, &view);
    click(cx, &view, "home.row.0");
    let open = view
        .history
        .read_with(cx, |history, _| history.detail().map(|row| row.id.clone()));
    assert_eq!(open.as_deref(), Some("OLD"));
    assert_eq!(
        view.shell.read_with(cx, |shell, _| shell.active()),
        View::History
    );
}

/// Motion plays when a search starts, moves nothing, and is over in under 100 ms.
#[gpui_kit::test]
fn the_field_does_not_move_while_the_results_fade_in(cx: &mut TestAppContext) {
    let view = open_home(cx);
    press(cx, &view, find_key());
    frame(cx, &view);
    let field = top(cx, &view, "home.search");
    // Home itself has arrived by now, so only the search plays.
    cx.executor().advance_clock(motion::BASE);
    cx.update(|cx| cx.set_global(motion::tests::Play));
    type_text(cx, &view, "light");
    let row = top(cx, &view, "home.row.0");
    assert_eq!(top(cx, &view, "home.search"), field);
    cx.executor().advance_clock(motion::FAST);
    frame(cx, &view);
    assert_eq!(top(cx, &view, "home.row.0"), row);
    assert_eq!(top(cx, &view, "home.search"), field);
}
