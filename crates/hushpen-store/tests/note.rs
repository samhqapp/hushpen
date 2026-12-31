use hushpen_core::notes::{Kind, structure};
use hushpen_store::db::{Database, MIGRATIONS, SCHEMA_VERSION};
use hushpen_store::history::{self, Segment};
use hushpen_store::note::{self, Note};
use std::path::Path;

fn open(path: &Path) -> Database {
    Database::open(&path.join("history").join("history.db")).unwrap()
}

fn add(db: &Database, kind: Kind, text: &str, at: i64) -> Note {
    let note = Note::new(structure(kind, text), text, "dictation", at);
    note::save(db, &note, &[]).unwrap();
    note
}

fn titles(db: &Database, query: &str) -> Vec<String> {
    let notes = note::list(db, query, 50).unwrap();
    notes.into_iter().map(|note| note.title).collect()
}

#[test]
fn a_note_comes_back_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let spoken = "Take a note: I need to call Ana. Tags: work, phone";
    let draft = structure(Kind::Note, "I need to call Ana. Tags: work, phone");
    let mut made = Note::new(draft, spoken, "dictation", 1_000);
    made.transcript_id = Some("row".into());
    let lines = [Segment {
        idx: 0,
        start_ms: 120,
        end_ms: 2_400,
        text: "I need to call Ana.".into(),
    }];
    note::save(&db, &made, &lines).unwrap();
    assert_eq!(note::get(&db, &made.id).unwrap().as_ref(), Some(&made));
    assert_eq!(made.tags, ["work", "phone"]);
    assert_eq!(made.items[0].text, "Call Ana");
    assert_eq!(note::segments(&db, &made.id).unwrap(), lines);
    assert_eq!(note::get(&db, "nope").unwrap(), None);
}

#[test]
fn the_list_is_newest_first_and_the_search_finds_words_and_tags() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    add(
        &db,
        Kind::Note,
        "The café in Málaga opens at nine #travel",
        1,
    );
    add(&db, Kind::Todo, "Buy 100% oat milk", 2);
    add(&db, Kind::Note, "Ask Bo about the lease #home", 3);
    let all = [
        "Ask Bo about the lease #home",
        "Buy 100% oat milk",
        "The café in Málaga opens at nine #travel",
    ];
    assert_eq!(titles(&db, " "), all);
    assert_eq!(titles(&db, "malaga"), all[2..]);
    assert_eq!(titles(&db, "fe"), all[2..]);
    assert_eq!(titles(&db, "Á"), all);
    // Marks written after their letter do not make a query long enough for the trigram index.
    assert_eq!(titles(&db, "fe\u{301}"), all[2..]);
    assert_eq!(titles(&db, "a\u{302}\u{323}"), all);
    // A mark that stays on its letter does not make one either.
    assert_eq!(titles(&db, "е\u{308}л"), [""; 0]);
    add(&db, Kind::Note, "е\u{308}лка", 0);
    assert_eq!(titles(&db, "е\u{308}л"), ["е\u{308}лка"]);
    assert_eq!(titles(&db, "OAT MILK"), all[1..2]);
    // Two characters go through LIKE, where % and _ are plain characters.
    assert_eq!(titles(&db, "0%"), all[1..2]);
    assert_eq!(titles(&db, "o_"), [""; 0]);
    assert_eq!(titles(&db, "#tra"), all[2..]);
    assert_eq!(titles(&db, "\"oat"), [""; 0]);
    assert_eq!(note::list(&db, "", 2).unwrap().len(), 2);
    let tags = note::tags(&db).unwrap();
    assert_eq!(tags, [("home".to_owned(), 1), ("travel".to_owned(), 1)]);
}

#[test]
fn a_thing_to_do_is_ticked_and_a_title_is_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let made = add(&db, Kind::Todo, "Buy milk. Water the plants.", 1);
    assert_eq!(note::open_items(&db).unwrap(), 2);
    note::set_done(&db, &made.id, 1, true, 9).unwrap();
    assert_eq!(note::open_items(&db).unwrap(), 1);
    let found = note::get(&db, &made.id).unwrap().unwrap();
    assert_eq!(
        found.items.iter().map(|i| i.done).collect::<Vec<_>>(),
        [false, true]
    );
    assert_eq!(found.updated_at, 9);
    assert!(note::set_done(&db, &made.id, 7, true, 9).is_err());

    note::rename(&db, &made.id, "  Saturday list ", 10).unwrap();
    assert_eq!(titles(&db, "saturday"), ["Saturday list"]);
    note::rename(&db, &made.id, " ", 11).unwrap();
    assert!(
        titles(&db, "saturday").is_empty(),
        "the old title left the search"
    );
    assert!(titles(&db, "")[0].starts_with("Buy milk"));
    assert!(note::rename(&db, "nope", "x", 1).is_err());
}

#[test]
fn a_deleted_note_comes_back_with_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let made = add(&db, Kind::Todo, "Buy milk #home", 1);
    let stored = note::delete(&db, &made.id).unwrap().unwrap();
    assert!(titles(&db, "milk").is_empty() && note::tags(&db).unwrap().is_empty());
    assert_eq!(note::open_items(&db).unwrap(), 0);
    assert_eq!(note::delete(&db, &made.id).unwrap(), None);
    note::restore(&db, &stored).unwrap();
    assert_eq!(note::get(&db, &made.id).unwrap(), Some(made));
}

#[test]
fn clearing_the_history_keeps_the_notes() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let row = history::Row {
        id: "row".into(),
        kind: "dictation".into(),
        status: "completed".into(),
        ..Default::default()
    };
    history::save(&db, &row, &[]).unwrap();
    let mut made = Note::new(structure(Kind::Note, "Keep me"), "Keep me", "dictation", 1);
    made.transcript_id = Some("row".into());
    note::save(&db, &made, &[]).unwrap();
    history::clear(&db).unwrap();
    assert_eq!(note::get(&db, &made.id).unwrap(), Some(made));
}

/// Every released version of the file moves to the new tables and keeps its rows.
#[test]
fn every_older_database_gets_the_note_tables() {
    for version in 1..MIGRATIONS.len() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("history.db");
        let old = Database::open_with_migrations(&path, &MIGRATIONS[..version]).unwrap();
        old.connection()
            .execute(
                "INSERT INTO transcript (id, created_at, kind, status, duration_ms, final_text) \
                 VALUES ('old', 5, 'dictation', 'completed', 9, 'kept words')",
                [],
            )
            .unwrap();
        drop(old);
        let db = Database::open(&path).unwrap();
        assert_eq!(db.user_version().unwrap(), SCHEMA_VERSION);
        let page = history::page(&db, "kept words", None, 5).unwrap();
        assert_eq!(page.rows.len(), 1, "from version {version}");
        add(&db, Kind::Note, "New here", 1);
        assert_eq!(titles(&db, "new here"), ["New here"]);
    }
}

#[test]
fn a_note_takes_the_recording_and_the_times_of_its_history_row() {
    let tmp = tempfile::tempdir().unwrap();
    let db = open(tmp.path());
    let made = add(&db, Kind::Note, "Call Ana. Buy milk.", 5);
    let row = history::Row {
        id: "row-1".into(),
        created_at: 5,
        kind: "dictation".into(),
        status: "completed".into(),
        insert_outcome: Some("note".into()),
        ..Default::default()
    };
    let lines = [segment(0, "Call Ana."), segment(1, "Buy milk.")];
    history::save(&db, &row, &lines).unwrap();

    note::attach(&db, &made.id, "row-1").unwrap();
    let linked = note::get(&db, &made.id).unwrap().unwrap();
    assert_eq!(linked.transcript_id.as_deref(), Some("row-1"));
    assert_eq!(note::segments(&db, &made.id).unwrap(), lines);

    history::set_insert_outcome(&db, "row-1", "pasted").unwrap();
    let row = history::get(&db, "row-1").unwrap().unwrap();
    assert_eq!(row.insert_outcome.as_deref(), Some("pasted"));
}

fn segment(idx: i64, text: &str) -> Segment {
    Segment {
        idx,
        start_ms: idx * 1_000,
        end_ms: idx * 1_000 + 900,
        text: text.into(),
    }
}

#[test]
fn a_short_search_finds_a_note_written_with_the_other_kind_of_letters() {
    for (text, query) in [
        ("ёлка", "е\u{308}л"),
        ("άβγ", "α\u{301}β"),
        ("е\u{308}лка", "ёл"),
        ("か\u{3099}っこう", "がっ"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let db = open(tmp.path());
        add(&db, Kind::Note, text, 1);
        assert_eq!(titles(&db, query).len(), 1, "{query}");
    }
}
