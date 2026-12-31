use super::{ChromeError, MOTIF_FRAMELESS, SizeLimits, motif_hints_locked, size_hints_match};
use crate::x11util::{fail, intern, with_x11};
use std::sync::{Mutex, PoisonError};
use x11rb::connection::Connection;
use x11rb::properties::WmSizeHints;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConfigureWindowAux,
    ConnectionExt, EventMask, PropMode, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const NET_WM_STATE_REMOVE: u32 = 0;
/// The sender is an application, not a pager (EWMH source indication).
const SOURCE_APPLICATION: u32 = 1;

/// Set the width and the two heights in `WM_NORMAL_HINTS` (so only the height can change),
/// remove the frame and the maximize function through `_MOTIF_WM_HINTS`, and keep the window
/// out of full screen and maximized states. Uses a second connection (GPUI owns the first one).
///
/// GPUI writes its own `WM_NORMAL_HINTS` (maximum 16384) and `_MOTIF_WM_HINTS`
/// while it sets the window up, and which write comes last is a race with this
/// call. A guard thread therefore watches both properties and writes ours back
/// whenever they stop matching, so the window manager always ends on them.
pub(super) fn lock(window: u32, limits: SizeLimits) -> Result<(), ChromeError> {
    let (conn, screen) = x11rb::connect(None).map_err(|e| fail("x11 connect", e))?;
    let root = conn.setup().roots[screen].root;
    set_limits(window, limits);

    // The window manager may still grant a full screen request even though the
    // size hints pin the size, so undo it as soon as the state appears.
    let guard = Guard {
        window,
        root,
        motif: intern(&conn, b"_MOTIF_WM_HINTS")?,
        state: intern(&conn, b"_NET_WM_STATE")?,
        forbidden: [
            intern(&conn, b"_NET_WM_STATE_FULLSCREEN")?,
            intern(&conn, b"_NET_WM_STATE_MAXIMIZED_VERT")?,
            intern(&conn, b"_NET_WM_STATE_MAXIMIZED_HORZ")?,
        ],
    };
    guard.restore_hints(&conn)?;
    conn.change_window_attributes(
        window,
        &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )
    .map_err(|e| fail("watch window state", e))?
    .check()
    .map_err(|e| fail("watch window state", e))?;
    conn.flush().map_err(|e| fail("flush", e))?;

    std::thread::Builder::new()
        .name("x11-chrome-guard".into())
        .spawn(move || guard.run(&conn))
        .map_err(|e| fail("start the state guard", e))?;
    log::info!("window limited to {limits:?} on x11 window 0x{window:x}");
    Ok(())
}

/// The limits of the one window that is guarded. They change while its guard runs.
static LIMITS: Mutex<Option<(Window, SizeLimits)>> = Mutex::new(None);

fn set_limits(window: Window, limits: SizeLimits) {
    *LIMITS.lock().unwrap_or_else(PoisonError::into_inner) = Some((window, limits));
}

/// `None` once another window has taken the place of this one.
fn limits_of(window: Window) -> Option<SizeLimits> {
    LIMITS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .and_then(|(held, limits)| (held == window).then_some(limits))
}

fn write_limits(
    conn: &RustConnection,
    window: Window,
    limits: SizeLimits,
) -> Result<(), ChromeError> {
    let width = i32::from(limits.width);
    let mut hints = WmSizeHints::new();
    hints.min_size = Some((width, i32::from(limits.min_height)));
    hints.max_size = Some((width, i32::from(limits.max_height)));
    hints
        .set_normal_hints(conn, window)
        .map_err(|e| fail("set WM_NORMAL_HINTS", e))?
        .check()
        .map_err(|e| fail("set WM_NORMAL_HINTS", e))
}

/// The window manager reads the new hints before it gets the request for the new size, and the
/// guard already holds the new limits, so neither puts the old size back.
pub(super) fn resize(window: u32, limits: SizeLimits) -> Result<(), ChromeError> {
    set_limits(window, limits);
    let screens = super::overlay_x11::screens()?.screens;
    with_x11(|conn, _, root| {
        write_limits(conn, window, limits)?;
        let now = conn
            .get_geometry(window)
            .map_err(|e| fail("read the window size", e))?
            .reply()
            .map_err(|e| fail("read the window size", e))?;
        let at = conn
            .translate_coordinates(window, root, 0, 0)
            .map_err(|e| fail("read the window place", e))?
            .reply()
            .map_err(|e| fail("read the window place", e))?;
        let (x, y) = (f64::from(at.dst_x), f64::from(at.dst_y));
        let (old_width, old_height) = (f64::from(now.width), f64::from(now.height));
        let (width, height) = (limits.width, limits.max_height);
        let middle = (x + old_width / 2.0, y + old_height / 2.0);
        let mut next = ConfigureWindowAux::new()
            .width(u32::from(width))
            .height(u32::from(height));
        // A window whose middle is on no screen keeps its corner.
        if let Some(screen) = screens
            .iter()
            .find(|screen| screen.contains(middle.0 as f32, middle.1 as f32))
        {
            let (left, top) = (f64::from(screen.x), f64::from(screen.y));
            let (wide, high) = (f64::from(screen.width), f64::from(screen.height));
            next = next
                .x(super::recentered(x, old_width, f64::from(width), left, wide) as i32)
                .y(super::recentered(y, old_height, f64::from(height), top, high) as i32);
        }
        conn.configure_window(window, &next)
            .map_err(|e| fail("resize the window", e))?;
        conn.flush().map_err(|e| fail("flush", e))
    })
}

struct Guard {
    window: Window,
    root: Window,
    motif: Atom,
    state: Atom,
    forbidden: [Atom; 3],
}

impl Guard {
    fn run(&self, conn: &RustConnection) {
        // A write or a state set before the watch began would otherwise go unnoticed.
        self.reconcile(conn);
        while let Ok(event) = conn.wait_for_event() {
            if let Event::PropertyNotify(change) = event
                && change.window == self.window
                && [self.state, self.motif, AtomEnum::WM_NORMAL_HINTS.into()].contains(&change.atom)
            {
                self.reconcile(conn);
            }
        }
    }

    fn reconcile(&self, conn: &RustConnection) {
        if let Err(error) = self.restore_hints(conn) {
            log::warn!("could not restore the window hints: {error}");
        }
        self.strip(conn);
    }

    /// Writes a hint back only when it no longer matches, so the notify for
    /// our own write finds nothing to do.
    fn restore_hints(&self, conn: &RustConnection) -> Result<(), ChromeError> {
        let normal = WmSizeHints::get_normal_hints(conn, self.window)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .flatten();
        if let Some(limits) = limits_of(self.window)
            && !normal.is_some_and(|hints| size_hints_match(hints.min_size, hints.max_size, limits))
        {
            write_limits(conn, self.window, limits)?;
            log::debug!("WM_NORMAL_HINTS written back on 0x{:x}", self.window);
        }

        let motif = conn
            .get_property(false, self.window, self.motif, self.motif, 0, 5)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|reply| reply.value32().map(Iterator::collect::<Vec<u32>>));
        if !motif_hints_locked(motif.as_deref()) {
            conn.change_property32(
                PropMode::REPLACE,
                self.window,
                self.motif,
                self.motif,
                &MOTIF_FRAMELESS,
            )
            .map_err(|e| fail("set _MOTIF_WM_HINTS", e))?
            .check()
            .map_err(|e| fail("set _MOTIF_WM_HINTS", e))?;
            log::debug!("_MOTIF_WM_HINTS written back on 0x{:x}", self.window);
        }
        Ok(())
    }

    fn strip(&self, conn: &RustConnection) {
        let Ok(reply) = conn
            .get_property(false, self.window, self.state, AtomEnum::ATOM, 0, 32)
            .map_err(|_| ())
            .and_then(|cookie| cookie.reply().map_err(|_| ()))
        else {
            return;
        };
        let Some(current) = reply.value32() else {
            return;
        };
        let current: Vec<u32> = current.collect();
        for atom in self.forbidden.iter().filter(|atom| current.contains(atom)) {
            let message = ClientMessageEvent::new(
                32,
                self.window,
                self.state,
                [NET_WM_STATE_REMOVE, *atom, 0, SOURCE_APPLICATION, 0],
            );
            let _ = conn.send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            );
        }
        let _ = conn.flush();
    }
}
