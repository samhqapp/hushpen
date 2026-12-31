use super::*;
use hushpen_store::suggestion::{self, Kind, Suggestion};

fn suggest(view: &Fixture, row: &str, heard: &str, write: &str, kind: Kind) -> Suggestion {
    suggestion::add(&view.rig.storage.database, row, heard, write, kind)
        .unwrap()
        .unwrap()
}

fn strip_ids(cx: &mut TestAppContext, view: &Fixture, row: &str) -> Vec<i64> {
    cx.update(|cx| {
        view.history
            .read(cx)
            .strips(row)
            .iter()
            .map(|strip| strip.suggestion.id)
            .collect()
    })
}

#[gpui_kit::test]
fn a_row_stacks_its_suggestions_under_it_and_add_never_and_hide_answer_them(
    cx: &mut TestAppContext,
) {
    let view = open(cx);
    seed(&view, "older", 1_000, "ask cloud about it");
    seed(&view, "newer", 2_000, "zorvonto sent the report");
    let made_up = suggest(&view, "newer", "zorvonto", "Zorvanta", Kind::Word);
    let real = suggest(&view, "newer", "cloud", "Claude", Kind::Real);
    let other = suggest(&view, "newer", "hushpin", "Hushpen", Kind::Word);
    reload(cx, &view);

    assert_eq!(row_count(cx, &view), 2);
    for id in [made_up.id, real.id, other.id] {
        assert!(present(cx, &view, &format!("history.suggestion.{id}")));
        assert!(present(cx, &view, &format!("history.suggestion.add.{id}")));
        assert!(present(
            cx,
            &view,
            &format!("history.suggestion.never.{id}")
        ));
        assert!(present(cx, &view, &format!("history.suggestion.hide.{id}")));
    }
    let height = cx.update(|cx| view.history.read(cx).rows_height(0..1));
    assert_eq!(
        height,
        super::super::HEADING_HEIGHT + ROW_HEIGHT + 3.0 * STRIP_HEIGHT,
        "the day, the row and its three strips"
    );

    click(cx, &view, &format!("history.suggestion.add.{}", made_up.id));
    let entries = hushpen_store::dictionary::list(&view.rig.storage.database).unwrap();
    let entry = entries
        .iter()
        .find(|entry| entry.phrase == "Zorvanta")
        .unwrap();
    assert_eq!(entry.heard_as.as_deref(), Some("zorvonto"));
    assert!(!entry.needs_context, "a made-up word is a plain fix rule");

    click(cx, &view, &format!("history.suggestion.never.{}", real.id));
    assert!(
        suggestion::add(
            &view.rig.storage.database,
            "older",
            "cloud",
            "Claude",
            Kind::Real
        )
        .unwrap()
        .is_none(),
        "Never is for good, on every row"
    );

    click(cx, &view, &format!("history.suggestion.hide.{}", other.id));
    assert!(strip_ids(cx, &view, "newer").is_empty());
    assert!(!present(
        cx,
        &view,
        &format!("history.suggestion.{}", other.id)
    ));
    let height = cx.update(|cx| view.history.read(cx).rows_height(0..1));
    assert_eq!(height, super::super::HEADING_HEIGHT + ROW_HEIGHT);
}

#[gpui_kit::test]
fn a_hint_fixes_only_its_own_row(cx: &mut TestAppContext) {
    let view = open(cx);
    seed(&view, "row", 1_000, "ask cloud to write the tests");
    let hint = suggest(&view, "row", "cloud", "Claude", Kind::Hint);
    reload(cx, &view);
    let label = cx
        .update_window(view.handle, |_, window, _| {
            let id = gpui_kit::SharedString::from(format!("history.suggestion.{}", hint.id));
            window.find(id).label().map(str::to_owned)
        })
        .unwrap();
    assert_eq!(
        label.as_deref(),
        Some("Write \u{201c}Claude\u{201d} instead of \u{201c}cloud\u{201d}?")
    );

    click(cx, &view, &format!("history.suggestion.add.{}", hint.id));

    let row = history::get(&view.rig.storage.database, "row")
        .unwrap()
        .unwrap();
    assert_eq!(
        row.final_text.as_deref(),
        Some("ask Claude to write the tests")
    );
    assert!(
        hushpen_store::dictionary::list(&view.rig.storage.database)
            .unwrap()
            .is_empty(),
        "a hint saves no entry"
    );
}

#[gpui_kit::test]
fn reprocess_shows_the_hidden_suggestions_of_the_row_again(cx: &mut TestAppContext) {
    let view = open(cx);
    say(&view.rig, outcome_text("zorvonto sent the report", "en"));
    crate::controller::testkit::send_at(
        cx,
        &view.rig,
        1_000,
        hushpen_core::dictation::AppEvent::HoldDown,
    )
    .unwrap();
    crate::controller::testkit::send_at(
        cx,
        &view.rig,
        3_000,
        hushpen_core::dictation::AppEvent::HoldUp,
    )
    .unwrap();
    settle(cx, &view.rig);
    frame(cx, &view);
    let id = state(cx, &view)["rows"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = suggest(&view, &id, "zorvonto", "Zorvanta", Kind::Word);
    let second = suggest(&view, &id, "report", "Report", Kind::Real);
    reload(cx, &view);
    click(cx, &view, &format!("history.suggestion.hide.{}", first.id));
    click(cx, &view, &format!("history.suggestion.hide.{}", second.id));
    assert!(strip_ids(cx, &view, &id).is_empty());

    say(&view.rig, outcome_text("zorvonto sent the report", "en"));
    click(cx, &view, "history.row.0");
    click(cx, &view, "history.reprocess");
    settle(cx, &view.rig);
    frame(cx, &view);
    view.history.update(cx, |history, cx| history.close(cx));
    frame(cx, &view);

    assert_eq!(strip_ids(cx, &view, &id), [first.id, second.id]);
    assert!(present(
        cx,
        &view,
        &format!("history.suggestion.{}", first.id)
    ));
}
