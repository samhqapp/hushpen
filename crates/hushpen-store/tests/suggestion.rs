use hushpen_store::db::Database;
use hushpen_store::suggestion::{self, Kind, State};
use hushpen_store::{dictionary, history};

fn open(path: &std::path::Path) -> Database {
    Database::open(&path.join("history").join("history.db")).unwrap()
}

fn save_row(db: &Database, id: &str) {
    let row = history::Row {
        id: id.into(),
        created_at: 1,
        kind: "dictation".into(),
        status: "completed".into(),
        final_text: Some("Send it to Zorvonto today.".into()),
        ..Default::default()
    };
    history::save(db, &row, &[]).unwrap();
}

#[test]
fn a_row_holds_several_suggestions_and_never_blocks_the_pair_for_good() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    save_row(&db, "a");
    let first = suggestion::add(&db, "a", "Zorvonto", "Zorvanta", Kind::Word)
        .unwrap()
        .unwrap();
    suggestion::add(&db, "a", "cloud", "Claude", Kind::Real)
        .unwrap()
        .unwrap();
    // The same pair twice on one row is one suggestion.
    assert!(
        suggestion::add(&db, "a", "zorvonto", "Zorvanta", Kind::Word)
            .unwrap()
            .is_none()
    );
    assert_eq!(suggestion::open(&db).unwrap().len(), 2);

    suggestion::set_state(&db, first.id, State::Never, None).unwrap();
    assert_eq!(suggestion::open(&db).unwrap().len(), 1);
    // A Never pair survives its row and is not offered on another one.
    history::delete(&db, "a").unwrap();
    save_row(&db, "b");
    assert!(
        suggestion::add(&db, "b", "Zorvonto", "Zorvanta", Kind::Word)
            .unwrap()
            .is_none()
    );
    assert!(
        suggestion::open(&db).unwrap().is_empty(),
        "the open one went with its row"
    );
}

#[test]
fn reprocess_opens_hidden_suggestions_again_but_not_added_or_never_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    save_row(&db, "a");
    let add = |heard, write| {
        suggestion::add(&db, "a", heard, write, Kind::Word)
            .unwrap()
            .unwrap()
    };
    let (hidden, added, never) = (add("one", "Uno"), add("two", "Dos"), add("three", "Tres"));
    suggestion::set_state(&db, hidden.id, State::Hidden, None).unwrap();
    suggestion::set_state(&db, added.id, State::Added, Some(7)).unwrap();
    suggestion::set_state(&db, never.id, State::Never, None).unwrap();
    assert!(suggestion::open(&db).unwrap().is_empty());
    suggestion::reopen(&db, "a").unwrap();
    let open: Vec<_> = suggestion::open(&db)
        .unwrap()
        .into_iter()
        .map(|s| s.write)
        .collect();
    assert_eq!(open, ["Uno"]);
}

#[test]
fn a_learned_real_word_entry_keeps_its_flag_through_an_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let entry = dictionary::add_learned(&db, "Claude", Some("cloud"), true).unwrap();
    assert!(entry.needs_context);
    let edited = dictionary::update(&db, entry.id, "Claude", Some("clod")).unwrap();
    assert!(edited.needs_context);
    assert!(dictionary::list(&db).unwrap()[0].needs_context);
    // Without a heard-as there is nothing to change, so the flag goes.
    assert!(
        !dictionary::add_learned(&db, "Zed", None, true)
            .unwrap()
            .needs_context
    );
}
