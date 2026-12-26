//! A clipboard owner whose delayed Unicode format records a target read.

use super::{Target, chord_keys, console_paste, focused_field, process_id, same_target, send_keys};
use hushpen_core::insert::flow::{Backend, ChordError, Receipts};
use hushpen_core::insert::guard::Block;
use hushpen_core::insert::{Chord, Selection, is_windows_console};
use std::cell::RefCell;
use std::mem::size_of;
use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteEnhMetaFile, DeleteMetaFile, DeleteObject, HENHMETAFILE, HGDIOBJ,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, GetOpenClipboardWindow, METAFILEPICT, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CLIPBOARD_FORMAT, OleDuplicateData};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_CONTROL};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetWindowLongPtrW, GetWindowThreadProcessId, HWND_MESSAGE, MSG, PM_NOREMOVE, PM_REMOVE,
    PeekMessageW, RegisterClassW, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_NCCREATE,
    WM_RENDERALLFORMATS, WM_RENDERFORMAT, WNDCLASSW,
};
use windows::core::w;

const UNICODE: u32 = 13;

/// How long another program that holds the clipboard may keep a paste waiting.
const BUSY_TRIES: u32 = 20;
/// The user's own copy is worth a longer wait: giving up leaves the dictated text in its place.
const RESTORE_TRIES: u32 = 200;
/// When another program read the text first, Windows does not say whether the target read it.
/// After this long it has.
const UNSEEN_READ_MS: u64 = 500;

fn sequence() -> u32 {
    // SAFETY: This only queries the current clipboard change counter.
    unsafe { GetClipboardSequenceNumber() }
}

/// A copy between closing the clipboard and sending Ctrl+C would make the
/// snapshot stale. Zero means Windows could not provide a sequence number.
fn copy_if_unchanged(
    before: u32,
    now: u32,
    copy: impl FnOnce() -> Result<(), ChordError>,
) -> Option<()> {
    if before == 0 || before != now {
        return None;
    }
    copy().ok()
}

/// Hands over text that another program asks our window for. That program holds the clipboard open
/// until it has the text, so a wait for the clipboard that does not answer never ends.
fn answer(hwnd: HWND) {
    let mut message = MSG::default();
    // SAFETY: The call runs the sent messages of this thread's own window and removes no other.
    let _ = unsafe { PeekMessageW(&mut message, Some(hwnd), 0, 0, PM_NOREMOVE) };
}

struct Open;
impl Open {
    fn new(hwnd: HWND) -> Option<Self> {
        Self::within(hwnd, BUSY_TRIES)
    }

    fn within(hwnd: HWND, tries: u32) -> Option<Self> {
        for _ in 0..tries {
            // SAFETY: The optional window belongs to this thread; opening grants clipboard access only.
            if unsafe { OpenClipboard(Some(hwnd)) }.is_ok() {
                return Some(Self);
            }
            answer(hwnd);
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: This guard owns one successful OpenClipboard call on this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

pub(super) struct Format {
    format: u32,
    handle: HANDLE,
}
impl Drop for Format {
    fn drop(&mut self) {
        if self.handle.is_invalid() {
            return;
        }
        // SAFETY: Each handle is an owned OleDuplicateData result, freed by its documented format type.
        unsafe {
            match self.format {
                2 | 9 | 130 => {
                    let _ = DeleteObject(HGDIOBJ(self.handle.0));
                }
                14 | 142 => {
                    let _ = DeleteEnhMetaFile(Some(HENHMETAFILE(self.handle.0)));
                }
                3 | 131 => {
                    let global = HGLOBAL(self.handle.0);
                    let value = GlobalLock(global).cast::<METAFILEPICT>();
                    if !value.is_null() {
                        let _ = DeleteMetaFile((*value).hMF);
                        let _ = GlobalUnlock(global);
                    }
                    let _ = GlobalFree(Some(global));
                }
                _ => {
                    let _ = GlobalFree(Some(HGLOBAL(self.handle.0)));
                }
            }
        }
    }
}

#[derive(Default)]
struct State {
    text: Vec<u16>,
    receipts: Receipts,
    /// The target's process, and the process of its focused field: a web view (Teams, Outlook)
    /// or a Store app draws its text fields in another process than its window.
    target_pids: Vec<u32>,
    sent_at: Option<u64>,
    rendered: bool,
}

pub(super) struct Board {
    target: Target,
    hwnd: HWND,
    state: Box<RefCell<State>>,
    /// Whether the write is for a paste, so the earlier clipboard comes back afterwards.
    paste: bool,
    saved: Vec<Format>,
}

impl Board {
    pub(super) fn new(target: Target) -> Self {
        static CLASS: OnceLock<bool> = OnceLock::new();
        let registered = *CLASS.get_or_init(|| {
            // SAFETY: The module query returns the current executable's borrowed module handle.
            let instance = unsafe { GetModuleHandleW(None) }.unwrap_or_default().into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                lpszClassName: w!("HushpenClipboard"),
                hInstance: instance,
                ..Default::default()
            };
            // SAFETY: The class uses static name storage and a process-lifetime callback.
            unsafe { RegisterClassW(&class) != 0 }
        });
        let mut state = Box::new(RefCell::new(State {
            target_pids: process_id(&target).into_iter().collect(),
            ..Default::default()
        }));
        let hwnd = if registered {
            // SAFETY: The module remains loaded for the lifetime of every clipboard window.
            let instance = unsafe { GetModuleHandleW(None) }.unwrap_or_default().into();
            // SAFETY: The boxed state stays at this address until this thread destroys its message-only window.
            unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("HushpenClipboard"),
                    w!(""),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    Some(instance),
                    Some((&mut *state as *mut RefCell<State>).cast()),
                )
            }
            .unwrap_or_default()
        } else {
            HWND::default()
        };
        Self {
            target,
            hwnd,
            state,
            paste: false,
            saved: Vec::new(),
        }
    }

    fn pump(&self) {
        let mut message = MSG::default();
        // SAFETY: Only messages for this thread's clipboard window are removed and dispatched.
        unsafe {
            while PeekMessageW(&mut message, Some(self.hwnd), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }

    /// `field_pid` is the process of the focused text field.
    pub(super) fn copy_selection(&mut self, field_pid: u32) -> Option<String> {
        if self.hwnd.is_invalid() || !same_target(&self.target, &super::focus()) {
            return None;
        }
        self.state.get_mut().target_pids.push(field_pid);
        let (snapshot, before) = {
            let _open = Open::new(self.hwnd)?;
            // Reading delayed formats can itself advance the counter.
            let snapshot = save_open();
            (snapshot, sequence())
        };
        copy_if_unchanged(before, sequence(), || {
            send_keys(&self.target, &[VK_CONTROL, VIRTUAL_KEY(b'C' as u16)])
        })?;
        let deadline = std::time::Instant::now() + Duration::from_millis(700);
        while sequence() == before {
            if std::time::Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.take_copy(snapshot)
    }

    /// Reads the text the target just copied and brings back what the user had copied before.
    fn take_copy(&mut self, snapshot: Vec<Format>) -> Option<String> {
        // The target holds the clipboard open until its copy is complete, and a clipboard manager
        // may read it next. The user's own copy is gone already, so this waits as a restore does.
        let Some(_open) = Open::within(self.hwnd, RESTORE_TRIES) else {
            log::warn!("The clipboard was busy after a copy of the selection");
            return None;
        };
        let mut owner_pid = 0;
        // SAFETY: Ownership is read only, with the clipboard open, so it cannot change before the restore.
        unsafe {
            if let Ok(owner) = GetClipboardOwner() {
                GetWindowThreadProcessId(owner, Some(&mut owner_pid));
            }
        }
        if !self.state.get_mut().target_pids.contains(&owner_pid) {
            // Some apps copy without an owner window. The copy keys were just sent, so this is
            // their answer: it is not safe to use, but the user's own copy comes back.
            if owner_pid == 0 {
                restore_open(snapshot);
            }
            return None;
        }
        // SAFETY: Clipboard memory remains valid and locked until the copied UTF-16 units are owned.
        let text = (|| unsafe {
            let handle = GetClipboardData(UNICODE).ok()?;
            let global = HGLOBAL(handle.0);
            let units = GlobalSize(global) / size_of::<u16>();
            let data = GlobalLock(global).cast::<u16>();
            if data.is_null() {
                return None;
            }
            let data_slice = std::slice::from_raw_parts(data, units);
            let end = data_slice
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(units);
            let text = String::from_utf16_lossy(&data_slice[..end]);
            let _ = GlobalUnlock(global);
            (!text.is_empty()).then_some(text)
        })();
        // The clipboard is still open, so a newer copy cannot be overwritten.
        restore_open(snapshot);
        text
    }
}

impl Backend for Board {
    /// The formats stay in the board: [`Board::write`] saves them.
    type Snapshot = ();

    fn guard(&mut self) -> Option<Block> {
        let field = focused_field()?;
        self.state.get_mut().target_pids.push(field.pid);
        field.password.then_some(Block::SecureField)
    }

    /// Only marks the paste. The write saves the clipboard and replaces it in one go, so a copy
    /// that another program makes in between cannot get lost.
    fn snapshot(&mut self, _selection: Selection) {
        self.paste = true;
    }

    fn write(&mut self, _selection: Selection, text: &str) -> Result<(), String> {
        if self.hwnd.is_invalid() {
            return Err("The clipboard window is missing.".into());
        }
        let _open = Open::new(self.hwnd).ok_or("The clipboard is busy.")?;
        if self.paste {
            self.saved = save_open();
        }
        {
            let state = self.state.get_mut();
            state.text = text.encode_utf16().chain(Some(0)).collect();
            state.receipts = Receipts::default();
            state.rendered = false;
            state.sent_at = None;
        }
        // SAFETY: This window owns the open clipboard; its callback supplies the delayed format.
        unsafe {
            EmptyClipboard().map_err(|error| error.to_string())?;
            if self.paste {
                keep_out_of_history();
            }
            // A null handle is the successful delayed-render path; the wrapper treats it as an error.
            let _ = SetClipboardData(UNICODE, None);
        }
        Ok(())
    }

    fn send_chord(&mut self, chord: Chord) -> Result<(), ChordError> {
        self.pump();
        if !self.still_ours(chord.selection()) {
            // The keys would paste the other program's text.
            log::warn!("Another program copied before the paste");
            return Err(ChordError::Unavailable);
        }
        self.state.get_mut().sent_at = Some(super::super::mono_ms());
        if chord == Chord::ShiftInsert && is_windows_console(&self.target.classes) {
            return console_paste(&self.target);
        }
        send_keys(&self.target, chord_keys(chord))
    }

    fn receipts(&mut self) -> Receipts {
        self.pump();
        let mut state = self.state.borrow_mut();
        let now = super::super::mono_ms();
        if state.rendered
            && state.receipts.first.is_none()
            && state
                .sent_at
                .is_some_and(|sent| now >= sent + UNSEEN_READ_MS)
        {
            state.receipts = Receipts {
                first: Some(now),
                last: Some(now),
            };
        }
        state.receipts
    }

    /// Every copy by another program takes the clipboard over. The clipboard's change counter
    /// says less: Windows also raises it when it closes the clipboard and when it takes our text.
    fn still_ours(&mut self, _selection: Selection) -> bool {
        // SAFETY: The call only reads the owner.
        unsafe { GetClipboardOwner() }.ok() == Some(self.hwnd)
    }

    fn restore(&mut self, _selection: Selection, (): Self::Snapshot) {
        let Some(_open) = Open::within(self.hwnd, RESTORE_TRIES) else {
            log::warn!("The clipboard was busy during restore");
            return;
        };
        if self.still_ours(Selection::Clipboard) {
            restore_open(std::mem::take(&mut self.saved));
        }
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        if self.hwnd.is_invalid() {
            return;
        }
        if let Some(_open) = Open::new(self.hwnd) {
            // SAFETY: The clipboard is open; a kept copy must become real data before its owner window goes away.
            unsafe {
                if GetClipboardOwner().ok() == Some(self.hwnd) && !self.state.borrow().rendered {
                    render(&mut self.state.borrow_mut());
                }
            }
        }
        // SAFETY: This thread created the window and its boxed state is still live during destruction.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

fn copyable_format(format: u32) -> bool {
    format != 128 && !(0x300..=0x3ff).contains(&format) && u16::try_from(format).is_ok()
}

/// Copies every format of the clipboard, which the caller holds open.
fn save_open() -> Vec<Format> {
    let mut formats = Vec::new();
    let mut format = 0;
    // SAFETY: The clipboard is open; each duplicate is independent of the clipboard owner's handle.
    unsafe {
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            if !copyable_format(format) {
                continue;
            }
            let Ok(handle) = GetClipboardData(format) else {
                log::debug!("The clipboard format {format} has no data to save");
                continue;
            };
            let duplicate =
                OleDuplicateData(handle, CLIPBOARD_FORMAT(format as u16), GMEM_MOVEABLE);
            if duplicate.is_invalid() {
                log::warn!("The clipboard format {format} could not be saved");
            } else {
                formats.push(Format {
                    format,
                    handle: duplicate,
                });
            }
        }
    }
    formats
}

/// Marks the text on the open clipboard as passing through. The clipboard history (Win+V), the
/// cloud clipboard, and clipboard managers skip it, so dictated text stays on this PC.
fn keep_out_of_history() {
    // SAFETY: The caller holds the clipboard open and owns it. The memory goes to Windows only on success.
    unsafe {
        let format = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size_of::<u32>()) else {
            return;
        };
        if format == 0 || SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
            let _ = GlobalFree(Some(memory));
        }
    }
}

fn restore_open(snapshot: Vec<Format>) {
    // SAFETY: The caller holds the clipboard open. Successful transfers give Windows ownership of each handle.
    unsafe {
        if let Err(error) = EmptyClipboard() {
            log::warn!("Could not clear the clipboard during restore: {error}");
            return;
        }
        for mut format in snapshot {
            if SetClipboardData(format.format, Some(format.handle)).is_ok() {
                format.handle = HANDLE::default();
            } else {
                log::warn!("Could not restore clipboard format {}", format.format);
            }
        }
    }
}

fn render(state: &mut State) {
    if state.rendered || state.text.is_empty() {
        return;
    }
    // SAFETY: The movable allocation holds the complete UTF-16 string and transfers to Windows only on success.
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, state.text.len() * size_of::<u16>()) else {
            return;
        };
        let data = GlobalLock(memory).cast::<u16>();
        if data.is_null() {
            let _ = GlobalFree(Some(memory));
            return;
        }
        std::ptr::copy_nonoverlapping(state.text.as_ptr(), data, state.text.len());
        let _ = GlobalUnlock(memory);
        if SetClipboardData(UNICODE, Some(HANDLE(memory.0))).is_ok() {
            state.rendered = true;
        } else {
            let _ = GlobalFree(Some(memory));
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Windows invokes this callback with valid message pointers. User data is our live boxed State.
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<State>;
        if !state.is_null() {
            if message == WM_RENDERFORMAT && wparam.0 as u32 == UNICODE {
                let Ok(mut state) = (*state).try_borrow_mut() else {
                    return LRESULT(0);
                };
                let mut reader = 0;
                if let Ok(window) = GetOpenClipboardWindow() {
                    GetWindowThreadProcessId(window, Some(&mut reader));
                }
                render(&mut state);
                // A program may open the clipboard with no window, which leaves the reader unknown.
                let target = reader == 0 || state.target_pids.contains(&reader);
                if state.rendered && state.sent_at.is_some() && target {
                    let now = super::super::mono_ms();
                    state.receipts.first.get_or_insert(now);
                    state.receipts.last = Some(now);
                }
                return LRESULT(0);
            }
            if message == WM_RENDERALLFORMATS {
                if let Some(_open) = Open::new(hwnd)
                    && GetClipboardOwner().ok() == Some(hwnd)
                    && let Ok(mut state) = (*state).try_borrow_mut()
                {
                    render(&mut state);
                }
                return LRESULT(0);
            }
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the clipboard as a target does.
    fn read(board: &Board) -> String {
        let _open = Open::within(board.hwnd, RESTORE_TRIES).unwrap();
        // SAFETY: The clipboard is open and its text ends with a zero.
        unsafe {
            let global = HGLOBAL(GetClipboardData(UNICODE).unwrap().0);
            let text = windows::core::PCWSTR(GlobalLock(global).cast::<u16>())
                .to_string()
                .unwrap();
            let _ = GlobalUnlock(global);
            text
        }
    }

    /// The real clipboard, for one test at a time. What the user had copied comes back at the end,
    /// also after a failed test.
    struct Desk {
        window: Board,
        before: Vec<Format>,
        _one: std::sync::MutexGuard<'static, ()>,
    }

    impl Desk {
        fn new() -> Self {
            static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let one = ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let window = Board::new(Target::default());
            let before = {
                let _open = Open::within(window.hwnd, RESTORE_TRIES).unwrap();
                save_open()
            };
            Self {
                window,
                before,
                _one: one,
            }
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            if let Some(_open) = Open::within(self.window.hwnd, RESTORE_TRIES) {
                restore_open(std::mem::take(&mut self.before));
            }
        }
    }

    /// A clipboard manager opens the clipboard and asks for our text while we want it back.
    #[test]
    fn a_program_that_reads_our_text_does_not_block_the_restore() {
        let _desk = Desk::new();
        let mut other = Board::new(Target::default());
        other.write(Selection::Clipboard, "an old copy").unwrap();
        let mut ours = Board::new(Target::default());
        ours.snapshot(Selection::Clipboard);
        ours.write(Selection::Clipboard, "dictated").unwrap();
        let (opened, wait) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let manager = Board::new(Target::default());
            let _open = Open::within(manager.hwnd, RESTORE_TRIES).unwrap();
            opened.send(()).unwrap();
            // SAFETY: The clipboard is open. The call waits until the owner gives the text.
            unsafe { GetClipboardData(UNICODE) }.is_ok()
        });
        wait.recv().unwrap();
        ours.restore(Selection::Clipboard, ());
        assert!(reader.join().unwrap(), "the manager got the text");
        assert_eq!(read(&ours), "an old copy");
    }

    /// An app that copies a long selection, or a clipboard manager, keeps the clipboard open.
    #[test]
    fn a_slow_copy_of_the_selection_does_not_cost_the_earlier_copy() {
        let _desk = Desk::new();
        for owned in [true, false] {
            let mut other = Board::new(Target::default());
            other.write(Selection::Clipboard, "an old copy").unwrap();
            assert_eq!(read(&other), "an old copy");
            let mut ours = Board::new(Target::default());
            ours.state.get_mut().target_pids.push(std::process::id());
            let snapshot = {
                let _open = Open::within(ours.hwnd, RESTORE_TRIES).unwrap();
                save_open()
            };
            let (copied, wait) = std::sync::mpsc::channel();
            let (finish, finished) = std::sync::mpsc::channel::<()>();
            let app = std::thread::spawn(move || {
                let mut app = Board::new(Target::default());
                let open = Open::within(if owned { app.hwnd } else { HWND::default() }, 200);
                // SAFETY: The clipboard is open on this thread.
                unsafe { EmptyClipboard() }.unwrap();
                app.state.get_mut().text = "selected".encode_utf16().chain(Some(0)).collect();
                render(app.state.get_mut());
                copied.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(300));
                drop(open);
                let _ = finished.recv();
            });
            wait.recv().unwrap();
            let text = ours.take_copy(snapshot);
            assert_eq!(text.as_deref(), owned.then_some("selected"));
            assert_eq!(read(&ours), "an old copy", "owned: {owned}");
            drop(finish);
            app.join().unwrap();
        }
    }

    #[test]
    fn a_newer_copy_between_snapshot_and_ctrl_c_is_left_alone() {
        for (before, now) in [(10, 11), (0, 0), (10, 0)] {
            assert!(copy_if_unchanged(before, now, || panic!("unexpected Ctrl+C")).is_none());
        }
        assert_eq!(copy_if_unchanged(10, 10, || Ok(())), Some(()));
        assert_eq!(
            copy_if_unchanged(10, 10, || Err(ChordError::Unavailable)),
            None
        );
    }

    #[test]
    fn the_text_stays_ours_until_another_program_copies() {
        // One window plays Hushpen and one plays the other program, on the real clipboard.
        let _desk = Desk::new();
        let mut other = Board::new(Target::default());
        other.write(Selection::Clipboard, "an old copy").unwrap();
        assert_eq!(read(&other), "an old copy");

        let mut ours = Board::new(Target::default());
        ours.snapshot(Selection::Clipboard);
        ours.write(Selection::Clipboard, "dictated").unwrap();
        assert!(ours.still_ours(Selection::Clipboard), "after the write");
        assert_eq!(read(&other), "dictated");
        assert!(ours.still_ours(Selection::Clipboard), "after a read");
        ours.restore(Selection::Clipboard, ());
        assert_eq!(read(&ours), "an old copy");

        ours.write(Selection::Clipboard, "dictated").unwrap();
        other.write(Selection::Clipboard, "a new copy").unwrap();
        assert!(!ours.still_ours(Selection::Clipboard));
        ours.restore(Selection::Clipboard, ());
        assert_eq!(read(&other), "a new copy");
    }

    #[test]
    fn only_copyable_formats_are_saved() {
        for format in [
            1, 2, 3, 8, 9, 13, 14, 15, 17, 129, 130, 131, 142, 0xc001, 0xffff,
        ] {
            assert!(copyable_format(format), "{format}");
        }
        for format in [128, 0x300, 0x3ff, 0x10000] {
            assert!(!copyable_format(format), "{format}");
        }
    }
}
