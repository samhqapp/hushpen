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
fn what_ran_for_a_dictation_stays_on_its_computer() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&tmp.path().join(name)).unwrap();
    let (a, b) = (open("a"), open("b"));
    seed(&a);
    let facts = Some(history::Facts {
        app_version: Some("2.8.0".into()),
        ..Default::default()
    });
    let row = Row {
        id: "measured".into(),
        kind: "dictation".into(),
        status: "completed".into(),
        final_text: Some("Call Ana".into()),
        facts: facts.clone(),
        ..Row::default()
    };
    history::save(&a, &row, &[]).unwrap();
    pull(&b, &a);
    let there = history::get(&b, "measured").unwrap().unwrap();
    assert_eq!(there.final_text.as_deref(), Some("Call Ana"));
    assert_eq!(there.facts, None);
    pull(&a, &b);
    let here = history::get(&a, "measured").unwrap().unwrap();
    assert_eq!(here.facts, facts, "and the way back does not clear them");
}

#[test]
fn concurrent_note_fields_survive_reversed_batches_and_later_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&tmp.path().join(name)).unwrap();
    let (a, b) = (open("a"), open("b"));
    seed(&a);
    pull(&b, &a);
    note::rename(&a, "shared", "new title", 3).unwrap();
    note::set_done(&a, "shared", 0, true, 4).unwrap();
    let tx = b.connection().unchecked_transaction().unwrap();
    sync::stage_note_edit(&tx, "shared", false, true).unwrap();
    tx.execute("UPDATE note SET body='new body', updated_at=2", [])
        .unwrap();
    tx.commit().unwrap();
    let mut pages = [
        sync::export(&a, KEY, None).unwrap(),
        sync::export(&b, KEY, None).unwrap(),
    ];
    for name in ["c", "d"] {
        let receiver = open(name);
        assert_eq!(sync::reconcile(&receiver, KEY, &pages).unwrap().changed, 2);
        let row = note::get(&receiver, "shared").unwrap().unwrap();
        assert_eq!(
            (row.title.as_str(), row.body.as_str()),
            ("new title", "new body")
        );
        assert_eq!(row.updated_at, 4);
        assert!(row.items[0].done);
        assert_eq!(
            note::segments(&receiver, "shared").unwrap(),
            note::segments(&a, "shared").unwrap()
        );
        assert_eq!(sync::reconcile(&receiver, KEY, &pages).unwrap().changed, 0);
        pages.reverse();
    }
    let c = open("c");
    note::rename(&c, "shared", "later", 5).unwrap();
    pull(&a, &c);
    pull(&b, &a);
    let row = note::get(&b, "shared").unwrap().unwrap();
    assert_eq!(
        (row.title.as_str(), row.body.as_str()),
        ("later", "new body")
    );
}

#[test]
fn opposite_phone_clears_choose_one_nonempty_version_on_both_receivers() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&tmp.path().join(name)).unwrap();
    let (a, b) = (open("a"), open("b"));
    seed(&a);
    pull(&b, &a);
    for (db, title) in [(&a, true), (&b, false)] {
        let tx = db.connection().unchecked_transaction().unwrap();
        sync::stage_note_edit(&tx, "shared", title, !title).unwrap();
        tx.execute(
            if title {
                "UPDATE note SET title=''"
            } else {
                "UPDATE note SET body=''"
            },
            [],
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let left = sync::export(&a, KEY, None).unwrap();
    let right = sync::export(&b, KEY, None).unwrap();
    sync::apply(&b, KEY, &left).unwrap();
    sync::apply(&a, KEY, &right).unwrap();
    let row = note::get(&a, "shared").unwrap().unwrap();
    assert_ne!(row.title.is_empty(), row.body.is_empty());
    assert_eq!(note::get(&b, "shared").unwrap().unwrap(), row);
    assert_eq!(pull(&b, &a), 0);
    assert_eq!(pull(&a, &b), 0);
}

#[test]
fn only_an_explicit_restore_supersedes_a_note_tombstone() {
    let tmp = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&tmp.path().join(name)).unwrap();
    let (a, b) = (open("a"), open("b"));
    seed(&a);
    pull(&b, &a);
    let removed = note::delete(&a, "shared").unwrap().unwrap();
    let tombstone = sync::export(&a, KEY, None).unwrap();
    for title in ["first", "later", "last"] {
        note::rename(&b, "shared", title, 9).unwrap();
        sync::id(&b).unwrap();
    }
    let stale = sync::export(&b, KEY, None).unwrap();
    sync::apply(&a, KEY, &stale).unwrap();
    sync::apply(&b, KEY, &tombstone).unwrap();
    assert!(note::get(&a, "shared").unwrap().is_none());
    assert!(note::get(&b, "shared").unwrap().is_none());
    note::restore(&a, &removed).unwrap();
    pull(&b, &a);
    sync::apply(&b, KEY, &tombstone).unwrap();
    sync::apply(&a, KEY, &stale).unwrap();
    for db in [&a, &b] {
        assert_eq!(
            note::get(db, "shared").unwrap().as_ref(),
            Some(&removed.note)
        );
    }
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
fn reordered_relay_delete_and_undo_preserve_the_local_recording() {
    use hushpen_core::sync::GroupKey;
    use hushpen_core::sync::relay::{Memory, round};
    use sync::Device;

    let tmp = tempfile::tempdir().unwrap();
    let a = Database::open(&tmp.path().join("a")).unwrap();
    let b = Database::open(&tmp.path().join("b")).unwrap();
    let key = GroupKey::generate().unwrap();
    let mut relay = Memory::default();
    seed(&a);
    let mut receiver = Device::new(&a, &key);
    let mut editor = Device::new(&b, &key);
    round(&mut receiver, &mut relay).unwrap();
    round(&mut editor, &mut relay).unwrap();
    let deleted = history::delete(&b, "shared").unwrap().unwrap();
    round(&mut editor, &mut relay).unwrap();
    history::restore(&b, &deleted).unwrap();
    history::set_final_text(&b, "shared", "restored").unwrap();
    round(&mut editor, &mut relay).unwrap();

    let source = sync::id(&b).unwrap();
    relay.batch = Some(0);
    assert_eq!(round(&mut receiver, &mut relay).unwrap().rejected, 1);
    assert!(sync::cursor(&a, &source).unwrap().is_none());
    relay.batch = None;
    let pages = relay.pages(&source);
    assert_eq!(pages.len(), 3);
    let (head, tail) = pages.split_at_mut(2);
    std::mem::swap(&mut head[0].1, &mut tail[0].1);
    let result = round(&mut receiver, &mut relay).unwrap();
    assert_eq!((result.received, result.rejected), (1, 0));
    assert!(receiver.removed_audio.is_empty());
    let row = history::get(&a, "shared").unwrap().unwrap();
    assert_eq!(row.audio_path.as_deref(), Some("audio/local.wav"));
    assert_eq!(row.final_text.as_deref(), Some("restored"));
    assert_eq!(round(&mut receiver, &mut relay).unwrap().received, 0);
}

#[test]
fn two_databases_sync_through_a_relay_and_report_recordings_to_remove() {
    use hushpen_core::sync::GroupKey;
    use hushpen_core::sync::relay::{Failure, Local as _, Memory, Outcome, round};
    use sync::Device;

    let tmp = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&tmp.path().join(name)).unwrap();
    let (a, b) = (open("a"), open("b"));
    let key = GroupKey::generate().unwrap();
    let mut relay = Memory::default();
    seed(&a);
    assert_eq!(sync::rows(&a).unwrap(), 2);
    assert_eq!(
        round(&mut Device::new(&a, &key), &mut relay).unwrap().sent,
        1
    );
    assert_eq!(
        round(&mut Device::new(&b, &key), &mut relay).unwrap(),
        Outcome {
            received: 2,
            sent: 1,
            rejected: 0
        }
    );
    assert_eq!(
        note::get(&a, "shared").unwrap(),
        note::get(&b, "shared").unwrap()
    );
    // The row of a command stays on the device that ran it.
    assert!(history::get(&b, "command").unwrap().is_none());

    history::clear(&b).unwrap();
    round(&mut Device::new(&b, &key), &mut relay).unwrap();
    let mut device = Device::new(&a, &key);
    assert_eq!(round(&mut device, &mut relay).unwrap().received, 1);
    assert_eq!(device.removed_audio, ["audio/local.wav"]);
    assert!(history::get(&a, "shared").unwrap().is_none());

    // A page sealed with another key is refused, and a database error is a failure.
    let other = GroupKey::generate().unwrap();
    let (_, sealed) = Device::new(&a, &other).export(0).unwrap();
    let mut device = Device::new(&b, &key);
    assert_eq!(
        device.apply(&sealed).unwrap(),
        hushpen_core::sync::relay::Applied::Rejected
    );
    let (_, page) = Device::new(&a, &key).export(0).unwrap();
    let fresh = open("fresh");
    fresh
        .connection()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_import BEFORE INSERT ON note
         BEGIN SELECT RAISE(ABORT,'disk full'); END;",
        )
        .unwrap();
    let failure = Device::new(&fresh, &key).apply(&page).unwrap_err();
    assert!(matches!(failure, Failure::Local(text) if text.contains("disk full")));
    assert_eq!(
        Device::new(&fresh, &key).received(&sync::id(&a).unwrap()),
        Ok(0)
    );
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

#[test]
fn the_sync_key_is_kept_in_the_secrets_file_until_it_is_removed() {
    use hushpen_core::sync::GroupKey;
    use hushpen_store::secrets::Secrets;
    let tmp = tempfile::tempdir().unwrap();
    let secrets = Secrets::open(tmp.path()).unwrap();
    assert!(secrets.sync_key().is_none());
    let key = GroupKey::generate().unwrap();
    secrets.set_sync_key(Some(&key)).unwrap();
    assert_eq!(secrets.sync_key(), Some(key.clone()));

    // The next start reads the same key, and the other secrets stay beside it.
    secrets.set_hugging_face_token(Some("hf_token")).unwrap();
    let again = Secrets::open(tmp.path()).unwrap();
    assert_eq!(again.sync_key(), Some(key.clone()));
    let file = std::fs::read_to_string(again.path()).unwrap();
    assert!(file.contains(&key.code()));

    // A file edited by hand into something that is no key reads as no key.
    std::fs::write(again.path(), file.replace(&key.code(), "0000-0000")).unwrap();
    assert!(Secrets::open(tmp.path()).unwrap().sync_key().is_none());

    again.set_sync_key(None).unwrap();
    let last = Secrets::open(tmp.path()).unwrap();
    assert!(last.sync_key().is_none());
    assert_eq!(last.hugging_face_token().as_deref(), Some("hf_token"));
    assert!(
        !std::fs::read_to_string(last.path())
            .unwrap()
            .contains(&key.code())
    );
}
