//! Run both roles from this binary by default. For a version matrix, build this
//! test against each revision and run each with HUSHPEN_TEST_PHONE_PEER
//! pointing to its counterpart.
//! Set HUSHPEN_TEST_SEED_PEER alone to seed both stores with an old binary,
//! then reopen them with this one before either device edits.

use hushpen_core::notes::{Kind, structure};
use hushpen_core::protocol::{FrameKind, read_frame, write_frame};
use hushpen_core::remote::UnloadRule;
use hushpen_core::sync::GroupKey;
use hushpen_core::sync::relay::{Outcome, Reply, Request, round};
use hushpen_host::{Workers, serve_session};
use hushpen_mobile::{History, RemoteClient, SyncPhase, SyncReport};
use hushpen_remote::sync::RelayClient;
use hushpen_remote::{Identity, PairOffer, RemoteStream, Resolver};
use hushpen_store::db::Database;
use hushpen_store::note::{self, Note};
use hushpen_store::sync::Device;
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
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
    fn pair(data: &str, key: &GroupKey) -> Self {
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
            assert!(
                child(data, "pair")
                    .env("QR", qr)
                    .env("GROUP", key.code())
                    .status()
                    .unwrap()
                    .success()
            );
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

    fn phone(&self, data: &str, op: &str) -> serde_json::Value {
        let server = self.serve(self.phone_pin);
        assert!(child(data, op).status().unwrap().success());
        server.join().unwrap();
        serde_json::from_slice(&fs::read(PathBuf::from(data).join("result")).unwrap()).unwrap()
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
    fn interrupt(&self) {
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
        write_frame(&mut host, push.kind, &push.payload).unwrap();
        write_frame(&mut host, page.kind, &page.payload).unwrap();
        let stored = read_frame(&mut host).unwrap().unwrap();
        assert_eq!(
            serde_json::from_slice::<Reply>(&stored.payload).unwrap(),
            Reply::Stored
        );
        drop(phone);
        drop(host);
        server.join().unwrap();
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.workers.shutdown();
    }
}

fn child(data: &str, op: &str) -> Command {
    let seed = matches!(op, "pair" | "seed")
        .then(|| std::env::var_os("HUSHPEN_TEST_SEED_PEER"))
        .flatten();
    let peer = seed
        .or_else(|| std::env::var_os("HUSHPEN_TEST_PHONE_PEER"))
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_exe().unwrap());
    let mut cmd = Command::new(peer);
    cmd.args(["--exact", "mobile_peer", "--ignored", "--quiet"])
        .env("DATA", data)
        .env("OP", op);
    cmd
}

#[test]
#[ignore]
fn mobile_peer() {
    let data = std::env::var("DATA").unwrap();
    let op = std::env::var("OP").unwrap();
    let phone = RemoteClient::new(data.clone()).unwrap();
    if op == "pair" {
        phone
            .pair_qr(std::env::var("QR").unwrap(), String::new())
            .unwrap();
        phone
            .start_sync(Some(std::env::var("GROUP").unwrap()))
            .unwrap();
        return;
    }
    let history = History::new(data.clone()).unwrap();
    if op.starts_with("title") || op.starts_with("body") {
        let mut edit = history.sync_notes().unwrap().pop().unwrap();
        if op.starts_with("body") {
            edit.body = "phone".into()
        } else {
            edit.title = "phone".into()
        }
        edit.updated_ms = 2;
        history.sync_save_note(edit).unwrap();
    }
    if op.ends_with("lost") {
        let status = phone.sync_now(history, None).unwrap();
        assert_eq!(status.phase, SyncPhase::Offline);
        assert!(status.can_retry && status.report.is_none());
        return;
    }
    let report = phone
        .sync_with(phone.desktops()[0].id.clone(), history.clone())
        .unwrap();
    assert_eq!(report.rejected, 0);
    if op == "idle" {
        assert_eq!(report, SyncReport::default())
    }
    let rows: Vec<_> = history
        .sync_notes()
        .unwrap()
        .into_iter()
        .map(|n| (n.id, n.title, n.body))
        .collect();
    fs::write(
        PathBuf::from(data).join("result"),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
}

fn scenario(change: &str, lost: bool) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("phone").to_str().unwrap().to_owned();
    let key = GroupKey::generate().unwrap();
    let path = dir.path().join("desktop.db");
    let db = Database::open(&path).unwrap();
    let mut item = Note::new(structure(Kind::Note, "body"), "spoken", "notes", 1);
    item.title = "title".into();
    item.body = "body".into();
    note::save(&db, &item, &[]).unwrap();
    let row = |t: &str, b: &str| serde_json::json!([[item.id, t, b]]);
    // The legacy receiver persists only a whole-row stamp. Reuse its actual
    // database as the desktop so the second device also starts without fields.
    let (path, db) = if std::env::var_os("HUSHPEN_TEST_SEED_PEER").is_some() {
        let seed = dir.path().join("seed");
        let source = Host::pair(seed.to_str().unwrap(), &key);
        assert_eq!(source.desktop(&db, &key).sent, 1);
        assert_eq!(
            source.phone(seed.to_str().unwrap(), "seed"),
            row("title", "body")
        );
        let path = seed.join("history/history.db");
        let upgraded = Database::open(&path).unwrap();
        (path, upgraded)
    } else {
        (path, db)
    };
    let host = Host::pair(&data, &key);
    assert_eq!(host.desktop(&db, &key).sent, 1);
    assert_eq!(host.phone(&data, "seed"), row("title", "body"));
    let op = if change == "title" { "body" } else { "title" };
    if lost {
        let mut c = child(&data, &format!("{op}_lost")).spawn().unwrap();
        host.interrupt();
        assert!(c.wait().unwrap().success());
    } else if change != "undo" {
        host.phone(&data, op);
    }
    let mut removed = None;
    let expected = match change {
        "title" => {
            note::rename(&db, &item.id, "desktop", 3).unwrap();
            row("desktop", "phone")
        }
        "body" => {
            db.connection()
                .execute(
                    "UPDATE note SET body='desktop', updated_at=3 WHERE id=?1",
                    [&item.id],
                )
                .unwrap();
            row("phone", "desktop")
        }
        "forward" => row("phone", "body"),
        _ => {
            removed = note::delete(&db, &item.id).unwrap();
            serde_json::json!([])
        }
    };
    let desktop = |db: &Database| {
        serde_json::json!(
            note::list(db, "", 20)
                .unwrap()
                .into_iter()
                .map(|n| (n.id, n.title, n.body))
                .collect::<Vec<_>>()
        )
    };
    assert_eq!(host.desktop(&db, &key).rejected, 0);
    let first = desktop(&db);
    let retry = host.phone(&data, "retry");
    assert_eq!(host.desktop(&db, &key).rejected, 0);
    let again = host.phone(&data, "again");
    drop(db);
    let db = Database::open(&path).unwrap();
    let outcome = host.desktop(&db, &key);
    let idle = host.phone(&data, "idle");
    let after = desktop(&db);
    eprintln!(
        "CASE {change} lost={lost} expected={expected} first={first} retry={retry} again={again} desktop={after} phone={idle} idle={outcome:?}"
    );
    if change == "undo" {
        note::restore(&db, removed.as_ref().unwrap()).unwrap();
        assert_eq!(host.desktop(&db, &key).rejected, 0);
        let restored = host.phone(&data, "restore");
        assert_eq!(host.desktop(&db, &key).rejected, 0);
        let stable = host.phone(&data, "idle");
        eprintln!(
            "UNDO desktop={} phone={restored} stable={stable}",
            desktop(&db)
        );
        assert_eq!(restored, row("title", "body"));
        assert_eq!(stable, restored);
        assert_eq!(desktop(&db), restored);
    }
    if change == "forward" {
        let fresh = dir.path().join("fresh").to_str().unwrap().to_owned();
        let other = Host::pair(&fresh, &key);
        assert_eq!(other.desktop(&db, &key).sent, 1);
        let forwarded = other.phone(&fresh, "seed");
        eprintln!("FORWARD {forwarded}");
        assert_eq!(forwarded, expected);
    }
    assert_eq!(outcome, Outcome::default());
    if change == "delete" {
        let present =
            |rows: &serde_json::Value| rows.as_array().unwrap().iter().any(|r| r[0] == item.id);
        let states = [&first, &retry, &again, &after, &idle].map(present);
        eprintln!("ORIGINAL {} present={states:?}", item.id);
        assert_eq!(states, [false; 5], "deleted ID survived without undo");
        assert_eq!(first, after);
        assert_eq!(retry, idle);
        return;
    }
    assert_eq!(first, expected);
    assert_eq!(retry, expected);
    assert_eq!(again, expected);
    assert_eq!(after, expected);
    assert_eq!(idle, expected);
}
#[test]
fn title() {
    scenario("title", false)
}
#[test]
fn body() {
    scenario("body", false)
}
#[test]
fn delete() {
    scenario("delete", false)
}
#[test]
fn title_lost() {
    scenario("title", true)
}
#[test]
fn body_lost() {
    scenario("body", true)
}
#[test]
fn delete_lost() {
    scenario("delete", true)
}
#[test]
fn undo() {
    scenario("undo", false)
}
#[test]
fn forward() {
    scenario("forward", false)
}
