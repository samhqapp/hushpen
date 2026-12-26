//! The active WASAPI sessions of every microphone, and the programs behind them.
#![allow(unsafe_code)]

use super::tree::Tree;
use hushpen_core::meeting::{Probe, Program, Snapshot, needs_titles};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, S_FALSE};
use windows::Win32::Media::Audio::{
    AudioSessionState, AudioSessionStateActive, DEVICE_STATE_ACTIVE, EDataFlow,
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
    eCapture, eRender,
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
            self.known = None;
            Snapshot::default()
        })
    }
}

impl WindowsProbe {
    fn look(&mut self) -> windows::core::Result<Snapshot> {
        if self.com.is_none() {
            self.com = Some(Com::new()?);
        }
        let mut devices = match self.devices.take() {
            Some(devices) if devices.since.elapsed() < DEVICES_FOR => devices,
            _ => {
                // Process ids can be reused even when the list of ids looks unchanged.
                self.known = None;
                Devices::open()?
            }
        };
        // Keep results from the other devices when one is unplugged. Look for its
        // replacement on the next tick, including the first mic on a PC without one.
        let mut refresh = devices.recording.is_empty();
        let recording = active(&devices.recording, &mut refresh);
        let playing = if recording.is_empty() {
            BTreeSet::new()
        } else {
            // Playback shortens the wait for an offer, but a missing output must
            // never hide a live microphone.
            if devices.playing.is_none() {
                devices.playing = open(&devices.all, eRender).ok().filter(|v| !v.is_empty());
            }
            active(devices.playing.as_deref().unwrap_or_default(), &mut refresh)
        };
        if !refresh {
            self.devices = Some(devices);
        }
        if recording.is_empty() {
            self.known = None;
            return Ok(Snapshot::default());
        }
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
            using_mic: programs(tree, &recording, &playing, titles),
            in_call: false,
        })
    }
}

fn programs(
    tree: &Tree,
    recording: &BTreeSet<u32>,
    playing: &BTreeSet<u32>,
    titles: impl Fn(&Tree, u32) -> Vec<String>,
) -> Vec<Program> {
    let own = std::process::id();
    let roots = |ids: &BTreeSet<u32>| {
        ids.iter()
            .filter(|id| **id != 0 && !tree.is_under(**id, own))
            .map(|id| tree.root(*id))
            .collect::<BTreeSet<_>>()
    };
    let playing = roots(playing);
    roots(recording)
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
fn active(devices: &[IAudioSessionManager2], refresh: &mut bool) -> BTreeSet<u32> {
    let mut found = BTreeSet::new();
    // SAFETY: the interfaces are live on this thread, and every index is below its count.
    unsafe {
        for manager in devices {
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                *refresh = true;
                continue;
            };
            let Ok(count) = sessions.GetCount() else {
                *refresh = true;
                continue;
            };
            for n in 0..count {
                let Ok(session) = sessions.GetSession(n) else {
                    continue;
                };
                found.extend(active_process(session.GetState().ok(), || {
                    let session = session.cast::<IAudioSessionControl2>().ok()?;
                    Some((
                        session.IsSystemSoundsSession(),
                        session.GetProcessId().ok()?,
                    ))
                }));
            }
        }
    }
    found
}

fn active_process(
    state: Option<AudioSessionState>,
    owner: impl FnOnce() -> Option<(windows::core::HRESULT, u32)>,
) -> Option<u32> {
    if state != Some(AudioSessionStateActive) {
        return None;
    }
    let (system, id) = owner()?;
    (system == S_FALSE && id != 0).then_some(id)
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
    use hushpen_core::meeting::{App, Detector, Event};
    use windows::Win32::Foundation::{E_FAIL, S_OK};
    use windows::Win32::Media::Audio::{AudioSessionStateExpired, AudioSessionStateInactive};

    #[test]
    fn only_active_application_sessions_have_a_process() {
        for state in [
            None,
            Some(AudioSessionStateInactive),
            Some(AudioSessionStateExpired),
        ] {
            assert_eq!(active_process(state, || panic!("inactive session")), None);
        }
        let active = Some(AudioSessionStateActive);
        for owner in [None, Some((S_OK, 7)), Some((E_FAIL, 7)), Some((S_FALSE, 0))] {
            assert_eq!(active_process(active, || owner), None);
        }
        assert_eq!(active_process(active, || Some((S_FALSE, 7))), Some(7));
    }

    #[test]
    fn only_a_recording_program_can_start_a_call() {
        let mut tree = Tree::default();
        tree.processes.insert(1, (0, "Zoom.exe".into()));
        tree.processes
            .insert(2, (std::process::id(), "Discord.exe".into()));
        tree.processes.insert(3, (0, "chrome.exe".into()));
        let playing = BTreeSet::from([1, 2, 3]);
        for recording in [
            BTreeSet::new(),
            BTreeSet::from([0, 2, 99, std::process::id()]),
        ] {
            assert!(programs(&tree, &recording, &playing, |_, _| panic!()).is_empty());
        }
        let seen = programs(&tree, &BTreeSet::from([3]), &playing, |_, _| {
            vec!["Meet the team - Google Chrome".into()]
        });
        assert_eq!(seen.len(), 1);
        assert_eq!(hushpen_core::meeting::app_of(&seen[0]), None);
    }

    #[test]
    fn capture_and_playback_helpers_identify_one_call_and_its_loopback_target() {
        for (name, app) in [
            ("Zoom.exe", App::Zoom),
            ("ms-teams.exe", App::Teams),
            ("Teams.exe", App::Teams),
            ("Chrome.exe", App::Meet),
            ("msedge.exe", App::Meet),
            ("Discord.exe", App::Discord),
            ("slack.exe", App::Slack),
            ("CiscoCollabHost.exe", App::Webex),
        ] {
            let helper = if name == "ms-teams.exe" {
                "msedgewebview2.exe"
            } else {
                name
            };
            let mut tree = Tree::default();
            tree.processes.insert(1, (0, name.into()));
            tree.processes.insert(2, (1, helper.into()));
            tree.processes.insert(3, (1, helper.into()));
            let using_mic = programs(
                &tree,
                &BTreeSet::from([1, 2]),
                &BTreeSet::from([3]),
                |_, pid| {
                    assert_eq!(app, App::Meet);
                    assert_eq!(pid, 1);
                    vec!["Meet - abc-defg-hij".into()]
                },
            );
            assert_eq!(using_mic.len(), 1, "{name}");
            let snapshot = Snapshot {
                using_mic,
                in_call: false,
            };
            assert_eq!(snapshot.process_of(app), Some(1), "{name}");
            let mut detector = Detector::default();
            assert_eq!(detector.update(0, &snapshot), None);
            assert_eq!(
                detector.update(5_000, &snapshot),
                Some(Event::Started { app, ask: true }),
                "{name}"
            );
        }
    }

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
            let seen = probe.look().unwrap();
            assert!(seen.using_mic.iter().all(|program| program.process != own));
            assert!(
                probe
                    .devices
                    .as_ref()
                    .is_none_or(|devices| !devices.recording.is_empty())
            );
        }
    }
}
