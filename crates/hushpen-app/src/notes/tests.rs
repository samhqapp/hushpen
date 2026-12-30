use super::*;
use crate::controller::testkit::{Rig, rig};
use crate::meetings::testkit::service;
use crate::shell::Shell;
use crate::theme::space;
use crate::views::View;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
};
use hushpen_core::notes::{Kind, structure};
use hushpen_store::meeting::{State, Turn};

struct Page {
    rig: Rig,
    handle: AnyWindowHandle,
    notes: Entity<Notes>,
    shell: Entity<Shell>,
}

fn open(cx: &mut TestAppContext) -> Page {
    open_with(cx, &["base"])
}

fn open_with(cx: &mut TestAppContext, models: &[&str]) -> Page {
    let rig = rig(cx, models, "base");
    let meetings = service(cx, &rig);
    cx.update(gpui_kit::init);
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
    let notes = {
        let (storage, controller) = (Rc::clone(&rig.storage), rig.controller.clone());
        cx.update_window(handle, move |_, window, cx| {
            cx.new(|cx| Notes::new(storage, controller, meetings, window, cx))
        })
        .unwrap()
    };
    shell.update(cx, |shell, cx| {
        shell.attach_notes(notes.clone(), cx);
        shell.select(View::Notes, cx);
    });
    let page = Page {
        rig,
        handle,
        notes,
        shell,
    };
    page.frame(cx);
    page
}

#[test]
fn a_refusal_is_shown_without_its_code() {
    assert_eq!(plain("ENGINE_NO_MODEL: Get one: now."), "Get one: now.");
    assert_eq!(plain("Not now: busy."), "Not now: busy.");
    assert_eq!(plain("Busy."), "Busy.");
}

impl Page {
    fn frame(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        cx.update_window(self.handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
    }

    fn click(&self, cx: &mut TestAppContext, id: &'static str) {
        cx.update_window(self.handle, |_, window, cx| window.click(id, cx))
            .unwrap();
        self.frame(cx);
    }

    fn press(&self, cx: &mut TestAppContext, key: &'static str) {
        cx.update_window(self.handle, |_, window, cx| window.press(key, cx))
            .unwrap();
        self.frame(cx);
    }

    fn type_text(&self, cx: &mut TestAppContext, text: &str) {
        cx.update_window(self.handle, |_, window, cx| window.input(text, cx))
            .unwrap();
        self.frame(cx);
    }

    fn present(&self, cx: &mut TestAppContext, id: &'static str) -> bool {
        cx.update_window(self.handle, |_, window, _| window.try_find(id).is_some())
            .unwrap()
    }

    /// The titles of the list.
    fn titles(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.notes.read_with(cx, |notes, _| {
            let title = |entry: &Entry| match entry {
                Entry::Note(note) => note.title.clone(),
                Entry::Meeting(meeting) => meeting.title.clone(),
            };
            notes.entries().iter().map(title).collect()
        })
    }

    fn add(&self, cx: &mut TestAppContext, kind: Kind, text: &str, at: i64) -> String {
        let note = Note::new(structure(kind, text), text, "dictation", at);
        note::save(&self.rig.storage.database, &note, &[]).unwrap();
        self.changed(cx);
        note.id
    }

    fn add_meeting(&self, cx: &mut TestAppContext, title: &str, at: i64) -> String {
        let db = &self.rig.storage.database;
        let mut meeting = meeting::begin(Some("zoom"), title, true, at);
        meeting.state = State::Waiting;
        meeting::save(db, &meeting).unwrap();
        let turn = |start_ms: i64, speaker: i64, text: &str| Turn {
            start_ms,
            end_ms: start_ms + 900,
            speaker,
            text: text.to_owned(),
        };
        let turns = [
            turn(0, 0, "Shall we start?"),
            turn(61_000, 1, "The invoice is late."),
            turn(65_000, 2, "I will send it."),
        ];
        let labels = [(0, "You"), (1, "Speaker 1"), (2, "Speaker 2")];
        let labels = labels.map(|(number, label)| (number, label.to_owned()));
        meeting::write_down(db, &meeting.id, &turns, &labels).unwrap();
        self.changed(cx);
        meeting.id
    }

    fn changed(&self, cx: &mut TestAppContext) {
        self.rig
            .controller
            .update(cx, |controller, cx| controller.notes_changed(cx));
        self.frame(cx);
    }

    fn message(&self, cx: &mut TestAppContext) -> Option<String> {
        self.notes
            .read_with(cx, |notes, _| notes.message().map(str::to_owned))
    }
}

#[gpui_kit::test]
fn notes_and_meetings_share_one_list_with_the_newest_first(cx: &mut TestAppContext) {
    let page = open(cx);
    assert!(page.present(cx, "notes.empty"));
    page.add(cx, Kind::Note, "The door code changed.", 1_000);
    page.add_meeting(cx, "Budget call", 2_000);
    page.add(cx, Kind::Note, "The lift is broken.", 3_000);
    assert!(!page.present(cx, "notes.empty"));
    let titles = page.titles(cx);
    assert_eq!(titles.len(), 3);
    assert!(titles[0].contains("lift") && titles[2].contains("door"));
    assert_eq!(titles[1], "Budget call");

    // The search also reads the words of a meeting.
    page.click(cx, "notes.search");
    page.type_text(cx, "invoice");
    assert_eq!(page.titles(cx), ["Budget call"]);
    page.type_text(cx, "xyz");
    assert!(page.titles(cx).is_empty() && page.present(cx, "notes.empty"));
}

#[gpui_kit::test]
fn a_note_is_ticked_renamed_copied_and_deleted_with_an_undo(cx: &mut TestAppContext) {
    let page = open(cx);
    let id = page.add(cx, Kind::Todo, "buy milk and call Ana", 1_000);
    let stored = |page: &Page| note::get(&page.rig.storage.database, &id).unwrap();
    let revision = |cx: &mut TestAppContext| {
        page.rig
            .controller
            .read_with(cx, |controller, _| controller.notes_revision())
    };
    let start = revision(cx);
    page.click(cx, "notes.row.0");
    assert!(page.present(cx, "notes.detail"));
    page.click(cx, "notes.tick.0");
    assert!(stored(&page).unwrap().items[0].done);
    assert_eq!(revision(cx), start + 1);
    page.click(cx, "notes.tick.0");
    assert!(!stored(&page).unwrap().items[0].done);
    assert_eq!(revision(cx), start + 2);

    page.click(cx, "notes.name");
    page.press(cx, "end");
    page.type_text(cx, " today");
    page.press(cx, "enter");
    assert!(stored(&page).unwrap().title.ends_with(" today"));
    assert_eq!(revision(cx), start + 3);

    page.click(cx, "notes.copy");
    let copied = crate::controller::testkit::clipboard(cx).unwrap();
    assert_eq!(copied, stored(&page).unwrap().body);

    page.click(cx, "notes.delete");
    assert!(stored(&page).is_none());
    assert!(page.present(cx, "notes.list") && page.present(cx, "notes.undo"));
    assert_eq!(revision(cx), start + 4);
    page.click(cx, "notes.undo");
    assert!(stored(&page).unwrap().title.ends_with(" today"));
    assert!(!page.present(cx, "notes.undo"));
    assert_eq!(revision(cx), start + 5);
    assert_eq!(page.message(cx), None);
}

#[gpui_kit::test]
fn the_undo_of_a_delete_goes_away_by_itself(cx: &mut TestAppContext) {
    let page = open(cx);
    page.add(cx, Kind::Note, "The door code changed.", 1_000);
    page.click(cx, "notes.row.0");
    page.click(cx, "notes.delete");
    cx.executor().advance_clock(UNDO_WINDOW);
    page.frame(cx);
    assert!(!page.present(cx, "notes.undo"));
}

#[gpui_kit::test]
fn a_generated_title_refreshes_an_open_meeting_without_erasing_edits(cx: &mut TestAppContext) {
    let page = open(cx);
    let id = page.add_meeting(cx, "Budget call", 1_000);
    page.click(cx, "notes.row.0");
    let input = page
        .notes
        .read_with(cx, |notes, _| notes.title_input().clone());
    let title = |cx: &mut TestAppContext| input.read_with(cx, |input, _| input.value().to_string());
    meeting::rename(&page.rig.storage.database, &id, "Friday budget").unwrap();
    page.changed(cx);
    assert_eq!(title(cx), "Friday budget");
    page.click(cx, "notes.name");
    page.type_text(cx, " now");
    let edited = title(cx);
    assert_ne!(edited, "Friday budget");
    meeting::rename(&page.rig.storage.database, &id, "New title").unwrap();
    page.changed(cx);
    assert_eq!(title(cx), edited);
}

#[gpui_kit::test]
fn a_synced_title_refreshes_an_open_note_without_erasing_edits(cx: &mut TestAppContext) {
    let page = open(cx);
    let id = page.add(cx, Kind::Note, "The lift is broken.", 1_000);
    page.click(cx, "notes.row.0");
    let input = page
        .notes
        .read_with(cx, |notes, _| notes.title_input().clone());
    let title = |cx: &mut TestAppContext| input.read_with(cx, |input, _| input.value().to_string());
    let db = &page.rig.storage.database;
    note::rename(db, &id, "Title from phone", 2_000).unwrap();
    page.changed(cx);
    assert_eq!(title(cx), "Title from phone");

    page.click(cx, "notes.name");
    page.press(cx, "end");
    page.type_text(cx, " with local edit");
    note::rename(db, &id, "Another title from phone", 3_000).unwrap();
    page.changed(cx);
    assert_eq!(title(cx), "Title from phone with local edit");
}

#[gpui_kit::test]
fn a_history_link_opens_the_same_meeting_in_notes(cx: &mut TestAppContext) {
    let page = open(cx);
    let id = page.add_meeting(cx, "Budget call", 1_000);
    let history = cx
        .update_window(page.handle, |_, window, cx| {
            cx.new(|cx| {
                crate::history::History::new(
                    Rc::clone(&page.rig.storage),
                    page.rig.controller.clone(),
                    window,
                    cx,
                )
            })
        })
        .unwrap();
    page.shell.update(cx, |shell, cx| {
        shell.attach_history(history, cx);
        shell.select(View::History, cx);
    });
    page.frame(cx);
    page.click(cx, "history.row.0");
    assert!(page.present(cx, "notes.summary"));
    assert_eq!(
        page.notes.read_with(cx, |notes, _| notes.open_id()),
        Some(id)
    );
    page.click(cx, "notes.back");
    assert_eq!(
        page.shell.read_with(cx, |shell, _| shell.active()),
        View::History,
        "Back never shows the list of notes"
    );
}

#[gpui_kit::test]
fn both_meeting_exports_use_the_saved_names_and_turns(cx: &mut TestAppContext) {
    let page = open(cx);
    let id = page.add_meeting(cx, "Budget call", 1_000);
    meeting::name_speaker(&page.rig.storage.database, &id, 2, "Ana").unwrap();
    page.click(cx, "notes.row.0");
    assert!(page.present(cx, "notes.summary") && page.present(cx, "notes.actions"));
    let dir = tempfile::tempdir().unwrap();
    for (button, extension, expected) in [
        ("notes.export.0", "md", "- [ ] Ana: I will send it."),
        ("notes.export.1", "txt", "[1:05] Ana: I will send it."),
    ] {
        page.click(cx, button);
        cx.simulate_new_path_selection(|_| Some(dir.path().join("call")));
        page.frame(cx);
        let content =
            std::fs::read_to_string(dir.path().join(format!("call.{extension}"))).unwrap();
        assert!(
            content.contains(expected) && content.contains("Budget call"),
            "{content}"
        );
        assert!(page.present(cx, "notes.saved"));
    }
}

#[gpui_kit::test]
fn speakers_get_names_and_one_name_makes_one_speaker(cx: &mut TestAppContext) {
    let page = open(cx);
    let id = page.add_meeting(cx, "Budget call", 1_000);
    page.click(cx, "notes.row.0");
    assert!(page.present(cx, "notes.turn.2") && page.present(cx, "notes.speaker.2"));
    let name = |cx: &mut TestAppContext, number: i64, name: &str| {
        cx.update_window(page.handle, |_, window, cx| {
            page.notes
                .update(cx, |notes, cx| notes.name_speaker(number, name, window, cx))
        })
        .unwrap();
        page.frame(cx);
    };
    // Typed like a user, saved with Enter.
    page.click(cx, "notes.speaker.1");
    page.type_text(cx, "Ana");
    page.press(cx, "enter");
    let db = &page.rig.storage.database;
    let shown = || -> Vec<String> {
        let speakers = meeting::speakers(db, &id).unwrap();
        speakers.iter().map(|who| who.shown().to_owned()).collect()
    };
    assert_eq!(shown(), ["You", "Ana", "Speaker 2"]);

    page.click(cx, "notes.copy");
    let copied = crate::controller::testkit::clipboard(cx).unwrap();
    assert!(
        copied.contains("[1:01] Ana: The invoice is late."),
        "{copied}"
    );

    name(cx, 2, "Ana");
    assert_eq!(shown(), ["You", "Ana"]);
    assert!(!page.present(cx, "notes.speaker.2"));
}

#[gpui_kit::test]
fn a_meeting_is_deleted_only_after_a_question(cx: &mut TestAppContext) {
    let page = open(cx);
    let id = page.add_meeting(cx, "Budget call", 1_000);
    let there = |page: &Page| {
        meeting::get(&page.rig.storage.database, &id)
            .unwrap()
            .is_some()
    };
    page.click(cx, "notes.row.0");
    page.click(cx, "notes.delete");
    assert!(there(&page) && page.present(cx, "notes.delete.confirm"));
    page.click(cx, "notes.delete.cancel");
    assert!(there(&page) && !page.present(cx, "notes.delete.confirm"));
    page.click(cx, "notes.delete");
    page.click(cx, "notes.delete.confirm");
    assert!(!there(&page));
    assert!(page.present(cx, "notes.list"));
}

/// Every state of a meeting has the button that moves it on.
#[gpui_kit::test]
fn an_open_meeting_says_what_it_waits_for_and_has_the_button_for_it(cx: &mut TestAppContext) {
    let page = open_with(cx, &[]);
    let id = page.add_meeting(cx, "Budget call", 1_000);
    page.click(cx, "notes.row.0");
    assert!(!page.present(cx, "notes.status"));
    let turn = |cx: &mut TestAppContext, state: State| {
        let db = &page.rig.storage.database;
        let mut meeting = meeting::get(db, &id).unwrap().unwrap();
        meeting.state = state;
        meeting::save(db, &meeting).unwrap();
        page.changed(cx);
    };
    turn(cx, State::Recording);
    assert!(page.present(cx, "notes.stop"));
    turn(cx, State::Failed);
    assert!(page.present(cx, "notes.retry") && !page.present(cx, "notes.stop"));

    // Without its recording another try fails the same way.
    let db = &page.rig.storage.database;
    let mut meeting = meeting::get(db, &id).unwrap().unwrap();
    meeting.error = Some(crate::meetings::RECORDING_DELETED.to_owned());
    meeting::save(db, &meeting).unwrap();
    page.changed(cx);
    assert!(page.present(cx, "notes.status") && !page.present(cx, "notes.retry"));

    // Without a speech model the button leads to Models.
    turn(cx, State::Waiting);
    let shown = |cx: &mut TestAppContext| page.shell.read_with(cx, |shell, _| shell.active());
    assert_eq!(shown(cx), View::Notes);
    page.click(cx, "notes.models");
    assert_eq!(shown(cx), View::Models);
}

#[gpui_kit::test]
fn back_returns_to_the_list_and_the_search_is_only_there(cx: &mut TestAppContext) {
    let page = open(cx);
    page.add(cx, Kind::Note, "The door code changed.", 1_000);
    page.click(cx, "notes.row.0");
    assert!(!page.present(cx, "notes.search"));
    page.click(cx, "notes.back");
    assert!(page.present(cx, "notes.search") && !page.present(cx, "notes.detail"));
}

#[gpui_kit::test]
fn a_call_with_silence_from_the_computer_has_the_button_to_allow_it(cx: &mut TestAppContext) {
    let page = open(cx);
    page.add_meeting(cx, "Zoom meeting", 1_000);
    assert!(!page.present(cx, "notes.sound"));
    let meetings = page.notes.read_with(cx, |notes, _| notes.meetings.clone());
    crate::meetings::testkit::sound_not_allowed(cx, &meetings);
    page.frame(cx);
    assert!(page.present(cx, "notes.message") && page.present(cx, "notes.sound"));
    page.click(cx, "notes.row.0");
    assert!(!page.present(cx, "notes.sound"), "only over the list");
}
