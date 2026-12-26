use super::*;
use crate::{Workers, serve_session};
use hushpen_core::notes::{Kind, structure};
use hushpen_core::remote::UnloadRule;
use hushpen_core::sync::GroupKey;
use hushpen_core::sync::relay::{Failure, Outcome, Relay as _, round};
use hushpen_remote::sync::RelayClient;
use hushpen_remote::{Identity, Resolver, WorkerKind, read_worker};
use hushpen_store::db::Database;
use hushpen_store::history::{self, Row, Segment};
use hushpen_store::note::{self, Note};
use hushpen_store::sync::Device;
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;

const A: &str = "0000000000000000000000000000000a";
const B: &str = "0000000000000000000000000000000b";

fn span(after: u64, through: u64) -> Span {
    Span { after, through }
}

fn push(
    root: &Path,
    limits: &Limits,
    key: &GroupKey,
    source: &str,
    span: Span,
    page: &[u8],
) -> Reply {
    let request = Request::Push {
        access: key.access(),
        source: source.into(),
        span,
        restart: false,
    };
    answer(root, limits, request, Some(page)).0
}

fn restart(
    root: &Path,
    limits: &Limits,
    key: &GroupKey,
    source: &str,
    span: Span,
    page: &[u8],
) -> Reply {
    let request = Request::Push {
        access: key.access(),
        source: source.into(),
        span,
        restart: true,
    };
    answer(root, limits, request, Some(page)).0
}

fn list(root: &Path, limits: &Limits, key: &GroupKey) -> Vec<Stream> {
    let request = Request::List {
        access: key.access(),
    };
    match answer(root, limits, request, None).0 {
        Reply::Streams { streams } => streams,
        other => panic!("{other:?}"),
    }
}

fn pull(root: &Path, key: &GroupKey, source: &str, after: u64) -> (Vec<Span>, Vec<Vec<u8>>) {
    let request = Request::Pull {
        access: key.access(),
        source: source.into(),
        after,
    };
    match answer(root, &Limits::default(), request, None) {
        (Reply::Pages { spans }, pages) => (spans, pages),
        other => panic!("{other:?}"),
    }
}

fn full() -> Reply {
    Reply::Refused {
        reason: Refusal::Full,
    }
}

fn invalid_reply() -> Reply {
    Reply::Refused {
        reason: Refusal::Invalid,
    }
}

#[test]
fn a_stream_is_stored_listed_and_read_from_any_cursor() {
    let root = tempfile::tempdir().unwrap();
    let (root, limits) = (root.path(), Limits::default());
    let key = GroupKey::generate().unwrap();
    assert!(list(root, &limits, &key).is_empty());
    assert_eq!(
        push(root, &limits, &key, A, span(0, 3), b"one"),
        Reply::Stored
    );
    assert_eq!(
        push(root, &limits, &key, A, span(3, 5), b"second"),
        Reply::Stored
    );
    assert_eq!(
        push(root, &limits, &key, B, span(0, 1), b"other"),
        Reply::Stored
    );
    assert_eq!(
        list(root, &limits, &key),
        [
            Stream {
                source: A.into(),
                through: 5,
                pages: 2,
                bytes: 9
            },
            Stream {
                source: B.into(),
                through: 1,
                pages: 1,
                bytes: 5
            }
        ]
    );
    assert_eq!(
        pull(root, &key, A, 0),
        (
            vec![span(0, 3), span(3, 5)],
            vec![b"one".to_vec(), b"second".to_vec()]
        )
    );
    // A cursor inside a page gets that page again; the device drops what it has.
    assert_eq!(pull(root, &key, A, 2).0, [span(0, 3), span(3, 5)]);
    assert_eq!(
        pull(root, &key, A, 3),
        (vec![span(3, 5)], vec![b"second".to_vec()])
    );
    assert_eq!(pull(root, &key, A, 5), (vec![], vec![]));
    assert_eq!(pull(root, &key, A, 99), (vec![], vec![]));

    // Another sync key is another group on the same server.
    let other = GroupKey::generate().unwrap();
    assert!(list(root, &limits, &other).is_empty());
    assert_eq!(pull(root, &other, A, 0), (vec![], vec![]));
    assert_eq!(
        push(root, &limits, &other, A, span(0, 8), b"theirs"),
        Reply::Stored
    );
    assert_eq!(list(root, &limits, &key)[0].through, 5);
}

#[test]
fn a_page_must_continue_its_stream_or_replace_it() {
    let root = tempfile::tempdir().unwrap();
    let (root, limits) = (root.path(), Limits::default());
    let key = GroupKey::generate().unwrap();
    let behind = |through| Reply::Refused {
        reason: Refusal::Behind { through },
    };
    assert_eq!(push(root, &limits, &key, A, span(2, 3), b"x"), behind(0));
    assert_eq!(
        push(root, &limits, &key, A, span(0, 3), b"x"),
        Reply::Stored
    );
    assert_eq!(push(root, &limits, &key, A, span(0, 3), b"x"), behind(3));
    assert_eq!(push(root, &limits, &key, A, span(4, 6), b"x"), behind(3));
    assert_eq!(
        push(root, &limits, &key, A, span(3, 3), b"x"),
        invalid_reply()
    );
    assert_eq!(
        push(root, &limits, &key, A, span(3, 6), b""),
        invalid_reply()
    );
    let page = Request::Push {
        access: key.access(),
        source: A.into(),
        span: span(3, 6),
        restart: false,
    };
    assert_eq!(answer(root, &limits, page, None).0, invalid_reply());
    assert_eq!(
        restart(root, &limits, &key, A, span(1, 2), b"x"),
        invalid_reply()
    );
    assert_eq!(list(root, &limits, &key)[0].pages, 1);

    assert_eq!(
        push(root, &limits, &key, A, span(3, 6), b"y"),
        Reply::Stored
    );
    assert_eq!(
        restart(root, &limits, &key, A, span(0, 4), b"fresh"),
        Reply::Stored
    );
    assert_eq!(
        pull(root, &key, A, 0),
        (vec![span(0, 4)], vec![b"fresh".to_vec()])
    );
    assert_eq!(
        push(root, &limits, &key, A, span(4, 6), b"z"),
        Reply::Stored
    );
    // A device that had read to revision 5 of the old stream gets the new end.
    assert_eq!(pull(root, &key, A, 5).0, [span(4, 6)]);
}

#[test]
fn a_name_that_could_leave_the_folder_is_refused() {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("sync");
    let limits = Limits::default();
    let key = GroupKey::generate().unwrap();
    for source in [
        "",
        "..",
        "../../../../../../../../../../escape",
        "0000000000000000000000000000000A",
        "0000000000000000000000000000000",
        "00000000000000000000000000000/0a",
        "0000000000000000000000000000\\00a",
        "c:000000000000000000000000000000",
    ] {
        assert_eq!(
            push(&root, &limits, &key, source, span(0, 1), b"x"),
            invalid_reply(),
            "{source}"
        );
        let request = Request::Pull {
            access: key.access(),
            source: source.into(),
            after: 0,
        };
        assert_eq!(answer(&root, &limits, request, None).0, invalid_reply());
    }
    for access in ["", "..", &key.access()[..63], &key.access().to_uppercase()] {
        let request = Request::List {
            access: access.into(),
        };
        if access.len() == 64 && access == access.to_lowercase() {
            continue;
        }
        assert_eq!(answer(&root, &limits, request, None).0, invalid_reply());
        let request = Request::Push {
            access: access.into(),
            source: A.into(),
            span: span(0, 1),
            restart: false,
        };
        assert_eq!(
            answer(&root, &limits, request, Some(b"x")).0,
            invalid_reply()
        );
    }
    assert_eq!(fs::read_dir(outer.path()).unwrap().count(), 0);
}

#[test]
fn the_caps_refuse_a_page_and_a_rewrite_frees_room() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let key = GroupKey::generate().unwrap();
    let limits = Limits {
        stream_bytes: 10,
        total_bytes: 16,
        streams: 2,
        ..Limits::default()
    };
    assert_eq!(
        push(root, &limits, &key, A, span(0, 1), b"12345"),
        Reply::Stored
    );
    assert_eq!(
        push(root, &limits, &key, A, span(1, 2), b"12345"),
        Reply::Stored
    );
    assert_eq!(push(root, &limits, &key, A, span(2, 3), b"1"), full());
    // The same stream written again as one page fits.
    assert_eq!(
        restart(root, &limits, &key, A, span(0, 3), b"1234567890"),
        Reply::Stored
    );
    assert_eq!(
        restart(root, &limits, &key, A, span(0, 3), b"12345678901"),
        full()
    );
    assert_eq!(list(root, &limits, &key)[0].bytes, 10);

    // Every group shares the total.
    let other = GroupKey::generate().unwrap();
    assert_eq!(
        push(root, &limits, &other, B, span(0, 1), b"1234567"),
        full()
    );
    assert_eq!(
        push(root, &limits, &other, B, span(0, 1), b"123456"),
        Reply::Stored
    );
    assert_eq!(
        restart(root, &limits, &key, A, span(0, 3), b"12"),
        Reply::Stored
    );
    // Two streams exist. A third device finds no room, the two still write.
    assert_eq!(push(root, &limits, &key, B, span(0, 1), b"1"), full());
    assert_eq!(
        push(root, &limits, &key, A, span(3, 4), b"1"),
        Reply::Stored
    );
    assert!(list(root, &limits, &other)[0].bytes == 6);
}

#[test]
fn one_answer_holds_sixteen_pages_and_the_cursor_gets_the_rest() {
    let root = tempfile::tempdir().unwrap();
    let (root, limits) = (root.path(), Limits::default());
    let key = GroupKey::generate().unwrap();
    for revision in 0..PULL_PAGES as u64 + 3 {
        let page = [revision as u8];
        assert_eq!(
            push(root, &limits, &key, A, span(revision, revision + 1), &page),
            Reply::Stored
        );
    }
    let (spans, pages) = pull(root, &key, A, 0);
    assert_eq!(spans.len(), PULL_PAGES);
    assert_eq!(pages[PULL_PAGES - 1], [PULL_PAGES as u8 - 1]);
    let (spans, pages) = pull(root, &key, A, spans[PULL_PAGES - 1].through);
    assert_eq!(spans.len(), 3);
    assert_eq!(spans[0], span(PULL_PAGES as u64, PULL_PAGES as u64 + 1));
    assert_eq!(pages[2], [PULL_PAGES as u8 + 2]);
}

#[test]
fn a_stream_nobody_added_to_for_half_a_year_is_removed() {
    let root = tempfile::tempdir().unwrap();
    let (root, limits) = (root.path(), Limits::default());
    let key = GroupKey::generate().unwrap();
    assert_eq!(
        push(root, &limits, &key, A, span(0, 1), b"old"),
        Reply::Stored
    );
    let now = SystemTime::now();
    prune(
        root,
        limits.keep,
        now + limits.keep - Duration::from_secs(60),
    );
    assert_eq!(list(root, &limits, &key).len(), 1);
    prune(
        root,
        limits.keep,
        now + limits.keep + Duration::from_secs(60),
    );
    assert_eq!(
        fs::read_dir(root).unwrap().count(),
        0,
        "the group folder goes too"
    );
    // Its device finds no stream and writes it again from the start.
    assert_eq!(
        push(root, &limits, &key, A, span(0, 1), b"again"),
        Reply::Stored
    );
    let short = Limits {
        keep: Duration::ZERO,
        ..limits
    };
    std::thread::sleep(Duration::from_millis(20));
    assert!(
        list(root, &short, &key).is_empty(),
        "a list removes old streams"
    );
}

/// A host on loopback that serves every connection of one paired device.
struct Host {
    address: SocketAddr,
    key: [u8; 32],
    device: Identity,
    data: tempfile::TempDir,
    workers: Arc<Workers>,
}

impl Host {
    fn start() -> Self {
        let data = tempfile::tempdir().unwrap();
        let missing = data.path().join("missing-worker");
        let workers = Workers::start(missing.clone(), missing, &data.path().join("logs")).unwrap();
        let server = Identity::generate().unwrap();
        let device = Identity::generate().unwrap();
        let (key, pin) = (server.public(), device.public());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (root, serving) = (data.path().to_owned(), Arc::clone(&workers));
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let session = hushpen_remote::RemoteStream::accept(
                    socket.unwrap(),
                    &server,
                    &[pin],
                    None,
                    Duration::from_secs(5),
                )
                .unwrap();
                let (root, serving) = (root.clone(), Arc::clone(&serving));
                std::thread::spawn(move || {
                    let _ = serve_session(session.stream, serving, &root, UnloadRule::KeepLoaded);
                });
            }
        });
        Self {
            address,
            key,
            device,
            data,
            workers,
        }
    }

    fn relay(&self, key: &GroupKey) -> RelayClient<hushpen_remote::RemoteStream> {
        let session = hushpen_remote::RemoteStream::connect(
            self.address,
            &self.device,
            self.key,
            None,
            Duration::from_secs(5),
            &Resolver::default(),
        )
        .unwrap();
        RelayClient::open(session.stream, key).unwrap()
    }

    fn sync(&self, db: &Database, key: &GroupKey) -> (Outcome, Vec<String>) {
        let mut device = Device::new(db, key);
        let outcome = round(&mut device, &mut self.relay(key)).unwrap();
        (outcome, device.removed_audio)
    }

    /// Every byte the host keeps for sync.
    fn stored(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for group in folders(&self.data.path().join("sync")).unwrap() {
            for source in folders(&group).unwrap() {
                for page in chain(&source).unwrap() {
                    bytes.extend(fs::read(page.path).unwrap());
                }
            }
        }
        bytes
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.workers.shutdown();
    }
}

fn seed(db: &Database) {
    let lines = [Segment {
        idx: 0,
        start_ms: 5,
        end_ms: 100,
        text: "Call Ana".into(),
    }];
    let mut note = Note::new(structure(Kind::Todo, "Call Ana."), "Call Ana", "notes", 1);
    note.id = "shared".into();
    note::save(db, &note, &lines).unwrap();
    let row = Row {
        id: "spoken".into(),
        kind: "dictation".into(),
        status: "completed".into(),
        raw_text: Some("call ana".into()),
        final_text: Some("Call Ana".into()),
        audio_path: Some("audio/local.wav".into()),
        ..Row::default()
    };
    history::save(db, &row, &lines).unwrap();
}

fn notes(db: &Database) -> Vec<Note> {
    note::list(db, "", usize::MAX).unwrap()
}

#[test]
fn three_computers_converge_through_a_host_that_cannot_read_them() {
    let host = Host::start();
    let folder = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&folder.path().join(name)).unwrap();
    let (a, b, c) = (open("a"), open("b"), open("c"));
    let key = GroupKey::generate().unwrap();
    seed(&a);
    let mut second = Note::new(
        structure(Kind::Note, "Buy oat milk."),
        "Buy oat milk",
        "notes",
        2,
    );
    second.id = "second".into();
    note::save(&b, &second, &[]).unwrap();

    assert_eq!(host.sync(&a, &key).0.sent, 1);
    let first = host.sync(&b, &key).0;
    assert_eq!((first.received, first.sent, first.rejected), (2, 1, 0));
    assert_eq!(host.sync(&c, &key).0.received, 3);
    assert_eq!(host.sync(&a, &key).0.received, 1);
    for db in [&a, &b, &c, &a, &b, &c] {
        host.sync(db, &key);
    }
    for db in [&a, &b, &c] {
        assert_eq!(
            host.sync(db, &key).0,
            Outcome::default(),
            "nothing is left to move"
        );
    }
    assert_eq!(notes(&a).len(), 2);
    assert_eq!(notes(&a), notes(&b));
    assert_eq!(notes(&a), notes(&c));
    assert_eq!(
        history::get(&c, "spoken")
            .unwrap()
            .unwrap()
            .final_text
            .as_deref(),
        Some("Call Ana")
    );
    assert_eq!(
        history::segments(&a, "spoken").unwrap(),
        history::segments(&c, "spoken").unwrap()
    );
    // The recording and its path stay on the computer that made it.
    assert!(
        history::get(&c, "spoken")
            .unwrap()
            .unwrap()
            .audio_path
            .is_none()
    );

    let stored = host.stored();
    assert!(stored.len() > 200);
    for private in ["Call Ana", "call ana", "oat milk", "shared", "local.wav"] {
        assert!(
            !stored
                .windows(private.len())
                .any(|bytes| bytes == private.as_bytes()),
            "the host holds {private:?} in the clear"
        );
    }

    // An edit on one computer and a delete on another both arrive everywhere.
    note::rename(&b, "second", "Buy oat milk today", 9).unwrap();
    history::clear(&c).unwrap();
    host.sync(&b, &key);
    host.sync(&c, &key);
    let (outcome, removed) = host.sync(&a, &key);
    assert_eq!(outcome.received, 2);
    assert_eq!(removed, ["audio/local.wav"]);
    host.sync(&b, &key);
    host.sync(&c, &key);
    for db in [&a, &b, &c] {
        assert_eq!(history::count(db).unwrap(), 0);
        assert_eq!(
            note::get(db, "second").unwrap().unwrap().title,
            "Buy oat milk today"
        );
    }

    // A computer with another sync key sees none of it and adds nothing to it.
    let stranger = open("stranger");
    let other = GroupKey::generate().unwrap();
    assert_eq!(host.sync(&stranger, &other).0, Outcome::default());
    assert!(notes(&stranger).is_empty());
    assert_eq!(host.relay(&other).list().unwrap(), []);
    assert_eq!(host.relay(&key).list().unwrap().len(), 3);
}

#[test]
fn a_page_changed_on_the_host_is_refused_and_the_cursor_stays() {
    let host = Host::start();
    let folder = tempfile::tempdir().unwrap();
    let open = |name: &str| Database::open(&folder.path().join(name)).unwrap();
    let (a, b) = (open("a"), open("b"));
    let key = GroupKey::generate().unwrap();
    seed(&a);
    host.sync(&a, &key);
    let group = folders(&host.data.path().join("sync")).unwrap().remove(0);
    let page = chain(&folders(&group).unwrap()[0]).unwrap().remove(0).path;
    let sealed = fs::read(&page).unwrap();
    let mut changed = sealed.clone();
    *changed.last_mut().unwrap() ^= 1;
    fs::write(&page, &changed).unwrap();
    let outcome = host.sync(&b, &key).0;
    assert_eq!((outcome.received, outcome.rejected), (0, 1));
    assert!(notes(&b).is_empty());
    fs::write(&page, &sealed).unwrap();
    assert_eq!(host.sync(&b, &key).0.received, 2);
    assert_eq!(notes(&a), notes(&b));
}

#[test]
fn a_host_from_before_sync_is_reported_as_outdated() {
    let server = Identity::generate().unwrap();
    let device = Identity::generate().unwrap();
    let (key, pin) = (server.public(), device.public());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let old = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let mut session = hushpen_remote::RemoteStream::accept(
            socket,
            &server,
            &[pin],
            None,
            Duration::from_secs(5),
        )
        .unwrap();
        // The old host knows no `sync` session and closes the connection.
        assert_eq!(read_worker(&mut session.stream).unwrap(), WorkerKind::Sync);
    });
    let session = hushpen_remote::RemoteStream::connect(
        address,
        &device,
        key,
        None,
        Duration::from_secs(5),
        &Resolver::default(),
    )
    .unwrap();
    let opened = RelayClient::open(session.stream, &GroupKey::generate().unwrap());
    assert!(matches!(opened, Err(Failure::Outdated)));
    old.join().unwrap();
}
