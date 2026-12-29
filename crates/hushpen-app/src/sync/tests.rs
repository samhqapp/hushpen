use super::*;
use crate::controller::testkit;
use crate::net::sync::{Report, sync_with};
use crate::shell::Shell;
use crate::theme::space;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
};
use hushpen_core::notes::{Kind, structure};
use hushpen_core::os::Os;
use hushpen_core::sync::relay::Memory;
use hushpen_store::db::{Database, MIGRATIONS};
use hushpen_store::note::{self, Note};
use std::cell::RefCell;

/// One computer with a window on Devices, and the server its syncs reach.
struct Page {
    handle: AnyWindowHandle,
    sync: Entity<Sync>,
    kit: testkit::Rig,
    relay: Rc<RefCell<Memory>>,
    /// The syncs that ran.
    runs: Rc<Cell<usize>>,
    /// Why the server takes no part, while it has a reason.
    fault: Rc<RefCell<Option<Problem>>>,
    /// How often the pages were told that rows arrived.
    arrivals: Rc<Cell<usize>>,
}

/// `servers` are the paired servers by name. A sync runs in place against one relay in memory.
fn open(cx: &mut TestAppContext, servers: &[&str], key: Option<&GroupKey>) -> Page {
    let kit = testkit::rig(cx, &["base"], "base");
    let mut remote = kit.storage.settings.remote();
    for name in servers {
        remote
            .devices
            .push(crate::devices::tests::host(name, Os::Linux));
    }
    kit.storage.settings.set_remote(&remote).unwrap();
    kit.storage.secrets.set_sync_key(key).unwrap();
    let relay: Rc<RefCell<Memory>> = Rc::default();
    let runs: Rc<Cell<usize>> = Rc::default();
    let fault: Rc<RefCell<Option<Problem>>> = Rc::default();
    let run: Run = {
        let (relay, runs, fault) = (Rc::clone(&relay), Rc::clone(&runs), Rc::clone(&fault));
        Rc::new(move |job: Job| {
            runs.set(runs.get() + 1);
            let db = Database::open_with_migrations(&job.database, MIGRATIONS).unwrap();
            let mut relay = relay.borrow_mut();
            let server = match fault.borrow().clone() {
                Some(problem) => Err(problem),
                None => Ok(&mut *relay),
            };
            let name = job.servers[0].device.name.clone();
            let (done, report) = oneshot::channel();
            let _ = done.send(sync_with(&db, &job.key, [(name, server)]));
            report
        })
    };
    cx.update(gpui_kit::init);
    cx.update(crate::theme::install);
    let storage = Rc::clone(&kit.storage);
    let mut made = None;
    let handle = cx.update(|cx| {
        // Sync closes the Devices page, so the window is tall enough to show it.
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(space::WINDOW_WIDTH), px(2400.0)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            let devices =
                cx.new(|cx| crate::devices::Devices::new(Rc::clone(&storage), window, cx));
            let sync = cx.new(|cx| Sync::new(Rc::clone(&storage), run, window, cx));
            made = Some(sync.clone());
            cx.new(|cx| {
                let mut shell = Shell::new(window, cx);
                shell.attach_devices(devices, cx);
                shell.attach_sync(sync, cx);
                shell.select(crate::views::View::Devices, cx);
                shell
            })
        })
        .unwrap()
        .0
    });
    let sync = made.unwrap();
    let arrivals: Rc<Cell<usize>> = Rc::default();
    cx.update(|cx| {
        follow(&sync, &kit.controller, cx);
        let count = Rc::clone(&arrivals);
        cx.subscribe(&sync, move |_, _: &Received, _| count.set(count.get() + 1))
            .detach();
    });
    let page = Page {
        handle,
        sync,
        kit,
        relay,
        runs,
        fault,
        arrivals,
    };
    frame(cx, &page);
    page
}

fn frame(cx: &mut TestAppContext, page: &Page) {
    cx.run_until_parked();
    cx.update_window(page.handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn click(cx: &mut TestAppContext, page: &Page, id: &'static str) {
    cx.update_window(page.handle, |_, window, cx| window.click(id, cx))
        .unwrap();
    frame(cx, page);
}

fn present(cx: &mut TestAppContext, page: &Page, id: &'static str) -> bool {
    cx.update_window(page.handle, |_, window, _| window.try_find(id).is_some())
        .unwrap()
}

fn label(cx: &mut TestAppContext, page: &Page, id: &'static str) -> String {
    cx.update_window(page.handle, |_, window, _| {
        window
            .find(id)
            .label()
            .map(|label| label.to_string())
            .unwrap_or_default()
    })
    .unwrap()
}

/// What another device does: one sync of its database with the server of the page.
fn sync_other(page: &Page, db: &Database, key: &GroupKey) -> Report {
    let mut relay = page.relay.borrow_mut();
    sync_with(db, key, [("box1".to_owned(), Ok(&mut *relay))])
}

fn type_key(cx: &mut TestAppContext, page: &Page, text: &str) {
    let field = page.sync.read_with(cx, |sync, _| sync.code_input().clone());
    cx.update_window(page.handle, |_, window, cx| {
        field.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx))
    })
    .unwrap();
    frame(cx, page);
}

fn save_note(db: &Database, id: &str, text: &str) {
    let mut note = Note::new(structure(Kind::Note, text), text, "notes", 1);
    note.id = id.into();
    note::save(db, &note, &[]).unwrap();
}

fn status(cx: &mut TestAppContext, page: &Page) -> Status {
    page.sync.read_with(cx, |sync, _| sync.status())
}

/// Lets the timer of the next sync run out.
fn wait(cx: &mut TestAppContext, page: &Page, time: Duration) {
    cx.executor().advance_clock(time);
    frame(cx, page);
}

#[gpui_kit::test]
fn start_sync_makes_a_key_that_stays_in_the_secrets_and_sends_the_notes(cx: &mut TestAppContext) {
    let page = open(cx, &["box1"], None);
    assert!(present(cx, &page, "sync.start") && present(cx, &page, "sync.enter"));
    assert!(!present(cx, &page, "sync.now") && !present(cx, &page, "sync.key"));
    assert_eq!(page.sync.read_with(cx, |sync, _| sync.shown_key()), None);
    save_note(&page.kit.storage.database, "one", "Buy oat milk.");

    click(cx, &page, "sync.start");
    let key = page
        .kit
        .storage
        .secrets
        .sync_key()
        .expect("the key is saved");
    let code = key.code();
    assert_eq!(page.runs.get(), 1, "turning sync on syncs at once");
    assert_eq!(page.relay.borrow().sources().len(), 1);
    assert_eq!(status(cx, &page).text, "Up to date.");
    assert_eq!(label(cx, &page, "sync.row.detail"), "Up to date.");
    assert!(!present(cx, &page, "sync.start") && !present(cx, &page, "sync.problem"));

    // The key is in the secrets file and nowhere else: not the settings, not the hook state.
    let config = page.kit.storage.data.config_dir();
    let secrets = std::fs::read_to_string(config.join("secrets.json")).unwrap();
    let settings = std::fs::read_to_string(config.join("settings.json")).unwrap();
    assert!(secrets.contains(&code) && !settings.contains(&code));
    let state = page.sync.read_with(cx, |sync, _| sync.state_json());
    assert!(!state.to_string().contains(&code));
    assert_eq!(state["on"], true);

    // Hidden until asked for, also for a screen reader.
    let hidden = label(cx, &page, "sync.key");
    assert_eq!(hidden.chars().count(), code.chars().count());
    assert!(
        hidden
            .chars()
            .all(|letter| letter == '-' || letter == '\u{2022}')
    );
    click(cx, &page, "sync.key.reveal");
    assert_eq!(label(cx, &page, "sync.key"), code);
    click(cx, &page, "sync.key.copy");
    assert_eq!(testkit::clipboard(cx).as_deref(), Some(code.as_str()));
    click(cx, &page, "sync.key.reveal");
    assert_eq!(label(cx, &page, "sync.key"), hidden);

    click(cx, &page, "sync.now");
    assert_eq!(page.runs.get(), 2);
    assert_eq!(
        page.arrivals.get(),
        0,
        "nothing arrived from another device"
    );
}

#[gpui_kit::test]
fn a_second_computer_enters_the_key_and_gets_the_notes(cx: &mut TestAppContext) {
    let page = open(cx, &["box1"], None);
    let key = GroupKey::generate().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let first = Database::open(&folder.path().join("first")).unwrap();
    save_note(&first, "one", "Buy oat milk.");
    assert_eq!(sync_other(&page, &first, &key).sent, 1);

    assert!(!present(cx, &page, "sync.code"));
    click(cx, &page, "sync.enter");
    assert!(present(cx, &page, "sync.code") && present(cx, &page, "sync.join"));

    // One wrong character fails the check of the key before anything is saved or sent.
    let code = key.code();
    let other = if code.starts_with('Z') { "Y" } else { "Z" };
    let wrong = format!("{other}{}", &code[1..]);
    type_key(cx, &page, &wrong);
    click(cx, &page, "sync.join");
    assert_eq!(label(cx, &page, "sync.notice"), BAD_KEY);
    assert!(page.kit.storage.secrets.sync_key().is_none());
    assert_eq!(page.runs.get(), 0);
    click(cx, &page, "sync.code");
    cx.update_window(page.handle, |_, window, cx| window.input("0", cx))
        .unwrap();
    frame(cx, &page);
    assert!(
        !present(cx, &page, "sync.notice"),
        "typing takes the notice away"
    );

    // People type it in lower case and without the hyphens.
    let typed = format!("  {}  ", key.code().replace('-', " ").to_lowercase());
    type_key(cx, &page, &typed);
    click(cx, &page, "sync.join");
    assert_eq!(page.kit.storage.secrets.sync_key(), Some(key.clone()));
    assert!(!present(cx, &page, "sync.code") && present(cx, &page, "sync.now"));
    let here = note::get(&page.kit.storage.database, "one").unwrap();
    assert_eq!(here, note::get(&first, "one").unwrap());
    assert!(here.is_some());
    assert_eq!(
        label(cx, &page, "sync.row.detail"),
        "Up to date. 1 note or dictation arrived."
    );
    assert_eq!(
        page.arrivals.get(),
        1,
        "the Notes page is told to read again"
    );

    // What arrived is no change of this computer, so it starts no second sync.
    wait(cx, &page, AFTER_CHANGE + Duration::from_secs(1));
    assert_eq!(page.runs.get(), 1);
}

#[gpui_kit::test]
fn cancel_closes_the_key_field_and_keeps_sync_off(cx: &mut TestAppContext) {
    let page = open(cx, &["box1"], None);
    click(cx, &page, "sync.enter");
    type_key(cx, &page, &GroupKey::generate().unwrap().code());
    click(cx, &page, "sync.cancel");
    assert!(!present(cx, &page, "sync.code"));
    assert!(!page.sync.read_with(cx, |sync, _| sync.on()));
    let field = page.sync.read_with(cx, |sync, _| sync.code_input().clone());
    let typed = field.read_with(cx, |input, _| input.value().to_string());
    assert_eq!(typed, "");
    assert_eq!(page.runs.get(), 0);
}

#[gpui_kit::test]
fn a_change_here_goes_out_after_a_short_wait_and_the_timer_fetches_the_rest(
    cx: &mut TestAppContext,
) {
    let key = GroupKey::generate().unwrap();
    let page = open(cx, &["box1"], Some(&key));
    assert_eq!(
        page.runs.get(),
        0,
        "a start does not sync before the window is up"
    );
    wait(cx, &page, SOON + Duration::from_secs(1));
    assert_eq!(page.runs.get(), 1, "then once, soon after the start");

    // Three edits within the wait travel in one sync.
    for id in ["one", "two", "three"] {
        save_note(&page.kit.storage.database, id, "Buy oat milk.");
        page.kit
            .controller
            .update(cx, |controller, cx| controller.notes_changed(cx));
        wait(cx, &page, Duration::from_secs(5));
    }
    assert_eq!(page.runs.get(), 1);
    wait(cx, &page, AFTER_CHANGE);
    assert_eq!(page.runs.get(), 2);
    assert_eq!(page.relay.borrow_mut().sources().len(), 1);

    // Another device writes; the next timed sync brings it here.
    let folder = tempfile::tempdir().unwrap();
    let other = Database::open(&folder.path().join("other")).unwrap();
    save_note(&other, "theirs", "Call Ana.");
    assert_eq!(sync_other(&page, &other, &key).received, 3);
    wait(cx, &page, EVERY + Duration::from_secs(1));
    assert_eq!(page.runs.get(), 3);
    assert!(
        note::get(&page.kit.storage.database, "theirs")
            .unwrap()
            .is_some()
    );
    assert_eq!(page.arrivals.get(), 1);
}

#[gpui_kit::test]
fn the_status_names_what_stops_a_sync(cx: &mut TestAppContext) {
    let key = GroupKey::generate().unwrap();
    let page = open(cx, &["box1"], Some(&key));
    assert_eq!(status(cx, &page).text, "Not synced yet.");
    let after = |cx: &mut TestAppContext, problem: Option<Problem>| {
        *page.fault.borrow_mut() = problem;
        click(cx, &page, "sync.now");
        status(cx, &page)
    };

    // A server that is off is no failure: the owner's other computer is often off.
    let off = after(cx, Some(Problem::Unreachable));
    assert_eq!(
        off.text,
        "box1 is not reachable. Sync runs again when it is."
    );
    assert!(!off.failed && !present(cx, &page, "sync.problem"));
    assert_eq!(label(cx, &page, "sync.row.detail"), off.text);

    let old = after(cx, Some(Problem::Outdated));
    assert_eq!(
        old.text,
        "Update Hushpen on box1 to sync: add the server again."
    );
    assert!(old.failed);
    assert_eq!(label(cx, &page, "sync.problem"), old.text);
    assert_eq!(
        label(cx, &page, "sync.row.detail"),
        "The last sync did not finish."
    );

    let full = after(cx, Some(Problem::Full));
    assert_eq!(full.text, "box1 has no room left for sync data.");
    let other = after(
        cx,
        Some(Problem::Other("The server closed the sync session.".into())),
    );
    assert_eq!(other.text, "box1: The server closed the sync session.");
    assert!(full.failed && other.failed);

    let fine = after(cx, None);
    assert_eq!(fine.text, "Up to date.");
    assert!(!fine.failed && !present(cx, &page, "sync.problem"));
}

#[gpui_kit::test]
fn with_no_server_sync_waits_and_says_what_to_add(cx: &mut TestAppContext) {
    let page = open(cx, &[], None);
    click(cx, &page, "sync.start");
    assert!(page.kit.storage.secrets.sync_key().is_some());
    assert_eq!(page.runs.get(), 0);
    assert_eq!(
        label(cx, &page, "sync.row.detail"),
        "Add a server under Your devices. It passes your notes between devices."
    );
    click(cx, &page, "sync.now");
    assert_eq!(page.runs.get(), 0);
    assert!(!page.sync.read_with(cx, |sync, _| sync.running()));

    // A server paired later is found by the next timed sync.
    let mut remote = page.kit.storage.settings.remote();
    remote
        .devices
        .push(crate::devices::tests::host("box1", Os::Linux));
    page.kit.storage.settings.set_remote(&remote).unwrap();
    wait(cx, &page, EVERY + Duration::from_secs(1));
    assert_eq!(page.runs.get(), 1);
}

#[gpui_kit::test]
fn stop_syncing_asks_once_and_then_only_removes_the_key(cx: &mut TestAppContext) {
    let key = GroupKey::generate().unwrap();
    let page = open(cx, &["box1"], Some(&key));
    save_note(&page.kit.storage.database, "one", "Buy oat milk.");
    click(cx, &page, "sync.now");
    assert_eq!(page.runs.get(), 1);

    click(cx, &page, "sync.stop");
    assert!(present(cx, &page, "sync.stop.confirm") && present(cx, &page, "sync.stop.keep"));
    assert!(
        page.kit.storage.secrets.sync_key().is_some(),
        "asking stops nothing"
    );
    click(cx, &page, "sync.stop.keep");
    assert!(!present(cx, &page, "sync.stop.confirm"));
    assert!(page.sync.read_with(cx, |sync, _| sync.on()));

    click(cx, &page, "sync.stop");
    click(cx, &page, "sync.stop.confirm");
    assert!(page.kit.storage.secrets.sync_key().is_none());
    assert!(present(cx, &page, "sync.start") && !present(cx, &page, "sync.key"));
    assert!(
        note::get(&page.kit.storage.database, "one")
            .unwrap()
            .is_some(),
        "the notes stay"
    );
    assert_eq!(
        page.relay.borrow_mut().sources().len(),
        1,
        "and so does the server's copy"
    );

    // No timer and no edit syncs a computer that stopped.
    page.kit
        .controller
        .update(cx, |controller, cx| controller.notes_changed(cx));
    wait(cx, &page, EVERY + AFTER_CHANGE);
    assert_eq!(page.runs.get(), 1);
}
