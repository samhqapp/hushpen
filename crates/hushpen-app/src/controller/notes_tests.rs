//! Voice notes through the pipeline: what is saved, what is typed, and the way back of each.

use super::ai_tests::ai_answers;
use super::testkit::*;
use super::*;
use crate::ai_cleanup::Attempt;
use gpui_kit::TestAppContext;
use hushpen_core::flow_bar::Ask;
use hushpen_core::insert::Chord;
use hushpen_core::notes::intent::QUESTION;
use hushpen_store::note::{self, Note};
use serde_json::json;
use std::sync::Arc;

fn desk(cx: &mut TestAppContext, app: &str) -> (Rig, Arc<FakeInserter>) {
    let rig = rig(cx, &["base"], "base");
    let inserter = FakeInserter::pasted_into(app, Chord::CtrlV);
    attach_inserter(cx, &rig, &inserter);
    rig.controller.update(cx, |me, _| me.note_commands = true);
    (rig, inserter)
}

#[gpui_kit::test]
fn the_app_types_a_note_command_and_offers_no_note(cx: &mut TestAppContext) {
    let spoken = [
        "Take a note, the door code changed.",
        "Take a note buy milk.",
    ];
    for text in spoken {
        let (rig, inserter) = desk(cx, "Mail");
        rig.controller.update(cx, |me, _| me.note_commands = false);
        rig.storage
            .settings
            .set(NOTES_SETTING, json!("eager"))
            .unwrap();
        dictate(cx, &rig, text, "en");
        assert_eq!(typed(&inserter), [text]);
        assert!(notes(&rig).is_empty());
        assert_eq!(asks(cx, &rig), None);
    }
}

/// One dictation of a second that the engine hears as `text`.
fn dictate(cx: &mut TestAppContext, rig: &Rig, text: &str, language: &str) {
    say(rig, outcome_text(text, language));
    let start = rig.now.get() + 1_000;
    send_at(cx, rig, start, AppEvent::HoldDown).unwrap();
    send_at(cx, rig, start + 1_000, AppEvent::HoldUp).unwrap();
    settle(cx, rig);
}

fn typed(inserter: &FakeInserter) -> Vec<String> {
    let calls = inserter.calls.lock().unwrap();
    calls.iter().map(|(text, ..)| text.clone()).collect()
}

fn notes(rig: &Rig) -> Vec<Note> {
    note::list(&rig.storage.database, "", 50).unwrap()
}

fn asks(cx: &mut TestAppContext, rig: &Rig) -> Option<Ask> {
    rig.controller.read_with(cx, |me, _| me.note_ask())
}

fn answer(cx: &mut TestAppContext, rig: &Rig) -> Result<(), String> {
    let answered = rig.controller.update(cx, |me, cx| me.answer_note(cx));
    settle(cx, rig);
    answered
}

fn tick_at(cx: &mut TestAppContext, rig: &Rig, ms: u64) {
    rig.now.set(ms);
    rig.controller.update(cx, |me, cx| me.watch_notes(cx));
}

#[gpui_kit::test]
fn a_clear_command_is_saved_and_nothing_is_typed(cx: &mut TestAppContext) {
    let (rig, inserter) = desk(cx, "Mail");
    dictate(cx, &rig, "Take a note, the door code changed.", "en");
    assert_eq!(typed(&inserter), Vec::<String>::new());
    let [note] = &notes(&rig)[..] else {
        panic!("one note")
    };
    assert_eq!(note.spoken, "Take a note, the door code changed.");
    assert!(note.body.contains("door code changed") && !note.body.contains("ake a note"));
    assert!(note.transcript_id.is_some(), "it has its recording");
    let page = hushpen_store::history::page(&rig.storage.database, "", None, 5).unwrap();
    assert_eq!(page.rows[0].insert_outcome.as_deref(), Some("note"));
    assert_eq!(asks(cx, &rig), Some(Ask::NoteSaved));
}

#[gpui_kit::test]
fn insert_instead_types_every_word_and_takes_the_note_away(cx: &mut TestAppContext) {
    let (rig, inserter) = desk(cx, "Mail");
    let spoken = "Take a note, the door code changed.";
    dictate(cx, &rig, spoken, "en");
    answer(cx, &rig).unwrap();
    assert_eq!(typed(&inserter), [spoken]);
    assert!(notes(&rig).is_empty());
    let page = hushpen_store::history::page(&rig.storage.database, "", None, 5).unwrap();
    assert_eq!(page.rows[0].insert_outcome.as_deref(), Some("pasted"));
    assert_eq!(asks(cx, &rig), None);
    assert!(answer(cx, &rig).is_err(), "there is one way back");
}

#[gpui_kit::test]
fn ordinary_words_and_other_places_are_typed(cx: &mut TestAppContext) {
    for (app, text, language, level) in [
        ("Mail", "The note is on the table.", "en", "eager"),
        ("Mail", "Take a note, the door code changed.", "en", "off"),
        ("Mail", "Take a note, das ist gut.", "de", "eager"),
        (
            "ConsoleWindowClass",
            "Take a note, the door code changed.",
            "en",
            "eager",
        ),
        (
            "Code.exe",
            "Take a note, the door code changed.",
            "en",
            "eager",
        ),
    ] {
        let (rig, inserter) = desk(cx, app);
        rig.storage
            .settings
            .set(NOTES_SETTING, json!(level))
            .unwrap();
        dictate(cx, &rig, text, language);
        assert_eq!(typed(&inserter), [text], "{app} {level}");
        assert!(notes(&rig).is_empty(), "{app} {level}");
    }
}

/// "Take a note buy milk" has no pause after the command, so Careful types it.
#[gpui_kit::test]
fn an_unsure_command_is_typed_and_can_be_kept(cx: &mut TestAppContext) {
    let (rig, inserter) = desk(cx, "Mail");
    let spoken = "Take a note buy milk.";
    dictate(cx, &rig, spoken, "en");
    assert_eq!(typed(&inserter), [spoken]);
    assert!(notes(&rig).is_empty());
    assert_eq!(asks(cx, &rig), Some(Ask::KeepNote));
    answer(cx, &rig).unwrap();
    assert_eq!(notes(&rig).len(), 1);
    assert_eq!(typed(&inserter).len(), 1, "the typed words stay");
    assert_eq!(asks(cx, &rig), Some(Ask::NoteKept));
    answer(cx, &rig).unwrap();
    assert!(notes(&rig).is_empty());
    assert_eq!(typed(&inserter).len(), 1, "its undo types nothing");
}

/// The model can only take the question away. Every other answer leaves it.
#[gpui_kit::test]
fn a_model_that_reads_text_takes_the_question_away(cx: &mut TestAppContext) {
    let done = |text: &str| Attempt::Done(text.to_owned());
    for (attempt, prepare, want) in [
        (done("TEXT"), Ok(()), None),
        (done("NOTE"), Ok(()), Some(Ask::KeepNote)),
        (done("Buy milk."), Ok(()), Some(Ask::KeepNote)),
        (Attempt::TimedOut, Ok(()), Some(Ask::KeepNote)),
        (done("TEXT"), Err("E".to_owned()), Some(Ask::KeepNote)),
    ] {
        let (rig, inserter) = desk(cx, "Mail");
        let calls = ai_answers(cx, &rig, attempt.clone(), prepare);
        dictate(cx, &rig, "Take a note buy milk.", "en");
        let now = rig.now.get() + 1;
        tick_at(cx, &rig, now);
        assert_eq!(asks(cx, &rig), want, "{attempt:?}");
        assert_eq!(typed(&inserter).len(), 1, "the words are typed either way");
        assert!(notes(&rig).is_empty(), "a model never saves a note");
        for (asked, ..) in &calls.lock().unwrap().edits {
            assert_eq!(asked, QUESTION);
        }
    }
}

#[gpui_kit::test]
fn a_model_that_only_cleans_up_is_not_asked(cx: &mut TestAppContext) {
    let (rig, _inserter) = desk(cx, "Mail");
    let calls = ai_answers(cx, &rig, Attempt::Done("TEXT".to_owned()), Ok(()));
    let settings = &rig.storage.settings;
    settings
        .set("cleanup.llm.modelId", json!("s1-mini"))
        .unwrap();
    dictate(cx, &rig, "Take a note buy milk.", "en");
    assert_eq!(asks(cx, &rig), Some(Ask::KeepNote));
    assert!(calls.lock().unwrap().edits.is_empty());
}

#[gpui_kit::test]
fn an_offer_ends_by_itself_and_at_the_next_dictation(cx: &mut TestAppContext) {
    let (rig, _inserter) = desk(cx, "Mail");
    dictate(cx, &rig, "Take a note, the door code changed.", "en");
    let saved = rig.now.get();
    tick_at(cx, &rig, saved + super::notes::SAVED_MS - 1);
    assert_eq!(asks(cx, &rig), Some(Ask::NoteSaved));
    tick_at(cx, &rig, saved + super::notes::SAVED_MS);
    assert_eq!(asks(cx, &rig), None);
    assert_eq!(notes(&rig).len(), 1, "the note stays");

    dictate(cx, &rig, "Take a note, the lift is broken.", "en");
    let next = rig.now.get() + 100;
    send_at(cx, &rig, next, AppEvent::HoldDown).unwrap();
    assert_eq!(asks(cx, &rig), None);
}

#[gpui_kit::test]
fn a_recording_of_the_notes_page_is_a_note_whatever_it_says(cx: &mut TestAppContext) {
    let (rig, inserter) = desk(cx, "Mail");
    say(&rig, outcome_text("The lift is broken again.", "en"));
    let press = |cx: &mut TestAppContext, ms: u64| {
        rig.now.set(ms);
        let pressed = rig.controller.update(cx, |me, cx| me.record_note(cx));
        settle(cx, &rig);
        pressed.unwrap();
    };
    press(cx, 2_000);
    assert!(rig.controller.read_with(cx, |me, _| me.recording_note()));
    press(cx, 4_000);
    assert_eq!(typed(&inserter), Vec::<String>::new());
    assert_eq!(notes(&rig)[0].body, "The lift is broken again.");
    assert_eq!(notes(&rig)[0].source, "notes");

    // The next dictation from the keyboard is typed again.
    dictate(cx, &rig, "See you tomorrow.", "en");
    assert_eq!(typed(&inserter), ["See you tomorrow."]);
    assert_eq!(notes(&rig).len(), 1);
}

#[gpui_kit::test]
fn a_reminder_with_a_time_is_due_once_at_that_time(cx: &mut TestAppContext) {
    let (rig, _) = desk(cx, "Mail");
    let before = hushpen_store::history::now_ms();
    dictate(
        cx,
        &rig,
        "Hushpen, remind me to stretch in 20 minutes.",
        "en",
    );
    let at = notes(&rig)[0].remind_at.expect("the time was read");
    assert!((at - before - 20 * 60_000).abs() < 60_000, "{at} {before}");

    let due = |cx: &mut TestAppContext, now: i64| {
        rig.controller
            .update(cx, |me, cx| me.take_due_reminders(now, cx))
    };
    assert!(due(cx, at - 1_000).is_empty());
    assert_eq!(due(cx, at).len(), 1);
    assert!(due(cx, at + 60_000).is_empty(), "shown once");
    assert_eq!(notes(&rig)[0].remind_at, None);

    // No clear time: the note stays, with its thing to do.
    dictate(
        cx,
        &rig,
        "Hushpen, remind me to call the dentist tomorrow.",
        "en",
    );
    assert_eq!(notes(&rig).len(), 2);
    assert!(notes(&rig).iter().all(|note| note.remind_at.is_none()));
}

#[gpui_kit::test]
fn a_deleted_history_row_leaves_the_note(cx: &mut TestAppContext) {
    let (rig, _inserter) = desk(cx, "Mail");
    dictate(cx, &rig, "Take a note, the door code changed.", "en");
    let page = hushpen_store::history::page(&rig.storage.database, "", None, 5).unwrap();
    let database = &rig.storage.database;
    hushpen_store::history::delete(database, &page.rows[0].id).unwrap();
    assert_eq!(notes(&rig).len(), 1);
}
