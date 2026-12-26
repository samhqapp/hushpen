//! Reads the text field a paste went into over AT-SPI, the accessibility bus of Linux desktops,
//! to learn a word the user fixes there. Nothing is written, and an app that does not show its
//! text on that bus gives nothing.
// shortcut: an editor that keeps each paragraph as its own object, as web pages do, reads as
// placeholders, so no fix is found there. Join the children's text when people ask for it.

use super::focus::Focus;
use crate::insert::{FieldWatch, Target};
use hushpen_core::insert::is_terminal;
use hushpen_core::learn::MAX_FIELD_CHARS;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, Proxy, connection::Builder};
use zbus::proxy::CacheProperties;
use zbus::zvariant::OwnedObjectPath;

const REGISTRY: &str = "org.a11y.atspi.Registry";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const TEXT: &str = "org.a11y.atspi.Text";

/// Bits of an AT-SPI state set.
const EDITABLE: u64 = 1 << 7;
const FOCUSED: u64 = 1 << 12;
const SHOWING: u64 = 1 << 25;
/// AT-SPI roles that are never read.
const PASSWORD: u32 = 40;
const TERMINAL: u32 = 60;

/// An app that hangs must not hold the worker thread.
const CALL_TIMEOUT: Duration = Duration::from_secs(1);
const SEARCH_TIME: Duration = Duration::from_secs(2);

/// An accessible object: the bus name of its app, and its path there.
type Object = (String, OwnedObjectPath);

fn proxy<'a>(bus: &Connection, object: &'a Object, interface: &'a str) -> zbus::Result<Proxy<'a>> {
    zbus::blocking::proxy::Builder::new(bus)
        .destination(object.0.as_str())?
        .path(object.1.as_ref())?
        .interface(interface)?
        .cache_properties(CacheProperties::No)
        .build()
}

fn accessibility_bus() -> zbus::Result<Connection> {
    let session = Builder::session()?.method_timeout(CALL_TIMEOUT).build()?;
    let address: String = Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus")?
        .call("GetAddress", &())?;
    Builder::address(address.as_str())?
        .method_timeout(CALL_TIMEOUT)
        .build()
}

fn children(bus: &Connection, object: &Object) -> zbus::Result<Vec<Object>> {
    proxy(bus, object, ACCESSIBLE)?.call("GetChildren", &())
}

fn states(bus: &Connection, object: &Object) -> zbus::Result<u64> {
    let words: Vec<u32> = proxy(bus, object, ACCESSIBLE)?.call("GetState", &())?;
    let word = |index: usize| u64::from(words.get(index).copied().unwrap_or(0));
    Ok(word(0) | word(1) << 32)
}

fn has_focus(states: u64) -> bool {
    states & (FOCUSED | EDITABLE) == FOCUSED | EDITABLE
}

/// The text of a focused field. `None` for a password field, a terminal, or a very long text.
fn text(bus: &Connection, field: &Object) -> Option<String> {
    let role: u32 = proxy(bus, field, ACCESSIBLE)
        .ok()?
        .call("GetRole", &())
        .ok()?;
    if [PASSWORD, TERMINAL].contains(&role) || !has_focus(states(bus, field).ok()?) {
        return None;
    }
    let content = proxy(bus, field, TEXT).ok()?;
    let length: i32 = content.get_property("CharacterCount").ok()?;
    if usize::try_from(length).ok()? > MAX_FIELD_CHARS {
        return None;
    }
    content.call("GetText", &(0i32, length)).ok()
}

/// The editable field with the keyboard focus in the app that runs as `pid`.
fn focused_field(bus: &Connection, pid: u32) -> Option<Object> {
    let root = (REGISTRY.to_owned(), OwnedObjectPath::try_from(ROOT).ok()?);
    let daemon = (
        "org.freedesktop.DBus".to_owned(),
        OwnedObjectPath::try_from("/org/freedesktop/DBus").ok()?,
    );
    let daemon = proxy(bus, &daemon, "org.freedesktop.DBus").ok()?;
    let runs_as_pid = |app: &Object| {
        daemon
            .call::<_, _, u32>("GetConnectionUnixProcessID", &app.0)
            .is_ok_and(|owner| owner == pid)
    };
    let apps = children(bus, &root).ok()?.into_iter().filter(runs_as_pid);
    let mut open: Vec<Object> = apps
        .filter_map(|app| children(bus, &app).ok())
        .flatten()
        .collect();
    let start = Instant::now();
    while let Some(object) = open.pop() {
        if start.elapsed() > SEARCH_TIME {
            return None;
        }
        let states = states(bus, &object).unwrap_or(0);
        if has_focus(states) {
            return Some(object);
        }
        // What is not on the screen cannot hold the focus, such as another tab.
        if states & SHOWING != 0 {
            open.extend(children(bus, &object).unwrap_or_default());
        }
    }
    None
}

struct Watched {
    focus: Arc<Focus>,
    target: Target,
    bus: Connection,
    field: Object,
}

pub(super) fn watch(focus: &Arc<Focus>, target: &Target) -> Option<Box<dyn FieldWatch>> {
    if target.own || is_terminal(&target.classes) {
        return None;
    }
    let pid = focus.pid_of(target.window?)?;
    let bus = accessibility_bus()
        .inspect_err(|error| log::debug!("the accessibility bus did not answer: {error}"))
        .ok()?;
    let field = focused_field(&bus, pid)?;
    Some(Box::new(Watched {
        focus: Arc::clone(focus),
        target: target.clone(),
        bus,
        field,
    }))
}

impl FieldWatch for Watched {
    fn read(&self) -> Option<String> {
        if self.focus.current(super::OWN_APP_ID).window != self.target.window {
            return None;
        }
        text(&self.bus, &self.field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use std::sync::Mutex;
    use zbus::interface;

    const PID: u32 = 4242;
    const ENTRY: u32 = 79;

    struct Fake {
        children: Vec<Object>,
        states: u64,
        role: u32,
    }

    #[interface(name = "org.a11y.atspi.Accessible")]
    impl Fake {
        fn get_children(&self) -> Vec<Object> {
            self.children.clone()
        }
        fn get_state(&self) -> Vec<u32> {
            vec![self.states as u32, (self.states >> 32) as u32]
        }
        fn get_role(&self) -> u32 {
            self.role
        }
    }

    struct FakeText(Arc<Mutex<String>>);

    #[interface(name = "org.a11y.atspi.Text")]
    impl FakeText {
        #[zbus(property)]
        fn character_count(&self) -> i32 {
            self.0.lock().unwrap().chars().count() as i32
        }
        fn get_text(&self, start: i32, end: i32) -> String {
            let text = self.0.lock().unwrap();
            let count = (end - start) as usize;
            text.chars().skip(start as usize).take(count).collect()
        }
    }

    struct FakeDaemon;

    #[interface(name = "org.freedesktop.DBus")]
    impl FakeDaemon {
        #[zbus(name = "GetConnectionUnixProcessID")]
        fn pid(&self, name: &str) -> u32 {
            if name == ":1.7" { PID } else { 1 }
        }
    }

    fn object(name: &str, path: &str) -> Object {
        (name.into(), OwnedObjectPath::try_from(path).unwrap())
    }

    /// Two apps, where only ":1.7" is the target. It shows a window with a hidden tab that also
    /// claims the focus, and the field.
    fn desktop(field_states: u64, role: u32) -> (Connection, Connection, Arc<Mutex<String>>) {
        let content = Arc::new(Mutex::new("Send it to Zorvonto today.".to_owned()));
        let node = |children, states, role| Fake {
            children,
            states,
            role,
        };
        let (ours, theirs) = UnixStream::pair().unwrap();
        let app = Builder::async_io_unix_stream(theirs)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p()
            .serve_at("/org/freedesktop/DBus", FakeDaemon)
            .unwrap()
            .serve_at(
                ROOT,
                node(vec![object(":1.3", "/other"), object(":1.7", "/app")], 0, 0),
            )
            .unwrap()
            .serve_at("/other", node(vec![object(":1.3", "/stray")], 0, 0))
            .unwrap()
            .serve_at("/stray", node(vec![], FOCUSED | EDITABLE | SHOWING, ENTRY))
            .unwrap()
            .serve_at("/app", node(vec![object(":1.7", "/window")], 0, 0))
            .unwrap()
            .serve_at(
                "/window",
                node(
                    vec![object(":1.7", "/field"), object(":1.7", "/tab")],
                    SHOWING,
                    0,
                ),
            )
            .unwrap()
            .serve_at("/tab", node(vec![object(":1.7", "/stray")], 0, 0))
            .unwrap()
            .serve_at("/field", node(vec![], field_states, role))
            .unwrap()
            .serve_at("/field", FakeText(Arc::clone(&content)))
            .unwrap();
        // Each side waits for the other to say hello.
        let app = std::thread::spawn(move || app.build().unwrap());
        let bus = Builder::async_io_unix_stream(ours).p2p().build().unwrap();
        (bus, app.join().unwrap(), content)
    }

    #[test]
    fn the_focused_field_of_the_pasted_app_is_read_again_after_an_edit() {
        let (bus, _app, content) = desktop(FOCUSED | EDITABLE | SHOWING, ENTRY);
        let field = focused_field(&bus, PID).expect("the field has the focus");
        assert_eq!(field, object(":1.7", "/field"));
        assert_eq!(
            text(&bus, &field).as_deref(),
            Some("Send it to Zorvonto today.")
        );
        *content.lock().unwrap() = "Send it to Zorvanta today. Grüße".into();
        assert_eq!(
            text(&bus, &field).as_deref(),
            Some("Send it to Zorvanta today. Grüße")
        );
        *content.lock().unwrap() = "a".repeat(MAX_FIELD_CHARS + 1);
        assert_eq!(text(&bus, &field), None, "a very long text is not read");
        assert_eq!(focused_field(&bus, 99), None, "no app runs as this process");
    }

    #[test]
    fn a_password_field_and_a_terminal_are_never_read() {
        for role in [PASSWORD, TERMINAL] {
            let (bus, _app, _) = desktop(FOCUSED | EDITABLE | SHOWING, role);
            let field = focused_field(&bus, PID).unwrap();
            assert_eq!(text(&bus, &field), None);
        }
    }

    #[test]
    fn text_that_cannot_be_edited_or_lost_the_focus_is_not_read() {
        for states in [FOCUSED | SHOWING, EDITABLE | SHOWING] {
            let (bus, _app, _) = desktop(states, ENTRY);
            assert_eq!(focused_field(&bus, PID), None);
            assert_eq!(text(&bus, &object(":1.7", "/field")), None);
        }
    }
}
