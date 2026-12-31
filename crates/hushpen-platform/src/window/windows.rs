#![allow(unsafe_code)]

use super::{ChromeError, Frame, Layout, Pointer, ScreenRect, SizeLimits};
use std::mem::size_of;
use windows::Win32::Foundation::{
    GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SetLastError, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForWindow, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::Shell::{
    DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

const CHROME: usize = 1;
const OVERLAY: usize = 2;

fn fail(what: &str, error: impl std::fmt::Display) -> ChromeError {
    ChromeError::new(format!("{what}: {error}"))
}

fn hwnd(window: usize) -> Result<HWND, ChromeError> {
    let handle = HWND(window as *mut _);
    // SAFETY: IsWindow accepts an arbitrary handle and checks it without dereferencing it here.
    if window != 0 && unsafe { IsWindow(Some(handle)).as_bool() } {
        Ok(handle)
    } else {
        Err(ChromeError::new("the Windows window is no longer open"))
    }
}

/// What the invisible resize frame adds to the width and the height of a window that draws its
/// own title bar. Asked from the system, because the window itself tells it wrong while it is
/// minimized or on its way to another scale.
fn border(dpi: u32) -> (i32, i32) {
    // SAFETY: These calls read system values and take no pointer.
    let (x, y, padding) = unsafe {
        (
            GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi),
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi),
            GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi),
        )
    };
    (2 * (x + padding), y + padding)
}

fn track_sizes(limits: SizeLimits, scale: f32, border: (i32, i32)) -> (POINT, POINT) {
    let pixels = |value| (f32::from(value) * scale).round() as i32;
    let width = pixels(limits.width) + border.0;
    (
        POINT {
            x: width,
            y: pixels(limits.min_height) + border.1,
        },
        POINT {
            x: width,
            y: pixels(limits.max_height) + border.1,
        },
    )
}

pub(super) fn lock(window: usize, limits: SizeLimits) -> Result<(), ChromeError> {
    let handle = hwnd(window)?;
    // SAFETY: The handle belongs to this UI thread and its current style can be read.
    let style = unsafe { GetWindowLongPtrW(handle, GWL_STYLE) };
    set_style(handle, GWL_STYLE, style & !(WS_MAXIMIZEBOX.0 as isize))?;
    // SAFETY: The handle belongs to this UI thread. The style remains a valid style bitmask.
    unsafe {
        let mut old = 0;
        if GetWindowSubclass(handle, Some(subclass), CHROME, Some(&mut old)).as_bool() {
            *(old as *mut SizeLimits) = limits;
        } else {
            let data = Box::into_raw(Box::new(limits));
            if !SetWindowSubclass(handle, Some(subclass), CHROME, data as usize).as_bool() {
                drop(Box::from_raw(data));
                return Err(fail(
                    "limit the window size",
                    std::io::Error::last_os_error(),
                ));
            }
        }
        SetWindowPos(
            handle,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .map_err(|error| fail("apply the window style", error))?;
    }
    dark_title_bar(handle);
    Ok(())
}

pub(super) fn resize(window: usize, limits: SizeLimits) -> Result<(), ChromeError> {
    lock(window, limits)?;
    let handle = hwnd(window)?;
    let mut now = RECT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The handle is live, and both output buffers are sized and writable.
    let next = unsafe {
        GetWindowRect(handle, &mut now).map_err(|error| fail("read the window frame", error))?;
        let monitor = MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(fail("read the monitor", std::io::Error::last_os_error()));
        }
        track_sizes(limits, scale(handle), border(GetDpiForWindow(handle))).1
    };
    let at = |start: i32, end: i32, new: i32, first: i32, last: i32| {
        super::recentered(
            f64::from(start),
            f64::from(end - start),
            f64::from(new),
            f64::from(first),
            f64::from(last - first),
        ) as i32
    };
    let work = info.rcWork;
    // SAFETY: The handle is live; the call moves and sizes it without activation.
    unsafe {
        SetWindowPos(
            handle,
            None,
            at(now.left, now.right, next.x, work.left, work.right),
            at(now.top, now.bottom, next.y, work.top, work.bottom),
            next.x,
            next.y,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
    .map_err(|error| fail("resize the window", error))
}

unsafe extern "system" fn subclass(
    handle: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    if id == OVERLAY && message == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if id == CHROME && message == WM_SYSCOMMAND && wparam.0 & 0xfff0 == SC_MAXIMIZE as usize {
        return LRESULT(0);
    }
    if message == WM_NCDESTROY {
        // SAFETY: The subclass is removed once; only CHROME owns the Box stored in its reference data.
        unsafe {
            let _ = RemoveWindowSubclass(handle, Some(subclass), id);
            if id == CHROME {
                drop(Box::from_raw(data as *mut SizeLimits));
            }
        }
    }
    // SAFETY: Windows supplies this callback's message parameters; forward them to the next handler.
    let result = unsafe { DefSubclassProc(handle, message, wparam, lparam) };
    if id == CHROME && message == WM_GETMINMAXINFO && lparam.0 != 0 {
        // SAFETY: The live window owns the limits; WM_GETMINMAXINFO supplies a writable MINMAXINFO.
        unsafe {
            let limits = *(data as *const SizeLimits);
            let (min, max) = track_sizes(limits, scale(handle), border(GetDpiForWindow(handle)));
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            info.ptMinTrackSize = min;
            info.ptMaxTrackSize = max;
            info.ptMaxSize = max;
        }
    }
    if id == CHROME && matches!(message, WM_SETTINGCHANGE | WM_THEMECHANGED) {
        dark_title_bar(handle);
    }
    result
}

fn set_style(handle: HWND, index: WINDOW_LONG_PTR_INDEX, value: isize) -> Result<(), ChromeError> {
    // SAFETY: The caller supplies a live window and a style index, never a window-procedure address.
    unsafe {
        SetLastError(WIN32_ERROR(0));
        if SetWindowLongPtrW(handle, index, value) == 0 {
            let error = GetLastError();
            if error.0 != 0 {
                return Err(fail(
                    "set the window style",
                    std::io::Error::from_raw_os_error(error.0 as i32),
                ));
            }
        }
    }
    Ok(())
}

fn dark_title_bar(handle: HWND) {
    let mut light: u32 = 1;
    let mut bytes = size_of::<u32>() as u32;
    // SAFETY: The registry reads a DWORD into a sized buffer; DWM reads one i32 synchronously.
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut bytes),
        );
        let dark = i32::from(light == 0);
        if let Err(error) = DwmSetWindowAttribute(
            handle,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            size_of::<i32>() as u32,
        ) {
            log::debug!("the title bar appearance could not be set: {error}");
        }
    }
}

fn show_as(window: usize, command: SHOW_WINDOW_CMD) -> Result<(), ChromeError> {
    let handle = hwnd(window)?;
    // SAFETY: The handle is live; these show commands do not activate the window.
    let _ = unsafe { ShowWindow(handle, command) };
    Ok(())
}

pub(super) fn hide(window: usize) -> Result<(), ChromeError> {
    show_as(window, SW_HIDE)
}

pub(super) fn show(window: usize) -> Result<(), ChromeError> {
    show_as(window, SW_SHOWNOACTIVATE)
}

pub(super) fn minimize(window: usize) -> Result<(), ChromeError> {
    show_as(window, SW_SHOWMINNOACTIVE)
}

fn scale(handle: HWND) -> f32 {
    // SAFETY: Reading the DPI does not change this live window.
    let dpi = unsafe { GetDpiForWindow(handle) };
    dpi.max(96) as f32 / 96.0
}

unsafe extern "system" fn add_monitor(
    monitor: HMONITOR,
    _context: HDC,
    rect: *mut RECT,
    list: LPARAM,
) -> BOOL {
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: Windows calls this inside `monitors` with a live rectangle and the list passed there.
    unsafe {
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        (*(list.0 as *mut Vec<(RECT, f32)>)).push((*rect, dpi.max(96) as f32 / 96.0));
    }
    true.into()
}

/// Every monitor in pixels, with its scale.
fn monitors() -> Vec<(RECT, f32)> {
    let mut list = Vec::new();
    // SAFETY: The callback runs only during this call, while the list is live.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(add_monitor),
            LPARAM(&raw mut list as isize),
        )
    };
    list
}

/// The scale of the monitor the frame lies on, where the window may not be yet. The frame holds
/// pixels divided by that scale, so each monitor is asked with its own.
fn scale_for(frame: &Frame, current: f32, monitors: &[(RECT, f32)]) -> f32 {
    let x = frame.x as f32 + frame.width as f32 / 2.0;
    let y = frame.y as f32 + frame.height as f32 / 2.0;
    let holds = |(rect, scale): &&(RECT, f32)| {
        (rect.left as f32..rect.right as f32).contains(&(x * scale))
            && (rect.top as f32..rect.bottom as f32).contains(&(y * scale))
    };
    let mut scales = monitors.iter().filter(holds).map(|(_, scale)| *scale);
    let first = scales.next().unwrap_or(current);
    if scales.any(|scale| scale == current) {
        current
    } else {
        first
    }
}

/// Whether the window lies at `wanted` and no visible window lies over it.
fn rests_at(handle: HWND, wanted: &RECT) -> bool {
    let mut now = RECT::default();
    // SAFETY: The handle is live and the rectangle is writable.
    if unsafe { GetWindowRect(handle, &mut now) }.is_err() || now != *wanted {
        return false;
    }
    let mut above = handle;
    // The order can change while it is read, so the walk has an end.
    for _ in 0..256 {
        // SAFETY: GetWindow fails for a window that closed since, which ends the walk.
        let Ok(next) = (unsafe { GetWindow(above, GW_HWNDPREV) }) else {
            break;
        };
        let mut other = RECT::default();
        // SAFETY: Both calls check the handle, and the rectangle is writable.
        let shows =
            unsafe { IsWindowVisible(next).as_bool() && GetWindowRect(next, &mut other).is_ok() };
        if shows
            && other.left < now.right
            && now.left < other.right
            && other.top < now.bottom
            && now.top < other.bottom
        {
            return false;
        }
        above = next;
    }
    true
}

pub(super) fn place(window: usize, frame: Frame) -> Result<(), ChromeError> {
    let handle = hwnd(window)?;
    let scale = scale_for(&frame, scale(handle), &monitors());
    let pixels = |value: f32| (value * scale).round() as i32;
    let (left, top) = (pixels(frame.x as f32), pixels(frame.y as f32));
    let (width, height) = (pixels(frame.width as f32), pixels(frame.height as f32));
    // The bar asks 20 times a second while it rests, and each call wakes the drawing.
    let wanted = RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    };
    if rests_at(handle, &wanted) {
        return Ok(());
    }
    // SAFETY: The handle is live and the frame only moves/sizes it without activation.
    unsafe {
        SetWindowPos(
            handle,
            Some(HWND_TOPMOST),
            left,
            top,
            width,
            height,
            SWP_NOACTIVATE,
        )
    }
    .map_err(|error| fail("place the flow bar", error))
}

pub(super) fn pin(window: usize) -> Result<(), ChromeError> {
    let handle = hwnd(window)?;
    // SAFETY: The handle belongs to this UI thread and its current extended style can be read.
    let style = unsafe { GetWindowLongPtrW(handle, GWL_EXSTYLE) } as u32;
    set_style(
        handle,
        GWL_EXSTYLE,
        (style | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize,
    )?;
    // SAFETY: The handle belongs to this UI thread; the subclass has no allocated reference data.
    unsafe {
        if !SetWindowSubclass(handle, Some(subclass), OVERLAY, 0).as_bool() {
            return Err(fail(
                "keep the flow bar unfocused",
                std::io::Error::last_os_error(),
            ));
        }
        SetWindowPos(
            handle,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
        )
        .map_err(|error| fail("pin the flow bar", error))
    }
}

pub(super) fn hide_from_capture(window: usize, hidden: bool) -> Result<(), ChromeError> {
    let affinity = if hidden {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: The handle belongs to this process, which the call needs.
    unsafe { SetWindowDisplayAffinity(hwnd(window)?, affinity) }
        .map_err(|error| fail("keep the flow bar out of a shared screen", error))
}

pub(super) fn pointer(window: usize) -> Result<Pointer, ChromeError> {
    let handle = hwnd(window)?;
    let mut point = POINT::default();
    // SAFETY: The point is writable; GetAsyncKeyState reads the global button state.
    let left = unsafe {
        GetCursorPos(&mut point).map_err(|error| fail("read the pointer", error))?;
        GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
    };
    let scale = scale(handle);
    Ok(Pointer {
        x: point.x as f32 / scale,
        y: point.y as f32 / scale,
        left,
    })
}

pub(super) fn screens() -> Result<Layout, ChromeError> {
    let mut point = POINT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut dpi_x = 96;
    let mut dpi_y = 96;
    // SAFETY: All output buffers are sized and writable; the monitor comes from the current pointer.
    unsafe {
        GetCursorPos(&mut point).map_err(|error| fail("read the pointer", error))?;
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(fail("read the monitor", std::io::Error::last_os_error()));
        }
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
            .map_err(|error| fail("read the monitor scale", error))?;
    }
    let scale = dpi_x.max(96) as f32 / 96.0;
    // The work area: the Windows 11 taskbar is taller than the bar's gap to the screen edge.
    let rect = info.rcWork;
    let screen = ScreenRect {
        x: rect.left as f32 / scale,
        y: rect.top as f32 / scale,
        width: (rect.right - rect.left) as f32 / scale,
        height: (rect.bottom - rect.top) as f32 / scale,
    };
    Ok(Layout {
        screens: vec![screen],
        pointer: (point.x as f32 / scale, point.y as f32 / scale),
        desktop_width: screen.width,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_follow_dpi_and_keep_the_width_fixed() {
        let limits = SizeLimits {
            width: 940,
            min_height: 600,
            max_height: 900,
        };
        for (scale, border, width, min_height, max_height) in [
            (1.0, (0, 0), 940, 600, 900),
            (1.5, (16, 8), 1426, 908, 1358),
            (2.0, (16, 8), 1896, 1208, 1808),
        ] {
            let (min, max) = track_sizes(limits, scale, border);
            assert_eq!(
                (min.x, max.x, min.y, max.y),
                (width, width, min_height, max_height)
            );
        }
    }

    #[test]
    fn the_bar_takes_the_scale_of_the_monitor_it_goes_to() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let frame = |x, y| Frame {
            x,
            y,
            width: 118,
            height: 39,
        };
        // A 100% screen with a 200% one on its right.
        let two = [
            (rect(0, 0, 1920, 1080), 1.0),
            (rect(1920, 0, 5760, 2160), 2.0),
        ];
        assert_eq!(scale_for(&frame(300, 961), 2.0, &two), 1.0);
        assert_eq!(scale_for(&frame(1861, 961), 1.0, &two), 2.0);
        // Both screens hold this one with their own scale: the window stays where it is.
        assert_eq!(scale_for(&frame(1200, 500), 1.0, &two), 1.0);
        assert_eq!(scale_for(&frame(1200, 500), 2.0, &two), 2.0);
        assert_eq!(scale_for(&frame(-900, 0), 1.5, &two), 1.5);
    }

    #[test]
    fn a_minimized_window_keeps_its_width_limit() {
        // SAFETY: STATIC is a system class, and the window ends with this test's thread.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                956,
                608,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let limits = SizeLimits {
            width: 940,
            min_height: 600,
            max_height: 900,
        };
        lock(window.0 as usize, limits).unwrap();
        let widest = || {
            let mut info = MINMAXINFO::default();
            // SAFETY: The window is live, and the message fills the writable structure.
            unsafe {
                SendMessageW(
                    window,
                    WM_GETMINMAXINFO,
                    None,
                    Some(LPARAM(&raw mut info as isize)),
                );
            }
            info.ptMaxTrackSize.x
        };
        let before = widest();
        minimize(window.0 as usize).unwrap();
        // SAFETY: The window is live.
        assert!(unsafe { IsIconic(window) }.as_bool());
        assert_eq!(widest(), before);
        // SAFETY: The window belongs to this thread.
        unsafe { DestroyWindow(window) }.unwrap();
    }

    #[test]
    fn a_bar_at_rest_is_placed_again_only_when_something_covers_it() {
        let open = || {
            // SAFETY: STATIC is a system class, and the window ends with this test's thread.
            let window = unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .unwrap();
            show(window.0 as usize).unwrap();
            window
        };
        let frame = Frame {
            x: 40,
            y: 40,
            width: 118,
            height: 31,
        };
        let bar = open();
        place(bar.0 as usize, frame).unwrap();
        let mut at = RECT::default();
        // SAFETY: The window is live and the rectangle is writable.
        unsafe { GetWindowRect(bar, &mut at) }.unwrap();
        assert!(rests_at(bar, &at));
        assert!(!rests_at(bar, &RECT { left: 41, ..at }), "a new place");

        let other = open();
        place(other.0 as usize, frame).unwrap();
        assert!(!rests_at(bar, &at), "covered");
        place(bar.0 as usize, frame).unwrap();
        assert!(rests_at(bar, &at), "on top again");

        for (hidden, expected) in [(true, WDA_EXCLUDEFROMCAPTURE), (false, WDA_NONE)] {
            hide_from_capture(bar.0 as usize, hidden).unwrap();
            let mut affinity = 0;
            // SAFETY: The window is live and the value is writable.
            unsafe { GetWindowDisplayAffinity(bar, &mut affinity) }.unwrap();
            assert_eq!(affinity, expected.0);
        }
    }
}
