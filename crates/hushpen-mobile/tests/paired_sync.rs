//! Public phone bindings and the desktop store, each with its own identity,
//! meet only through the production host on loopback.

use hushpen_core::notes::{Kind, structure};
use hushpen_core::protocol::{FrameKind, read_frame, write_frame};
use hushpen_core::remote::UnloadRule;
use hushpen_core::sync::relay::{Outcome, Reply, Request, round};
use hushpen_core::sync::{GroupKey, group, span};
use hushpen_host::{Workers, serve_session};
use hushpen_mobile::{History, NewHistoryEntry, RemoteClient, SyncNote, SyncPhase, SyncReport};
use hushpen_remote::sync::RelayClient;
use hushpen_remote::{Identity, PairOffer, RemoteStream, Resolver};
use hushpen_store::db::Database;
use hushpen_store::history::{self, Row, Segment};
use hushpen_store::note::{self, Note};
use hushpen_store::sync::{self, Device};
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_secs(5);

struct Host {
    listener: TcpListener,
    server: Identity,
    phone_pin: [u8; 32],
    desktop: Identity,
    workers: Arc<Workers>,
    data: tempfile::TempDir,
}

impl Host {
    fn pair(phone: &RemoteClient) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Identity::generate().unwrap();
        let address = listener.local_addr().unwrap();
        let expires = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 90;
        let mut offer = PairOffer::new(
            address.ip().to_string(),
            address.port(),
            server.public(),
            expires,
        )
        .unwrap();
        offer.open_window("Relay").unwrap();
        let qr = offer.qr_payload();
        let phone_pin = thread::scope(|scope| {
            let peer = scope.spawn(|| {
                let socket = listener.accept().unwrap().0;
                RemoteStream::accept(socket, &server, &[], Some(&mut offer), TIMEOUT)
                    .unwrap()
                    .peer_key
            });
            phone.pair_qr(qr, String::new()).unwrap();
            peer.join().unwrap()
        });
        let data = tempfile::tempdir().unwrap();
        let missing = data.path().join("missing");
        let workers = Workers::start(missing.clone(), missing, &data.path().join("logs")).unwrap();
        Self {
            listener,
            server,
            phone_pin,
            desktop: Identity::generate().unwrap(),
            workers,
            data,
        }
    }

    // One connection per round. Join the host before examining its files.
    fn serve(&self, pin: [u8; 32]) -> thread::JoinHandle<()> {
        let listener = self.listener.try_clone().unwrap();
        let server = Identity::from_private(self.server.private()).unwrap();
        let root = self.data.path().to_owned();
        let workers = self.workers.clone();
        thread::spawn(move || {
            let socket = listener.accept().unwrap().0;
            let session = RemoteStream::accept(socket, &server, &[pin], None, TIMEOUT).unwrap();
            serve_session(session.stream, workers, &root, UnloadRule::KeepLoaded).unwrap();
        })
    }

    fn phone(&self, phone: &RemoteClient, history: &Arc<History>) -> SyncReport {
        let server = self.serve(self.phone_pin);
        let report = phone
            .sync_with(phone.desktops()[0].id.clone(), history.clone())
            .unwrap();
        server.join().unwrap();
        report
    }

    fn connect(&self) -> RemoteStream {
        RemoteStream::connect(
            self.listener.local_addr().unwrap(),
            &self.desktop,
            self.server.public(),
            None,
            TIMEOUT,
            &Resolver::default(),
        )
        .unwrap()
        .stream
    }

    fn desktop(&self, db: &Database, key: &GroupKey) -> Outcome {
        let server = self.serve(self.desktop.public());
        let mut relay = RelayClient::open(self.connect(), key).unwrap();
        let outcome = round(&mut Device::new(db, key), &mut relay).unwrap();
        drop(relay);
        server.join().unwrap();
        outcome
    }

    // Forward the real session up to the exact frame lost on the network.
    fn interrupt(&self, fault: Fault) {
        let socket = self.listener.accept().unwrap().0;
        let mut phone =
            RemoteStream::accept(socket, &self.server, &[self.phone_pin], None, TIMEOUT)
                .unwrap()
                .stream;
        let server = self.serve(self.desktop.public());
        let mut host = self.connect();
        let forward = |from: &mut RemoteStream, to: &mut RemoteStream| {
            let frame = read_frame(from).unwrap().unwrap();
            write_frame(to, frame.kind, &frame.payload).unwrap();
        };
        forward(&mut phone, &mut host); // worker
        forward(&mut host, &mut phone); // Ready
        forward(&mut phone, &mut host); // List
        forward(&mut host, &mut phone); // Streams, already up to date
        let push = read_frame(&mut phone).unwrap().unwrap();
        assert!(matches!(
            serde_json::from_slice::<Request>(&push.payload).unwrap(),
            Request::Push { .. }
        ));
        let page = read_frame(&mut phone).unwrap().unwrap();
        assert_eq!(page.kind, FrameKind::Binary);
        if matches!(fault, Fault::Stored) {
            write_frame(&mut host, push.kind, &push.payload).unwrap();
            write_frame(&mut host, page.kind, &page.payload).unwrap();
            let stored = read_frame(&mut host).unwrap().unwrap();
            assert_eq!(
                serde_json::from_slice::<Reply>(&stored.payload).unwrap(),
                Reply::Stored
            );
        }
        drop(phone);
        drop(host);
        server.join().unwrap();
    }

    fn pages(&self, key: &GroupKey, source: &str) -> Vec<PathBuf> {
        let folder = self
            .data
            .path()
            .join("sync")
            .join(group(&key.access()).unwrap())
            .join(source);
        let mut pages: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        pages.sort();
        pages
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.workers.shutdown();
    }
}

#[test]
fn interrupted_phone_edit_respects_desktop_delete() {
    interrupted_edit("phone", "body", DesktopEdit::Delete, None);
}

#[test]
fn interrupted_phone_edit_keeps_desktop_title() {
    interrupted_edit(
        "title",
        "phone",
        DesktopEdit::Title("desktop"),
        Some(("desktop", "phone")),
    );
}

#[test]
fn interrupted_phone_edit_keeps_desktop_body() {
    interrupted_edit(
        "phone",
        "body",
        DesktopEdit::Body("desktop"),
        Some(("phone", "desktop")),
    );
}

#[test]
fn interrupted_phone_edit_avoids_empty_note_after_opposite_clears() {
    interrupted_edit("", "body", DesktopEdit::Body(""), Some(("title", "")));
}

#[test]
fn interrupted_phone_edit_uploads_both_offline_fields() {
    interrupted_edit(
        "offline",
        "changed",
        DesktopEdit::Unchanged,
        Some(("offline", "changed")),
    );
}

enum DesktopEdit {
    Delete,
    Title(&'static str),
    Body(&'static str),
    Unchanged,
}

#[derive(Clone, Copy)]
enum Fault {
    Push,
    Stored,
    Legacy,
}

macro_rules! relay_cases {
    ($module:ident, $fault:expr) => {
        mod $module {
            use super::*;

            #[test]
            fn desktop_title() {
                relay_retry($fault, DesktopEdit::Title("desktop"));
            }

            #[test]
            fn desktop_body() {
                relay_retry($fault, DesktopEdit::Body("desktop"));
            }

            #[test]
            fn desktop_delete() {
                relay_retry($fault, DesktopEdit::Delete);
            }
        }
    };
}

relay_cases!(relay_lost_push, Fault::Push);
relay_cases!(relay_lost_stored, Fault::Stored);
relay_cases!(relay_legacy_stamp, Fault::Legacy);

// ee58eb5a imported revision 1 (local clock 2), then stamped the whole edit at 3.
// Write that old disk format directly so future save/export code cannot add intent.
fn legacy_edit(data: &str, edit: &SyncNote, phone: &str, desktop: &str) {
    let db = Database::open(&PathBuf::from(data).join("history/history.db")).unwrap();
    let tx = db.connection().unchecked_transaction().unwrap();
    let state = serde_json::json!({
        "id": phone, "clock": 3, "received": { (desktop): 1 },
        "winners": { "Note": { (edit.id.clone()): {
            "stamp": { "time": 3, "deleted": false, "origin": phone }, "revision": 3
        }}}
    });
    tx.execute_batch("DROP TABLE IF EXISTS sync_note_edit")
        .unwrap();
    assert_eq!(
        tx.execute(
            "UPDATE note SET title=?1, body=?2, updated_at=2 WHERE id=?3",
            [&edit.title, &edit.body, &edit.id]
        )
        .unwrap(),
        1
    );
    tx.execute("DELETE FROM sync_pending", []).unwrap();
    assert_eq!(
        tx.execute(
            "UPDATE sync_state SET metadata=?1 WHERE singleton=1",
            [serde_json::to_vec(&state).unwrap()]
        )
        .unwrap(),
        1
    );
    tx.commit().unwrap();
}

fn relay_retry(fault: Fault, change: DesktopEdit) {
    const CHILD: &str = "HUSHPEN_TEST_RELAY_RETRY";
    if let Ok(data) = std::env::var(CHILD) {
        let phone = RemoteClient::new(data.clone()).unwrap();
        let history = History::new(data).unwrap();
        let status = phone.sync_now(history, None).unwrap();
        assert_eq!(status, phone.sync_status().unwrap());
        assert_eq!(status.phase, SyncPhase::Offline);
        assert!(status.can_retry && status.report.is_none());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("phone").to_str().unwrap().to_owned();
    let path = dir.path().join("desktop.db");
    let db = Database::open(&path).unwrap();
    let phone = RemoteClient::new(data.clone()).unwrap();
    let history = History::new(data.clone()).unwrap();
    let host = Host::pair(&phone);
    let key = GroupKey::generate().unwrap();
    phone.start_sync(Some(key.code())).unwrap();
    let mut item = Note::new(structure(Kind::Note, "body"), "spoken", "notes", 1);
    item.title = "title".into();
    item.body = "body".into();
    note::save(&db, &item, &[]).unwrap();
    assert_eq!(host.desktop(&db, &key).sent, 1);
    assert_eq!(host.phone(&phone, &history).received, 1);
    let source = history.sync_id().unwrap();
    let mut edit = history.sync_notes().unwrap().pop().unwrap();
    edit.updated_ms = 2;
    if matches!(change, DesktopEdit::Title(_)) {
        edit.body = "phone".into();
    } else {
        edit.title = "phone".into();
    }
    if matches!(fault, Fault::Legacy) {
        legacy_edit(&data, &edit, &source, &sync::id(&db).unwrap());
    } else {
        history.sync_save_note(edit.clone()).unwrap();
    }
    drop(history);
    drop(phone);
    if !matches!(fault, Fault::Legacy) {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", thread::current().name().unwrap()])
            .env(CHILD, &data)
            .spawn()
            .unwrap();
        host.interrupt(fault);
        assert!(child.wait().unwrap().success());
    }
    // Without field intent the old row belongs in recovery, not over the desktop edit.
    let legacy = matches!(fault, Fault::Legacy);
    let expected = match change {
        DesktopEdit::Title(value) => {
            note::rename(&db, &item.id, value, 3).unwrap();
            Some((value, if legacy { "body" } else { "phone" }))
        }
        DesktopEdit::Body(value) => {
            db.connection()
                .execute(
                    "UPDATE note SET body=?1, updated_at=3 WHERE id=?2",
                    [value, &item.id],
                )
                .unwrap();
            Some((if legacy { "title" } else { "phone" }, value))
        }
        DesktopEdit::Delete => {
            note::delete(&db, &item.id).unwrap();
            None
        }
        DesktopEdit::Unchanged => unreachable!(),
    };
    let first = host.desktop(&db, &key);
    assert_eq!(first.rejected, 0);
    let before_retry = note::get(&db, &item.id).unwrap();
    let phone = RemoteClient::new(data.clone()).unwrap();
    let history = History::new(data.clone()).unwrap();
    assert_eq!(
        history.sync_notes().unwrap().as_slice(),
        std::slice::from_ref(&edit)
    );
    assert_eq!(host.phone(&phone, &history).rejected, 0);
    let after_retry = history.sync_notes().unwrap();
    assert_eq!(host.desktop(&db, &key).rejected, 0);
    assert_eq!(host.phone(&phone, &history).rejected, 0);
    let check = |db: &Database, history: &History| {
        let mobile = history.sync_notes().unwrap();
        let desktop = note::get(db, &item.id).unwrap();
        let fields = |n: &Note| (n.title.clone(), n.body.clone());
        let actual = mobile
            .iter()
            .find(|n| n.id == item.id)
            .map(|n| (n.title.clone(), n.body.clone()));
        let wanted = expected.map(|(t, b)| (t.to_owned(), b.to_owned()));
        assert_eq!(
            (actual, desktop.as_ref().map(fields)),
            (wanted.clone(), wanted),
            "desktop before phone retry: {:?}",
            before_retry.as_ref().map(fields)
        );
        if legacy {
            assert!(
                mobile
                    .iter()
                    .any(|n| n.id != item.id && n.title == edit.title && n.body == edit.body),
                "missing recovery copy of the legacy edit"
            );
        }
    };
    check(&db, &history);
    assert_eq!(
        after_retry
            .iter()
            .find(|n| n.id == item.id)
            .map(|n| (n.title.as_str(), n.body.as_str())),
        expected,
        "phone reported success before reconciling the desktop change"
    );
    match change {
        DesktopEdit::Title(t) => assert_eq!(before_retry.as_ref().unwrap().title, t),
        DesktopEdit::Body(b) => assert_eq!(before_retry.as_ref().unwrap().body, b),
        DesktopEdit::Delete => assert!(before_retry.is_none()),
        DesktopEdit::Unchanged => unreachable!(),
    }
    drop((phone, history, db));
    let db = Database::open(&path).unwrap();
    let phone = RemoteClient::new(data.clone()).unwrap();
    let history = History::new(data).unwrap();
    check(&db, &history);
    assert_eq!(host.desktop(&db, &key), Outcome::default());
    assert_eq!(host.phone(&phone, &history), SyncReport::default());
    check(&db, &history);
}

fn interrupted_edit(
    title: &str,
    body: &str,
    desktop_edit: DesktopEdit,
    expected: Option<(&str, &str)>,
) {
    // Run the save in a separate process so no phone state can survive in memory.
    const CHILD: &str = "HUSHPEN_TEST_PHONE_EDIT_DIR";
    if let Ok(data) = std::env::var(CHILD) {
        let history = History::new(data).unwrap();
        let mut edit = history.sync_notes().unwrap().pop().unwrap();
        edit.title = title.into();
        edit.updated_ms = 2;
        history.sync_save_note(edit.clone()).unwrap();
        edit.body = body.into();
        history.sync_save_note(edit).unwrap();
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("phone").to_str().unwrap().to_owned();
    let phone = RemoteClient::new(data.clone()).unwrap();
    let history = History::new(data.clone()).unwrap();
    let host = Host::pair(&phone);
    let db = Database::open(&dir.path().join("desktop.db")).unwrap();
    let key = GroupKey::generate().unwrap();
    phone.start_sync(Some(key.code())).unwrap();
    let mut note = Note::new(structure(Kind::Note, "body"), "spoken", "notes", 1);
    note.title = "title".into();
    note.body = "body".into();
    note::save(&db, &note, &[]).unwrap();
    assert_eq!(host.desktop(&db, &key).sent, 1);
    assert_eq!(host.phone(&phone, &history).received, 1);
    drop(history);
    drop(phone);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", thread::current().name().unwrap()])
        .env(CHILD, &data)
        .status()
        .unwrap();
    assert!(status.success());

    match desktop_edit {
        DesktopEdit::Delete => {
            note::delete(&db, &note.id).unwrap();
        }
        DesktopEdit::Title(value) => note::rename(&db, &note.id, value, 3).unwrap(),
        DesktopEdit::Body(value) => {
            db.connection()
                .execute(
                    "UPDATE note SET body=?1, updated_at=3 WHERE id=?2",
                    [value, &note.id],
                )
                .unwrap();
        }
        DesktopEdit::Unchanged => {}
    }
    assert_eq!(host.desktop(&db, &key).rejected, 0);
    let phone = RemoteClient::new(data.clone()).unwrap();
    let history = History::new(data).unwrap();
    let offline = history.sync_notes().unwrap().pop().unwrap();
    assert_eq!(
        (offline.title.as_str(), offline.body.as_str()),
        (title, body)
    );
    assert_eq!(host.phone(&phone, &history).rejected, 0);
    assert_eq!(host.desktop(&db, &key).rejected, 0);
    let mobile = history.sync_notes().unwrap();
    let desktop = note::get(&db, &note.id).unwrap();
    assert_eq!(
        (
            mobile.first().map(|n| (n.title.as_str(), n.body.as_str())),
            desktop
                .as_ref()
                .map(|n| (n.title.as_str(), n.body.as_str())),
        ),
        (expected, expected)
    );
}

#[test]
fn reversed_pages_reconcile_both_collections_and_replay_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let open = || History::new(dir.path().join("phone").to_str().unwrap().into()).unwrap();
    let phone = open();
    let db = Database::open(&dir.path().join("desktop.db")).unwrap();
    let key = GroupKey::generate().unwrap().secret();
    let source = sync::id(&db).unwrap();
    let mut item = Note::new(structure(Kind::Note, "First"), "original", "notes", 1);
    item.id = "shared".into();
    note::save(&db, &item, &[]).unwrap();
    history::save(
        &db,
        &Row {
            id: item.id.clone(),
            kind: "dictation".into(),
            status: "completed".into(),
            final_text: Some("first".into()),
            ..Row::default()
        },
        &[],
    )
    .unwrap();
    let first = sync::export(&db, &key, None).unwrap();
    let next = |page: &[u8]| sync::export(&db, &key, Some(&span(&key, page).unwrap().1)).unwrap();
    note::rename(&db, &item.id, "Second", 2).unwrap();
    history::set_final_text(&db, &item.id, "second").unwrap();
    let edit = next(&first);
    note::delete(&db, &item.id).unwrap();
    history::delete(&db, &item.id).unwrap();
    let delete = next(&edit);
    let gap = vec![first.clone(), delete.clone()];
    assert!(phone.sync_reconcile(key.to_vec(), gap).is_err());
    assert!(phone.sync_cursor(source.clone()).unwrap().is_none());
    assert!(phone.sync_notes().unwrap().is_empty());
    assert!(phone.last_text().unwrap().is_none());
    let mut corrupt = delete.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    let damaged = vec![first.clone(), edit.clone(), corrupt];
    assert!(phone.sync_reconcile(key.to_vec(), damaged).is_err());
    assert!(phone.sync_cursor(source.clone()).unwrap().is_none());
    let edits = vec![edit.clone(), first.clone(), edit.clone()];
    assert_eq!(phone.sync_reconcile(key.to_vec(), edits).unwrap(), 2);
    assert_eq!(phone.sync_notes().unwrap()[0].title, "Second");
    assert_eq!(phone.last_text().unwrap().unwrap(), "second");
    let all = vec![delete, edit, first];
    assert_eq!(phone.sync_reconcile(key.to_vec(), all.clone()).unwrap(), 2);
    drop(phone);
    let phone = open();
    assert_eq!(phone.sync_reconcile(key.to_vec(), all).unwrap(), 0);
    assert_eq!(phone.sync_cursor(source).unwrap().unwrap().revision, 6);
    assert!(phone.sync_notes().unwrap().is_empty());
    assert!(phone.last_text().unwrap().is_none());
}

#[test]
fn phone_and_desktop_exchange_notes_history_edits_and_deletions() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("phone").to_str().unwrap().to_owned();
    let phone = RemoteClient::new(data.clone()).unwrap();
    let history = History::new(data.clone()).unwrap();
    let host = Host::pair(&phone);
    let db = Database::open(&dir.path().join("desktop.db")).unwrap();
    let key = GroupKey::generate().unwrap();
    phone.start_sync(Some(key.code())).unwrap();
    let id = history
        .save(NewHistoryEntry {
            created_ms: 1000,
            spoken_ms: 400,
            took_ms: 51,
            raw_text: "mobile original".into(),
            text: "mobile dictation".into(),
            model_id: "base".into(),
            language: "en".into(),
            cleanup: "used".into(),
        })
        .unwrap();
    history
        .sync_save_note(SyncNote {
            id: "mobile-note".into(),
            title: "Mobile title".into(),
            body: "mobile body".into(),
            created_ms: 1000,
            updated_ms: 1000,
        })
        .unwrap();
    let mut desktop = Note::new(
        structure(Kind::Todo, "Call Sam."),
        "desktop original",
        "notes",
        2,
    );
    desktop.id = "desktop-note".into();
    let lines = [Segment {
        idx: 0,
        start_ms: 0,
        end_ms: 25,
        text: "spoken line".into(),
    }];
    note::save(&db, &desktop, &lines).unwrap();
    history::save(
        &db,
        &Row {
            id: "desktop-row".into(),
            kind: "dictation".into(),
            status: "completed".into(),
            final_text: Some("desktop dictation".into()),
            audio_path: Some("audio/private.wav".into()),
            ..Row::default()
        },
        &lines,
    )
    .unwrap();

    // Reopen to use the persisted identity, pairing and sync key.
    drop(phone);
    let phone = RemoteClient::new(data.clone()).unwrap();
    assert_eq!(host.phone(&phone, &history).sent, 1);
    assert_eq!(host.desktop(&db, &key).received, 2);
    assert_eq!(
        note::get(&db, "mobile-note").unwrap().unwrap().body,
        "mobile body"
    );
    let row = history::get(&db, &id).unwrap().unwrap();
    assert_eq!(row.final_text.as_deref(), Some("mobile dictation"));
    assert_eq!(row.raw_text.as_deref(), Some("mobile original"));
    assert_eq!(host.phone(&phone, &history).received, 2);
    assert_eq!(
        history.get("desktop-row".into()).unwrap().unwrap().text,
        "desktop dictation"
    );
    let mobile_db = Database::open(&dir.path().join("phone/history/history.db")).unwrap();
    assert!(
        history::get(&mobile_db, "desktop-row")
            .unwrap()
            .unwrap()
            .audio_path
            .is_none()
    );
    assert_eq!(history::segments(&mobile_db, "desktop-row").unwrap(), lines);
    for source in [history.sync_id().unwrap(), sync::id(&db).unwrap()] {
        let pages = host.pages(&key, &source);
        assert!(!pages.is_empty());
        for page in pages {
            let bytes = fs::read(page).unwrap();
            assert_eq!(span(&key.secret(), &bytes).unwrap().1.source, source);
            assert!(span(&GroupKey::generate().unwrap().secret(), &bytes).is_err());
            for private in [
                "mobile body",
                "mobile dictation",
                "mobile original",
                "desktop original",
                "desktop dictation",
                "private.wav",
                "spoken line",
                "mobile-note",
                &key.code(),
            ] {
                assert!(
                    !bytes
                        .windows(private.len())
                        .any(|w| w == private.as_bytes())
                );
            }
        }
    }

    let mut edit = history
        .sync_notes()
        .unwrap()
        .into_iter()
        .find(|n| n.id == desktop.id)
        .unwrap();
    edit.body = "edited on phone".into();
    edit.updated_ms += 1;
    history.sync_save_note(edit).unwrap();
    history.delete("desktop-row".into()).unwrap();
    note::rename(&db, "mobile-note", "edited on desktop", 2000).unwrap();
    history::delete(&db, &id).unwrap();
    host.phone(&phone, &history);
    assert_eq!(host.desktop(&db, &key).received, 2);
    assert_eq!(host.phone(&phone, &history).received, 2);
    let changed = note::get(&db, &desktop.id).unwrap().unwrap();
    assert_eq!(changed.body, "edited on phone");
    assert_eq!(changed.spoken, desktop.spoken);
    assert_eq!(changed.items, desktop.items);
    assert_eq!(note::segments(&db, &desktop.id).unwrap(), lines);
    assert!(
        history
            .sync_notes()
            .unwrap()
            .iter()
            .any(|n| n.title == "edited on desktop")
    );
    assert_eq!(history::count(&db).unwrap(), 0);
    assert!(history.get(id).unwrap().is_none());
    history.sync_delete_note(desktop.id.clone()).unwrap();
    note::delete(&db, "mobile-note").unwrap();
    host.phone(&phone, &history);
    host.desktop(&db, &key);
    host.phone(&phone, &history);
    assert!(history.sync_notes().unwrap().is_empty());
    assert!(note::list(&db, "", 10).unwrap().is_empty());
    assert_eq!(host.desktop(&db, &key), Outcome::default());
    let reopened = History::new(data).unwrap();
    assert_eq!(host.phone(&phone, &reopened), SyncReport::default());
    phone.stop_sync().unwrap();
    assert_eq!(phone.desktops().len(), 1);
}

#[test]
fn phone_rejects_a_damaged_page_and_resumes_from_the_last_good_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("phone").to_str().unwrap().to_owned();
    let phone = RemoteClient::new(data.clone()).unwrap();
    let history = History::new(data).unwrap();
    let host = Host::pair(&phone);
    phone.start_sync(None).unwrap();
    let key = GroupKey::parse(&phone.sync_code().unwrap().unwrap()).unwrap();
    let db = Database::open(&dir.path().join("desktop.db")).unwrap();
    for index in 0..129 {
        let mut note = Note::new(
            structure(Kind::Note, "Private"),
            "private text",
            "notes",
            index,
        );
        note.id = format!("note-{index}");
        note::save(&db, &note, &[]).unwrap();
    }
    assert_eq!(host.desktop(&db, &key).sent, 2);
    let source = sync::id(&db).unwrap();
    let pages = host.pages(&key, &source);
    let page = fs::read(&pages[1]).unwrap();
    let mut damaged = page.clone();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&pages[1], damaged).unwrap();
    let tap = || {
        let server = host.serve(host.phone_pin);
        let status = phone.sync_now(history.clone(), None).unwrap();
        server.join().unwrap();
        assert_eq!(phone.sync_status().unwrap(), status);
        status
    };
    let partial = tap();
    assert_eq!(partial.phase, SyncPhase::Partial);
    assert!(partial.can_retry);
    let report = partial.report.unwrap();
    assert_eq!((report.received, report.rejected), (128, 1));
    assert_eq!(
        history
            .sync_cursor(source.clone())
            .unwrap()
            .unwrap()
            .revision,
        128
    );
    fs::write(&pages[1], page).unwrap();
    let success = tap();
    assert_eq!(success.phase, SyncPhase::Synced);
    assert!(!success.can_retry);
    let report = success.report.unwrap();
    assert_eq!((report.received, report.rejected), (1, 0));
    assert_eq!(history.sync_notes().unwrap().len(), 129);
    assert_eq!(history.sync_cursor(source).unwrap().unwrap().revision, 129);
}
