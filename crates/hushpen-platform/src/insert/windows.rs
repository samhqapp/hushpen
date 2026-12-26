//! Windows insertion, guarded by foreground window, process, and integrity level.

#![allow(unsafe_code)]

mod clipboard;
mod field;

use super::{FieldWatch, Inserter, Target, UndoError, plan, undo_guard};
use crate::keyboard_layout::OWN_KEYS;
use clipboard::Board;
use hushpen_core::insert::flow::{self, ChordError, Request, Step};
use hushpen_core::insert::{Chord, Overrides, Report, choose_windows, is_terminal};
use std::mem::size_of;
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, UIA_TextPatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_INSERT,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_SYSCOMMAND,
};
use windows::core::PWSTR;

#[derive(Default)]
pub(super) struct WindowsInserter {
    one_at_a_time: Mutex<()>,
}

impl Inserter for WindowsInserter {
    fn target(&self) -> Target {
        focus()
    }

    fn insert(
        &self,
        text: &str,
        target: &Target,
        overrides: &Overrides,
        observe: &mut dyn FnMut(Step<'_>),
    ) -> Report {
        let _lock = self.one_at_a_time.lock().unwrap_or_else(|p| p.into_inner());
        let (method, copy_note) = plan(target, |target| choose_windows(&target.classes, overrides));
        let mut board = Board::new(target.clone());
        flow::run(
            &mut board,
            &super::SystemClock,
            &Request {
                text,
                target: &target.label,
                method,
                copy_note,
            },
            observe,
        )
    }

    fn selection(&self, target: &Target) -> Option<String> {
        let _lock = self.one_at_a_time.lock().unwrap_or_else(|p| p.into_inner());
        if !same_target(target, &focus()) || target.own {
            return None;
        }
        let field = focused_field()?;
        if field.password {
            return None;
        }
        if let Some(text) = field.text {
            return Some(text);
        }
        // Ctrl+C with nothing selected stops the command that runs in a terminal.
        if is_terminal(&target.classes) {
            return None;
        }
        Board::new(target.clone()).copy_selection(field.pid)
    }

    fn undo(&self, target: &Target) -> Result<(), UndoError> {
        let _lock = self.one_at_a_time.lock().unwrap_or_else(|p| p.into_inner());
        undo_guard(target, &focus())?;
        send_keys(target, &[VK_CONTROL, VIRTUAL_KEY(b'Z' as u16)]).map_err(|error| match error {
            ChordError::HigherIntegrity | ChordError::NoPermission => UndoError::NoPermission,
            ChordError::Unavailable => UndoError::Unavailable,
        })
    }

    fn watch(&self, target: &Target) -> Option<Box<dyn FieldWatch>> {
        field::watch(target)
    }
}

fn focus() -> Target {
    // SAFETY: These queries accept a null foreground window and write only to local buffers.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return Target::default();
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut class = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..len]);
        let exe = process_name(pid).unwrap_or_default();
        Target {
            window: Some(hwnd.0 as usize as u64),
            label: if exe.is_empty() {
                class.clone()
            } else {
                exe.clone()
            },
            classes: vec![exe, class, format!("pid:{pid}")],
            own: pid == GetCurrentProcessId(),
        }
    }
}

fn process_name(pid: u32) -> Option<String> {
    // SAFETY: The process is opened for queries only; the buffer and length cover the full path.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 32768];
        let mut len = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        let path = String::from_utf16_lossy(&buffer[..len as usize]);
        Some(path.rsplit(['\\', '/']).next()?.to_owned())
    }
}

fn process_id(target: &Target) -> Option<u32> {
    target
        .classes
        .iter()
        .find_map(|class| class.strip_prefix("pid:")?.parse().ok())
}

fn same_target(target: &Target, now: &Target) -> bool {
    target.window.is_some()
        && target.window == now.window
        && process_id(target).is_some()
        && process_id(target) == process_id(now)
        && !now.own
}

fn integrity(process: HANDLE) -> Option<u32> {
    // SAFETY: Token storage is pointer-aligned and remains live while its embedded SID is read.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut bytes = 0;
        let _ = GetTokenInformation(token, TokenIntegrityLevel, None, 0, &mut bytes);
        let mut storage = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        let result = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(storage.as_mut_ptr().cast()),
            bytes,
            &mut bytes,
        );
        let _ = CloseHandle(token);
        result.ok()?;
        if (bytes as usize) < size_of::<TOKEN_MANDATORY_LABEL>() {
            return None;
        }
        let label = &*storage.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let count = *GetSidSubAuthorityCount(label.Label.Sid);
        if count == 0 {
            return None;
        }
        Some(*GetSidSubAuthority(label.Label.Sid, u32::from(count - 1)))
    }
}

fn target_integrity(target: &Target) -> Result<(), ChordError> {
    let pid = process_id(target).ok_or(ChordError::Unavailable)?;
    // SAFETY: Both handles permit token queries; the owned target process handle is closed once.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .map_err(|_| ChordError::Unavailable)?;
        let target = integrity(process);
        let _ = CloseHandle(process);
        match (integrity(GetCurrentProcess()), target) {
            (Some(ours), Some(theirs)) if theirs > ours => Err(ChordError::HigherIntegrity),
            (Some(_), Some(_)) => Ok(()),
            _ => Err(ChordError::Unavailable),
        }
    }
}

struct Field {
    /// The process that draws the field. A web view or a Store app is not the window's process.
    pid: u32,
    password: bool,
    text: Option<String>,
}

pub(crate) struct Com(bool);
impl Com {
    pub(crate) fn start() -> Option<Self> {
        // SAFETY: This thread balances each successful COM initialization with one uninitialization.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            Some(Self(true))
        } else if result.0 == 0x80010106u32 as i32 {
            Some(Self(false))
        } else {
            None
        }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: This guard owns a successful initialization on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Runs `read` with the element that has the keyboard focus. The callers check that the target
/// window is in front.
fn with_focused<T>(
    read: impl FnOnce(&IUIAutomation, &IUIAutomationElement) -> Option<T>,
) -> Option<T> {
    let _com = Com::start()?;
    // SAFETY: COM is initialized on this thread and the interfaces do not escape `read`.
    let (automation, element) = unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let element = automation.GetFocusedElement().ok()?;
        (automation, element)
    };
    read(&automation, &element)
}

fn focused_field() -> Option<Field> {
    // SAFETY: `with_focused` keeps COM initialized while the interfaces are used.
    with_focused(|_, element| unsafe {
        let pid = u32::try_from(element.CurrentProcessId().ok()?).ok()?;
        let password = element.CurrentIsPassword().ok()?.as_bool();
        let text = if password {
            None
        } else {
            (|| {
                let pattern: IUIAutomationTextPattern =
                    element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
                let selection = pattern.GetSelection().ok()?;
                let mut text = String::new();
                for index in 0..selection.Length().ok()? {
                    text.push_str(
                        &selection
                            .GetElement(index)
                            .ok()?
                            .GetText(-1)
                            .ok()?
                            .to_string(),
                    );
                }
                (!text.is_empty()).then_some(text)
            })()
        };
        Some(Field {
            pid,
            password,
            text,
        })
    })
}

/// The modifiers that change what a chord does while they are held.
const MODIFIERS: [VIRTUAL_KEY; 6] = [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];

fn input(key: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    // Without the flag Windows takes the right Alt key for the left one, and Insert for the 0 of
    // the number pad.
    if [VK_RMENU, VK_LWIN, VK_RWIN, VK_INSERT].contains(&key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                dwExtraInfo: OWN_KEYS,
                ..Default::default()
            },
        },
    }
}

/// The key events of a chord, each with whether the key comes up. The user may hold a modifier:
/// the Command Mode keys, or the hold key of the next dictation. Those come up for the chord and
/// go down again, inside the chord's own modifier: an Alt or a Windows key that comes up alone
/// opens a menu.
fn chord_events(keys: &[VIRTUAL_KEY], held: &[VIRTUAL_KEY]) -> Vec<(VIRTUAL_KEY, bool)> {
    let Some((lead, rest)) = keys.split_first() else {
        return Vec::new();
    };
    let mut events = vec![(*lead, false)];
    if !held.is_empty() {
        events.extend(held.iter().map(|key| (*key, true)));
        // On a layout with AltGr the right Alt key takes Ctrl up with it.
        events.push((*lead, false));
    }
    events.extend(rest.iter().map(|key| (*key, false)));
    events.extend(rest.iter().rev().map(|key| (*key, true)));
    events.extend(held.iter().map(|key| (*key, false)));
    events.push((*lead, true));
    events
}

fn send_keys(target: &Target, keys: &[VIRTUAL_KEY]) -> Result<(), ChordError> {
    target_integrity(target)?;
    if !same_target(target, &focus()) {
        return Err(ChordError::Unavailable);
    }
    let field = focused_field().ok_or(ChordError::Unavailable)?;
    if field.password {
        return Err(ChordError::NoPermission);
    }
    let held: Vec<_> = MODIFIERS
        .into_iter()
        // SAFETY: Key-state queries have no side effects and use defined virtual-key codes.
        .filter(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
        .collect();
    let events: Vec<_> = chord_events(keys, &held)
        .into_iter()
        .map(|(key, up)| input(key, up))
        .collect();
    if !same_target(target, &focus()) {
        return Err(ChordError::Unavailable);
    }
    // SAFETY: The input slice contains complete keyboard events with matching releases.
    let sent = unsafe { SendInput(&events, size_of::<INPUT>() as i32) };
    if sent as usize == events.len() {
        return Ok(());
    }
    let released: Vec<_> = keys.iter().rev().map(|key| input(*key, true)).collect();
    // SAFETY: The recovery releases only the keys this operation attempted to press.
    let _ = unsafe { SendInput(&released, size_of::<INPUT>() as i32) };
    Err(ChordError::Unavailable)
}

/// Paste in the classic console's own menu. While a program such as ssh or vim reads the keys
/// raw, the console hands it every paste key, and only this command still pastes.
fn console_paste(target: &Target) -> Result<(), ChordError> {
    const ID_CONSOLE_PASTE: usize = 0xfff1;
    target_integrity(target)?;
    let now = focus();
    let window = now.window.filter(|_| same_target(target, &now));
    let hwnd = HWND(window.ok_or(ChordError::Unavailable)? as usize as *mut _);
    // SAFETY: The message carries no pointer, and a window that closed only fails the call.
    unsafe {
        PostMessageW(
            Some(hwnd),
            WM_SYSCOMMAND,
            WPARAM(ID_CONSOLE_PASTE),
            LPARAM(0),
        )
    }
    .map_err(|_| ChordError::Unavailable)
}

fn chord_keys(chord: Chord) -> &'static [VIRTUAL_KEY] {
    match chord {
        Chord::CtrlShiftV => &[VK_CONTROL, VK_SHIFT, VIRTUAL_KEY(b'V' as u16)],
        Chord::ShiftInsert => &[VK_SHIFT, VK_INSERT],
        Chord::CtrlV | Chord::CmdV => &[VK_CONTROL, VIRTUAL_KEY(b'V' as u16)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_window_with_a_new_process_is_not_the_target() {
        let target = Target {
            window: Some(5),
            classes: vec!["pid:10".into()],
            ..Default::default()
        };
        assert!(same_target(&target, &target));
        let mut other = target.clone();
        other.classes = vec!["pid:11".into()];
        assert!(!same_target(&target, &other));
        other = target.clone();
        other.own = true;
        assert!(!same_target(&target, &other));
        assert!(!same_target(&Target::default(), &Target::default()));
    }

    #[test]
    fn a_held_modifier_comes_up_inside_the_chord_and_goes_down_again() {
        let paste = chord_keys(Chord::CtrlV);
        let v = VIRTUAL_KEY(b'V' as u16);
        assert_eq!(
            chord_events(paste, &[]),
            [
                (VK_CONTROL, false),
                (v, false),
                (v, true),
                (VK_CONTROL, true)
            ]
        );
        assert_eq!(
            chord_events(paste, &[VK_RSHIFT, VK_RMENU]),
            [
                (VK_CONTROL, false),
                (VK_RSHIFT, true),
                (VK_RMENU, true),
                (VK_CONTROL, false),
                (v, false),
                (v, true),
                (VK_RSHIFT, false),
                (VK_RMENU, false),
                (VK_CONTROL, true)
            ]
        );
    }

    #[test]
    fn paste_chords_use_windows_virtual_keys() {
        assert_eq!(chord_keys(Chord::CtrlV), &[VK_CONTROL, VIRTUAL_KEY(0x56)]);
        assert_eq!(
            chord_keys(Chord::CtrlShiftV),
            &[VK_CONTROL, VK_SHIFT, VIRTUAL_KEY(0x56)]
        );
        assert_eq!(chord_keys(Chord::ShiftInsert), &[VK_SHIFT, VK_INSERT]);
    }
}
