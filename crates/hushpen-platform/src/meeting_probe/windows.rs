//! The active WASAPI sessions of every microphone, and the programs behind them.
#![allow(unsafe_code)]

use super::tree::Tree;
use hushpen_core::meeting::{Probe, Program, Snapshot, needs_titles};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, EDataFlow, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{BOOL, Interface};

/// How long the list of devices counts. A look at a running device costs a small part of what
/// opening it costs, and a new one may wait this long.
const DEVICES_FOR: Duration = Duration::from_secs(10);

/// It keeps what costs the most between two looks: the open devices and the process list.
#[derive(Default)]
pub struct WindowsProbe {
    devices: Option<Devices>,
    known: Option<Known>,
    /// The last field, because the devices go before COM does.
    com: Option<Com>,
}

struct Devices {
    since: Instant,
    all: IMMDeviceEnumerator,
    recording: Vec<IAudioSessionManager2>,
    /// Opened when a program records.
    playing: Option<Vec<IAudioSessionManager2>>,
}

/// The process list from when these programs were first seen with sound.
struct Known {
    ids: BTreeSet<u32>,
    tree: Tree,
}

struct Com;

impl Com {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: a successful call is balanced by the drop, on the same thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: `new` initialized COM on this thread.
        unsafe { CoUninitialize() };
    }
}

impl Probe for WindowsProbe {
    fn snapshot(&mut self) -> Snapshot {
        self.look().unwrap_or_else(|error| {
            log::debug!("the microphone sessions could not be read: {error}");
            self.devices = None;
            Snapshot::default()
        })
    }
}

impl WindowsProbe {
    fn look(&mut self) -> windows::core::Result<Snapshot> {
        if self.com.is_none() {
            self.com = Some(Com::new()?);
        }
        let devices = match self.devices.take() {
            Some(devices) if devices.since.elapsed() < DEVICES_FOR => devices,
            _ => Devices::open()?,
        };
        let devices = self.devices.insert(devices);
        let recording = active(&devices.recording);
        if recording.is_empty() {
            self.known = None;
            return Ok(Snapshot::default());
        }
        if devices.playing.is_none() {
            devices.playing = Some(open(&devices.all, eRender)?);
        }
        let playing = active(devices.playing.as_deref().unwrap_or_default());
        let ids = recording.union(&playing).copied().collect();
        let known = match self.known.take() {
            Some(known) if known.ids == ids => known,
            _ => Known {
                ids,
                tree: processes()?,
            },
        };
        let tree = &self.known.insert(known).tree;
        Ok(Snapshot {
            using_mic: programs(tree, &recording, &playing),
            in_call: false,
        })
    }
}

fn programs(tree: &Tree, recording: &BTreeSet<u32>, playing: &BTreeSet<u32>) -> Vec<Program> {
    let own = std::process::id();
    let roots: BTreeSet<u32> = recording
        .iter()
        .filter(|id| **id != 0 && !tree.is_under(**id, own))
        .map(|id| tree.root(*id))
        .collect();
    let playing: BTreeSet<u32> = playing.iter().map(|id| tree.root(*id)).collect();
    roots
        .into_iter()
        .filter_map(|root| {
            let name = tree.name(root)?.to_owned();
            Some(Program {
                titles: if needs_titles(&name) {
                    titles(tree, root)
                } else {
                    Vec::new()
                },
                playing: playing.contains(&root),
                process: root,
                name,
            })
        })
        .collect()
}

impl Devices {
    fn open() -> windows::core::Result<Self> {
        // SAFETY: COM runs on this thread and every interface stays on it.
        let all: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        Ok(Self {
            since: Instant::now(),
            recording: open(&all, eCapture)?,
            playing: None,
            all,
        })
    }
}

fn open(
    devices: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> windows::core::Result<Vec<IAudioSessionManager2>> {
    // SAFETY: the interfaces are live on this thread, and every index is below its count.
    unsafe {
        let all = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let opened = (0..all.GetCount()?).filter_map(|n| {
            // A device that is unplugged during the walk has no sessions.
            all.Item(n).ok()?.Activate(CLSCTX_ALL, None).ok()
        });
        Ok(opened.collect())
    }
}

/// The processes with a running stream on any of these devices.
fn active(devices: &[IAudioSessionManager2]) -> BTreeSet<u32> {
    let mut found = BTreeSet::new();
    // SAFETY: the interfaces are live on this thread, and every index is below its count.
    unsafe {
        for manager in devices {
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                continue;
            };
            for n in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(session) = sessions.GetSession(n) else {
                    continue;
                };
                if session.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                if let Ok(session) = session.cast::<IAudioSessionControl2>()
                    && let Ok(id) = session.GetProcessId()
                {
                    found.insert(id);
                }
            }
        }
    }
    found
}

fn processes() -> windows::core::Result<Tree> {
    let mut tree = Tree::default();
    // SAFETY: the snapshot is closed once, and the entry has the size Windows asks for.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let name = &entry.szExeFile;
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            let name = String::from_utf16_lossy(&name[..end]);
            tree.processes
                .insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    Ok(tree)
}

struct Search<'a> {
    tree: &'a Tree,
    root: u32,
    titles: Vec<String>,
}

/// The titles of the visible windows of a program.
fn titles(tree: &Tree, root: u32) -> Vec<String> {
    let mut search = Search {
        tree,
        root,
        titles: Vec::new(),
    };
    // SAFETY: `search` outlives the call, which runs `visit` on this thread only.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut search) as isize)) };
    search.titles
}

extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
    // SAFETY: `titles` passes a live `Search` and nothing else uses it during the walk.
    // GetWindowTextW reads the title of another program without waiting for it.
    unsafe {
        let search = &mut *(search.0 as *mut Search<'_>);
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        if id != 0 && IsWindowVisible(window).as_bool() && search.tree.root(id) == search.root {
            let mut text = [0u16; 512];
            let length = GetWindowTextW(window, &mut text).max(0) as usize;
            if length > 0 {
                search
                    .titles
                    .push(String::from_utf16_lossy(&text[..length]));
            }
        }
    }
    true.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_real_process_list_has_this_test_and_its_parent() {
        let tree = processes().unwrap();
        let own = std::process::id();
        assert!(tree.name(own).is_some_and(|name| name.ends_with(".exe")));
        assert!(tree.is_under(own, own));
        assert!(tree.processes.len() > 10);
    }

    /// Runs with or without sound devices; the own process never counts.
    #[test]
    fn a_look_works_on_any_computer_and_leaves_this_app_out() {
        let own = std::process::id();
        let mut probe = WindowsProbe::default();
        for _ in 0..3 {
            let seen = probe.snapshot();
            assert!(seen.using_mic.iter().all(|program| program.process != own));
        }
    }
}
