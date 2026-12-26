use hushpen_core::notes::{Kind, structure};
use hushpen_store::{
    db::Database,
    history::{self, Row, Segment},
    note::{self, Note},
    sync,
};

const KEY: &[u8; 32] = &[42; 32];

fn seed(db: &Database) {
    let lines = [Segment {
        idx: 0,
        start_ms: 5,
        end_ms: 100,
        text: "Call Ana".into(),
    }];
    let mut note = Note::new(structure(Kind::Todo, "Call Ana."), "Call Ana", "notes", 1);
    note.id = "shared".into();
    note.tags = vec!["work".into()];
    note.remind_at = Some(555);
    note::save(db, &note, &lines).unwrap();
    let mut row = Row {
        id: "shared".into(),
        kind: "dictation".into(),
        status: "completed".into(),
        raw_text: Some("raw".into()),
        final_text: Some("Call Ana".into()),
        audio_path: Some("audio/local.wav".into()),
        ..Row::default()
    };
    history::save(db, &row, &lines).unwrap();
    row.kind = "command".into();
    row.id = "command".into();
    history::save(db, &row, &[]).unwrap();
}

fn pull(to: &Database, from: &Database) -> usize {
    let cursor = sync::cursor(to, &sync::id(from).unwrap()).unwrap();
    let page = sync::export(from, KEY, cursor.as_ref()).unwrap();
    sync::apply(to, KEY, &page).unwrap().changed
}

#[test]
fn three_peers_converge_after_concurrent_edits_relay_and_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&tmp.path().join(name)).unwrap();
    let (a, b, c) = (open("a"), open("b"), open("c"));
    seed(&a);
    assert_eq!(pull(&b, &a), 2);
    assert_eq!(pull(&c, &b), 2);
    assert_eq!(history::count(&c).unwrap(), 1);
    assert_eq!(
        note::get(&a, "shared").unwrap(),
        note::get(&c, "shared").unwrap()
    );
    assert_eq!(
        note::segments(&a, "shared").unwrap(),
        note::segments(&c, "shared").unwrap()
    );
    assert_eq!(
        history::segments(&a, "shared").unwrap(),
        history::segments(&c, "shared").unwrap()
    );
    assert!(
        history::get(&c, "shared")
            .unwrap()
            .unwrap()
            .audio_path
            .is_none()
    );
    let b_id = sync::id(&b).unwrap();
    let cursor = sync::cursor(&b, &sync::id(&a).unwrap()).unwrap();
    drop(b);
    let b = open("b");
    assert_eq!(sync::id(&b).unwrap(), b_id);
    assert_eq!(sync::cursor(&b, &sync::id(&a).unwrap()).unwrap(), cursor);

    for (db, text) in [(&a, "alpha"), (&b, "bravo"), (&c, "charlie")] {
        note::rename(db, "shared", text, 2).unwrap();
        history::set_final_text(db, "shared", text).unwrap();
    }
    for (to, from) in [(&a, &b), (&b, &c), (&c, &a), (&a, &c), (&b, &a)] {
        pull(to, from);
    }
    for peer in [&b, &c] {
        assert_eq!(
            note::get(peer, "shared").unwrap(),
            note::get(&a, "shared").unwrap()
        );
        assert_eq!(
            history::get(peer, "shared").unwrap().unwrap().final_text,
            history::get(&a, "shared").unwrap().unwrap().final_text
        );
        assert_eq!(pull(peer, &a), 0);
    }
    assert_eq!(
        history::get(&a, "shared")
            .unwrap()
            .unwrap()
            .audio_path
            .as_deref(),
        Some("audio/local.wav")
    );
    note::set_done(&open("b"), "shared", 0, true, 4).unwrap();
    assert_eq!(pull(&a, &b), 1);
    assert_eq!(pull(&c, &a), 1);
    assert!(note::get(&c, "shared").unwrap().unwrap().items[0].done);
}

#[test]
fn clear_and_delete_survive_replay_and_reach_a_new_peer() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&tmp.path().join(name)).unwrap();
    let (a, b) = (open("a"), open("b"));
    seed(&a);
    let old = sync::export(&a, KEY, None).unwrap();
    sync::apply(&b, KEY, &old).unwrap();
    history::clear(&b).unwrap();
    let removed = sync::apply(&a, KEY, &sync::export(&b, KEY, None).unwrap()).unwrap();
    assert_eq!(removed.removed_audio, ["audio/local.wav"]);
    assert!(history::get(&a, "command").unwrap().is_some());
    assert!(note::get(&a, "shared").unwrap().is_some());
    note::delete(&b, "shared").unwrap();
    assert_eq!(pull(&a, &b), 1);
    drop(a);
    let c = open("c");
    assert_eq!(pull(&c, &open("a")), 2);
    assert_eq!(sync::apply(&c, KEY, &old).unwrap().changed, 0);
    assert!(note::get(&c, "shared").unwrap().is_none());
    assert!(history::get(&c, "shared").unwrap().is_none());
}

#[test]
fn authentication_and_sql_failures_leave_rows_and_cursor_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let a = Database::open(&tmp.path().join("a")).unwrap();
    let b = Database::open(&tmp.path().join("b")).unwrap();
    seed(&a);
    let bytes = sync::export(&a, KEY, None).unwrap();
    let source = sync::id(&a).unwrap();
    assert!(sync::apply(&b, &[0; 32], &bytes).is_err());
    assert!(sync::apply(&b, KEY, &bytes[..bytes.len() - 1]).is_err());
    b.connection()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_import BEFORE INSERT ON transcript
         BEGIN SELECT RAISE(ABORT,'disk full'); END;",
        )
        .unwrap();
    assert!(sync::apply(&b, KEY, &bytes).is_err());
    assert!(sync::cursor(&b, &source).unwrap().is_none());
    assert!(note::get(&b, "shared").unwrap().is_none());
    assert_eq!(history::count(&b).unwrap(), 0);
    b.connection()
        .execute_batch("DROP TRIGGER fail_import")
        .unwrap();
    assert_eq!(sync::apply(&b, KEY, &bytes).unwrap().changed, 2);
    assert!(sync::cursor(&b, &source).unwrap().is_some());
}
