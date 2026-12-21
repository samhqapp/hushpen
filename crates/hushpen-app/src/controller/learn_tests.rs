use super::ai_tests::{only_row, pasted};
use super::testkit::*;
use super::tests::hold_run;
use gpui_kit::TestAppContext;
use hushpen_core::dictation::AppEvent;
use hushpen_core::insert::Chord;
use hushpen_core::learn::READ_EVERY_MS;
use hushpen_store::suggestion::{self, Kind};
use serde_json::json;
use std::sync::Arc;

const SPOKEN: &str = "ask zorvonto to send the report";

/// A dictation pasted into a field that already holds "Hi team." and is read as it changes.
pub(crate) fn pasted_rig(cx: &mut TestAppContext) -> (Rig, Arc<FakeInserter>, String) {
    let rig = rig(cx, &["base"], "base");
    let inserter = FakeInserter::pasted_into("Team chat", Chord::CmdV);
    attach_inserter(cx, &rig, &inserter);
    say(&rig, outcome_text(SPOKEN, "en"));
    *inserter.field.lock().unwrap() = Some("Hi team.".into());
    hold_run_into(cx, &rig, &inserter, "Hi team.");
    let text = pasted(&inserter).pop().unwrap();
    (rig, inserter, text)
}

fn hold_run_into(cx: &mut TestAppContext, rig: &Rig, inserter: &FakeInserter, before: &str) {
    send_at(cx, rig, 1_000, AppEvent::HoldDown).unwrap();
    send_at(cx, rig, 3_000, AppEvent::HoldUp).unwrap();
    // Run the paste, then put its text in the field the way the app would.
    loop {
        cx.run_until_parked();
        let Some(job) = rig.work.borrow_mut().pop_front() else {
            break;
        };
        job();
        if let Some(text) = pasted(inserter).pop() {
            let mut field = inserter.field.lock().unwrap();
            if field.as_deref() == Some(before) {
                *field = Some(format!("{before} {text}"));
            }
        }
    }
}

fn tick_at(cx: &mut TestAppContext, rig: &Rig, ms: u64) {
    rig.now.set(ms);
    rig.controller
        .update(cx, |controller, cx| controller.tick(cx));
    settle(cx, rig);
}

/// The user fixes "zorvonto" in the field, then the focus moves away.
pub(crate) fn fix_and_leave(
    cx: &mut TestAppContext,
    rig: &Rig,
    inserter: &FakeInserter,
    text: &str,
) {
    *inserter.field.lock().unwrap() =
        Some(format!("Hi team. {}", text.replace("zorvonto", "Zorvanta")));
    tick_at(cx, rig, 3_000 + READ_EVERY_MS);
    *inserter.field.lock().unwrap() = None;
    tick_at(cx, rig, 3_000 + 2 * READ_EVERY_MS);
    tick_at(cx, rig, 3_000 + 2 * READ_EVERY_MS + 100);
}

fn offer(cx: &mut TestAppContext, rig: &Rig) -> Option<(String, bool)> {
    rig.controller
        .read_with(cx, |controller, _| controller.learn_offer())
}

fn learn_state(cx: &mut TestAppContext, rig: &Rig) -> serde_json::Value {
    rig.controller.read_with(cx, |controller, _| {
        controller.pipeline_json()["learn"].clone()
    })
}

#[gpui_kit::test]
fn a_word_fixed_in_the_field_is_asked_about_and_add_saves_a_plain_rule(cx: &mut TestAppContext) {
    let (rig, inserter, text) = pasted_rig(cx);
    assert!(text.contains("zorvonto"), "{text}");
    assert_eq!(learn_state(cx, &rig)["watching"], json!(only_row(&rig).id));

    fix_and_leave(cx, &rig, &inserter, &text);

    assert_eq!(offer(cx, &rig), Some(("Zorvanta".into(), false)));
    let open = suggestion::open(&rig.storage.database).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0].heard.as_str(), open[0].write.as_str()),
        ("zorvonto", "Zorvanta")
    );
    assert_eq!(open[0].transcript_id, only_row(&rig).id);
    #[cfg(target_os = "macos")]
    assert_eq!(
        open[0].kind,
        Kind::Word,
        "the spell checker does not know zorvonto"
    );

    rig.controller
        .update(cx, |controller, cx| controller.add_offered(cx))
        .unwrap();
    assert_eq!(offer(cx, &rig), Some(("Zorvanta".into(), true)));
    let entries = hushpen_store::dictionary::list(&rig.storage.database).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].heard_as.as_deref(), Some("zorvonto"));

    rig.controller
        .update(cx, |controller, cx| controller.undo_added(cx))
        .unwrap();
    assert!(
        hushpen_store::dictionary::list(&rig.storage.database)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        suggestion::open(&rig.storage.database).unwrap().len(),
        1,
        "back on the row"
    );
    assert_eq!(offer(cx, &rig), None);
}

#[gpui_kit::test]
fn a_field_that_cannot_be_read_ends_the_watch_quietly(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    let inserter = FakeInserter::pasted_into("Electron app", Chord::CmdV);
    attach_inserter(cx, &rig, &inserter);
    say(&rig, outcome_text(SPOKEN, "en"));

    hold_run(cx, &rig, 1_000);
    tick_at(cx, &rig, 3_100);

    assert_eq!(
        learn_state(cx, &rig),
        json!({"watching": null, "offer": null})
    );
    assert!(suggestion::open(&rig.storage.database).unwrap().is_empty());
    assert!(
        !rig.controller
            .read_with(cx, |controller, _| controller.learning()),
        "nothing keeps the tick awake"
    );
}

#[gpui_kit::test]
fn the_next_dictation_ends_the_watch_and_hides_the_question(cx: &mut TestAppContext) {
    let (rig, inserter, text) = pasted_rig(cx);
    *inserter.field.lock().unwrap() =
        Some(format!("Hi team. {}", text.replace("zorvonto", "Zorvanta")));
    tick_at(cx, &rig, 3_000 + READ_EVERY_MS);

    say(&rig, outcome_text("next words", "en"));
    send_at(cx, &rig, 6_000, AppEvent::HoldDown).unwrap();
    tick_at(cx, &rig, 6_100);

    assert_eq!(learn_state(cx, &rig)["watching"], json!(null));
    assert_eq!(
        suggestion::open(&rig.storage.database).unwrap().len(),
        1,
        "the fix it saw stays"
    );
    assert_eq!(offer(cx, &rig), None, "the bar shows the new dictation");
}

#[gpui_kit::test]
fn with_ai_cleanup_off_a_real_word_entry_changes_nothing_and_the_row_asks(cx: &mut TestAppContext) {
    let rig = rig(cx, &["base"], "base");
    let inserter = FakeInserter::pasted_into("Team chat", Chord::CmdV);
    attach_inserter(cx, &rig, &inserter);
    hushpen_store::dictionary::add_learned(&rig.storage.database, "Claude", Some("cloud"), true)
        .unwrap();
    say(&rig, outcome_text("ask cloud to write the tests", "en"));

    hold_run(cx, &rig, 1_000);

    let text = pasted(&inserter).pop().unwrap();
    assert!(text.contains("cloud") && !text.contains("Claude"), "{text}");
    let open = suggestion::open(&rig.storage.database).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0].heard.as_str(), open[0].write.as_str(), open[0].kind),
        ("cloud", "Claude", Kind::Hint)
    );
    assert_eq!(offer(cx, &rig), None, "a hint shows in History only");

    rig.controller
        .update(cx, |controller, cx| {
            controller.add_suggestion(open[0].id, cx)
        })
        .unwrap();
    let row = only_row(&rig);
    assert!(row.final_text.unwrap().contains("Claude"));
    assert_eq!(
        pasted(&inserter).len(),
        1,
        "the other app's text is never touched"
    );
}
