//! The programs with a running recording stream: PipeWire tells with `pw-dump`, and without it
//! the PulseAudio server does. Titles of browser windows come from X11, so a native Wayland
//! browser gives none.

use super::tree::Tree;
use crate::x11util::{fail, intern, with_x11};
use hushpen_core::meeting::pipewire::{self, Graph};
use hushpen_core::meeting::{Probe, Program, Snapshot, needs_titles};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

/// `pw-dump` costs about 10 ms of processor time, so not every second.
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// How long it rests while no sound server has ever answered.
const RETRY: Duration = Duration::from_secs(30);

#[path = "../../../pw_dump.rs"]
mod pw_dump;

#[derive(Default)]
pub struct LinuxProbe {
    seen: Snapshot,
    next: Option<Instant>,
    /// A sound server has answered before.
    worked: bool,
    /// The last look got no answer.
    missed: bool,
}

impl LinuxProbe {
    /// Keeps what the last look saw through one look without an answer, such as while the sound
    /// server restarts or is slow: nothing seen would start the wait for a call again. After two
    /// in a row nobody records.
    fn take(&mut self, seen: Option<Snapshot>) {
        match seen {
            Some(seen) => (self.seen, self.missed) = (seen, false),
            None if self.missed => self.seen = Snapshot::default(),
            None => self.missed = true,
        }
    }

    /// How long to rest after a look. A server that restarts or is slow once must be back before
    /// the detector takes the call for ended, and stops its recording.
    fn rest(&mut self, answered: bool) -> Duration {
        self.worked |= answered;
        if self.worked { LOOK_EVERY } else { RETRY }
    }
}

impl Probe for LinuxProbe {
    fn snapshot(&mut self) -> Snapshot {
        if self.next.is_none_or(|next| Instant::now() >= next) {
            let graph = graph();
            self.take(graph.as_ref().map(look));
            self.next = Some(Instant::now() + self.rest(graph.is_some()));
        }
        self.seen.clone()
    }
}

/// Whether a sound server tells who records. Once seen, stays true; if missing (for example
/// while PipeWire starts after login), checks again after [`RETRY`].
pub fn supported() -> bool {
    static STATE: Mutex<Option<(bool, Instant)>> = Mutex::new(None);
    let mut state = STATE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((yes, at)) = *state
        && (yes || at.elapsed() < RETRY)
    {
        return yes;
    }
    let yes = graph().is_some();
    *state = Some((yes, Instant::now()));
    yes
}

pub fn graph() -> Option<Graph> {
    pw_dump::graph(|| false)
}

fn look(graph: &Graph) -> Snapshot {
    let mut tree = Tree::default();
    if graph.streams.iter().any(|stream| stream.input) {
        for stream in &graph.streams {
            add_with_parents(&mut tree, stream.pid);
        }
    }
    let mut using_mic = programs(graph, &tree, std::process::id());
    for program in &mut using_mic {
        if needs_titles(&program.name) {
            program.titles = titles(&mut tree, &program.name, program.process);
        }
    }
    Snapshot {
        using_mic,
        in_call: false,
    }
}

/// Puts a process and its parents into the tree, by their names in `/proc`.
fn add_with_parents(tree: &mut Tree, mut id: u32) {
    while id != 0 && !tree.processes.contains_key(&id) {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{id}/stat")) else {
            return;
        };
        let name = stat
            .split_once('(')
            .and_then(|(_, rest)| Some(rest.rsplit_once(')')?.0));
        let (Some(name), Some(parent)) = (name, pipewire::parent_in_stat(&stat)) else {
            return;
        };
        tree.processes.insert(id, (parent, name.to_owned()));
        id = parent;
    }
}

/// Whether the process `id` has the name a stream gave. A sandboxed program gives the id it has
/// inside its sandbox, which is some other process outside.
fn is_named(tree: &Tree, id: u32, binary: &str) -> bool {
    // The kernel keeps 15 bytes of a name.
    tree.name(id).is_some_and(|name| {
        !name.is_empty() && (binary == name || (name.len() == 15 && binary.starts_with(name)))
    })
}

/// One entry for each program that records, without this app.
fn programs(graph: &Graph, tree: &Tree, own: u32) -> Vec<Program> {
    let mut found = BTreeSet::new();
    for stream in graph.streams.iter().filter(|stream| stream.input) {
        let known = is_named(tree, stream.pid, &stream.binary);
        if stream.binary.starts_with("hushpen") || (known && tree.is_under(stream.pid, own)) {
            continue;
        }
        let process = if known { tree.root(stream.pid) } else { 0 };
        found.insert((stream.binary.as_str(), process));
    }
    found
        .into_iter()
        .map(|(name, process)| Program {
            name: name.to_owned(),
            titles: Vec::new(),
            playing: graph.streams.iter().any(|stream| {
                !stream.input
                    && stream.binary == name
                    && (process == 0
                        || !is_named(tree, stream.pid, name)
                        || tree.root(stream.pid) == process)
            }),
            process,
        })
        .collect()
}

/// Whether an X11 `WM_CLASS` property belongs to `binary` (for sandboxed browsers whose PID is
/// hidden). Strips packaging suffixes such as `-bin`, `-esr`, `-browser`, and `-stable`. Edge and
/// Chromium name their windows after the product, not after the program.
fn wm_class_matches(class: &str, binary: &str) -> bool {
    let class = class.to_ascii_lowercase();
    let binary = binary.to_ascii_lowercase();
    let stem = binary
        .strip_suffix("-bin")
        .or_else(|| binary.strip_suffix("-esr"))
        .or_else(|| binary.strip_suffix("-browser"))
        .or_else(|| binary.strip_suffix("-stable"))
        .or_else(|| binary.strip_suffix("-beta"))
        .or_else(|| binary.strip_suffix("-nightly"))
        .unwrap_or(&binary);
    let product = match stem {
        "msedge" => "microsoft-edge",
        "chrome" => "chromium",
        _ => stem,
    };
    !stem.is_empty()
        && [&binary, stem, product]
            .iter()
            .any(|name| class.contains(name))
}

/// Only fall back to the window class when the process identity is unavailable.
/// Separate instances of the same browser have the same class.
fn window_matches(
    tree: &Tree,
    process: u32,
    window_pid: Option<u32>,
    class_matches: impl FnOnce() -> bool,
) -> bool {
    match window_pid {
        Some(id) if process != 0 && tree.name(id).is_some() => tree.is_under(id, process),
        _ => class_matches(),
    }
}

/// The titles of the windows of a program: those of its process, or those whose class names it,
/// for a program in a sandbox.
fn titles(tree: &mut Tree, binary: &str, process: u32) -> Vec<String> {
    with_x11(|conn, _, root| {
        let atom = |name: &[u8]| intern(conn, name);
        let (list, pid) = (atom(b"_NET_CLIENT_LIST")?, atom(b"_NET_WM_PID")?);
        let (name, utf8) = (atom(b"_NET_WM_NAME")?, atom(b"UTF8_STRING")?);
        let windows = conn
            .get_property(false, root, list, AtomEnum::WINDOW, 0, 4_096)
            .map_err(|e| fail("window list", e))?
            .reply()
            .map_err(|e| fail("window list", e))?;
        let mut found = Vec::new();
        for window in windows.value32().into_iter().flatten() {
            let id = read(conn, window, pid, AtomEnum::CARDINAL.into())
                .and_then(|bytes| Some(u32::from_ne_bytes(bytes.get(..4)?.try_into().ok()?)));
            if let Some(id) = id {
                add_with_parents(tree, id);
            }
            let named = || {
                read(
                    conn,
                    window,
                    AtomEnum::WM_CLASS.into(),
                    AtomEnum::STRING.into(),
                )
                .is_some_and(|class| wm_class_matches(&String::from_utf8_lossy(&class), binary))
            };
            if window_matches(tree, process, id, named) {
                let title = read(conn, window, name, utf8)
                    .or_else(|| read(conn, window, AtomEnum::WM_NAME.into(), AtomEnum::ANY.into()));
                if let Some(title) = title {
                    found.push(String::from_utf8_lossy(&title).into_owned());
                }
            }
        }
        Ok(found)
    })
    .unwrap_or_else(|error| {
        log::debug!("the window titles could not be read: {error}");
        Vec::new()
    })
}

/// A window property, or `None` when the window has none or is gone.
fn read(conn: &RustConnection, window: Window, property: u32, kind: u32) -> Option<Vec<u8>> {
    let reply = conn
        .get_property(false, window, property, kind, 0, 1_024)
        .ok()?
        .reply()
        .ok()?;
    (!reply.value.is_empty()).then_some(reply.value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_core::meeting::{
        App, Detector, Effect, Event, Mode, Moment, Prompter, Reply, app_of,
    };
    use std::process::Command;

    const CALL: &[u8] = include_bytes!("../../../hushpen-core/src/meeting/pipewire_call.json");

    fn tree(processes: &[(u32, u32, &str)]) -> Tree {
        Tree {
            processes: processes
                .iter()
                .map(|(id, parent, name)| (*id, (*parent, (*name).to_owned())))
                .collect(),
        }
    }

    #[test]
    fn a_captured_dump_names_the_programs_that_record() {
        let graph = pipewire::read(CALL).unwrap();
        let tree = tree(&[(34, 1, "zoom"), (36, 1, "pacat")]);
        let found = programs(&graph, &tree, 999);
        let seen: Vec<_> = found
            .iter()
            .map(|p| (p.name.as_str(), p.playing, p.process))
            .collect();
        assert_eq!(seen, [("pacat", true, 36), ("zoom", true, 34)]);
        assert_eq!(app_of(&found[1]), Some(App::Zoom));
        assert_eq!(app_of(&found[0]), None);
    }

    #[test]
    fn separate_browser_instances_do_not_share_a_call() {
        let tree = tree(&[
            (10, 1, "firefox"),
            (11, 10, "firefox"),
            (12, 10, "firefox"),
            (20, 1, "firefox"),
        ]);
        let mut graph = Graph::default();
        for (pid, input) in [(11, true), (12, true), (12, false), (20, true)] {
            graph.streams.push(pipewire::Stream {
                binary: "firefox".into(),
                pid,
                serial: graph.streams.len() as u32,
                input,
                sink: (!input).then(|| "speaker".into()),
            });
        }
        let found = programs(&graph, &tree, 999);
        let seen: Vec<_> = found.iter().map(|p| (p.process, p.playing)).collect();
        assert_eq!(seen, [(10, true), (20, false)]);
        assert!(window_matches(&tree, 10, Some(11), || false));
        assert!(!window_matches(&tree, 20, Some(11), || true));
        assert!(window_matches(&tree, 0, Some(11), || true));
        assert!(window_matches(&tree, 10, None, || true));
    }

    #[test]
    fn only_a_kernel_truncated_name_can_match_a_prefix() {
        let tree = tree(&[(34, 1, "team"), (35, 1, "teams-for-linux")]);
        assert!(!is_named(&tree, 34, "teams"));
        assert!(is_named(&tree, 35, "teams-for-linux-bin"));
        assert!(is_named(&tree, 35, "teams-for-linux"));
    }

    #[test]
    fn this_app_is_left_out_and_a_sandboxed_id_is_not_trusted() {
        let graph = pipewire::read(CALL).unwrap();
        // The test started the call program, as this app would start its own helper.
        let own = programs(&graph, &tree(&[(34, 999, "zoom")]), 999);
        assert_eq!(own.len(), 1, "only the recorder is left: {}", own.len());
        // Process 34 is something else out here.
        let boxed = programs(&graph, &tree(&[(34, 999, "systemd-oomd")]), 999);
        assert_eq!(boxed.len(), 2);
        assert!(boxed.iter().all(|program| program.process == 0));
    }

    fn process(name: &str) -> u32 {
        std::fs::read_dir("/proc")
            .unwrap()
            .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
            .find(|id: &u32| {
                std::fs::read_to_string(format!("/proc/{id}/comm"))
                    .is_ok_and(|comm| comm.trim() == name)
            })
            .unwrap_or_else(|| panic!("no program {name}"))
    }

    /// Puts a window with this title on the screen, as a window manager lists it.
    fn window(conn: &RustConnection, root: Window, pid: u32, title: &str) {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xproto::{CreateWindowAux, PropMode, WindowClass};
        use x11rb::wrapper::ConnectionExt as _;
        let window = conn.generate_id().unwrap();
        conn.create_window(
            0,
            window,
            root,
            0,
            0,
            10,
            10,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap();
        let atom = |name: &[u8]| intern(conn, name).unwrap();
        conn.change_property8(
            PropMode::REPLACE,
            window,
            atom(b"_NET_WM_NAME"),
            atom(b"UTF8_STRING"),
            title.as_bytes(),
        )
        .unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atom(b"_NET_WM_PID"),
            AtomEnum::CARDINAL,
            &[pid],
        )
        .unwrap();
        conn.change_property32(
            PropMode::APPEND,
            root,
            atom(b"_NET_CLIENT_LIST"),
            AtomEnum::WINDOW,
            &[window],
        )
        .unwrap();
        conn.flush().unwrap();
    }

    /// Needs, started by someone else, a real PipeWire server and an X server, a program `zoom`
    /// that records and plays, a program `firefox` that records, and one that only plays.
    #[test]
    #[ignore = "needs a real PipeWire server with these programs"]
    fn a_real_pipewire_names_the_call_programs() {
        use x11rb::connection::Connection as _;
        let (conn, screen) = x11rb::connect(None).unwrap();
        let title = "Meet - abc-defg-hij \u{2014} Mozilla Firefox";
        window(
            &conn,
            conn.setup().roots[screen].root,
            process("firefox"),
            title,
        );
        let seen = LinuxProbe::default().snapshot();
        let found: Vec<_> = seen
            .using_mic
            .iter()
            .map(|p| (app_of(p), p.name.as_str(), p.playing, p.process))
            .collect();
        println!("{found:?}");
        assert_eq!(
            found,
            [
                (Some(App::Meet), "firefox", false, process("firefox")),
                (Some(App::Zoom), "zoom", true, process("zoom")),
            ]
        );
        assert_eq!(seen.using_mic[0].titles, [title]);
    }

    /// Needs, started by someone else, a real PulseAudio server and no `pw-dump`: a program
    /// `zoom` that starts one `zoom` that records a microphone and one that plays, a program that
    /// only plays, and a recorder on the monitor of the output.
    #[test]
    #[ignore = "needs a real PulseAudio server with these programs"]
    fn a_real_pulseaudio_names_the_call_program() {
        let seen = LinuxProbe::default().snapshot();
        let found: Vec<_> = seen
            .using_mic
            .iter()
            .map(|p| (app_of(p), p.name.as_str(), p.playing))
            .collect();
        println!("{found:?}");
        assert_eq!(found, [(Some(App::Zoom), "zoom", true)]);
        let mut tree = Tree::default();
        add_with_parents(&mut tree, process("zoom"));
        assert_eq!(
            seen.process_of(App::Zoom),
            Some(tree.root(process("zoom"))),
            "the program that started the streams"
        );
        assert!(supported());
    }

    #[test]
    fn a_server_that_answered_once_is_asked_again_before_a_call_counts_as_ended() {
        let mut probe = LinuxProbe::default();
        assert_eq!(probe.rest(false), RETRY, "a computer without PipeWire");
        assert_eq!(probe.rest(true), LOOK_EVERY);
        let ends = Duration::from_millis(hushpen_core::meeting::Timing::default().end_ms);
        assert!(probe.rest(false) + 2 * pw_dump::TIMEOUT < ends);
    }

    #[test]
    fn one_look_without_an_answer_keeps_a_call_and_two_end_it() {
        let call = Snapshot {
            using_mic: vec![Program {
                name: "zoom".into(),
                playing: true,
                process: 34,
                ..Program::default()
            }],
            in_call: false,
        };
        let started = Event::Started {
            app: App::Zoom,
            ask: true,
        };
        let mut probe = LinuxProbe::default();
        let mut detector = Detector::default();
        probe.take(None);
        assert!(probe.seen == Snapshot::default(), "no server yet");
        probe.take(Some(call.clone()));
        assert_eq!(detector.update(0, &probe.seen), None);
        // The sound server was slow once while the call was not sure yet.
        probe.take(None);
        assert!(probe.seen == call);
        assert_eq!(detector.update(3_000, &probe.seen), None);
        probe.take(Some(call.clone()));
        assert_eq!(detector.update(6_000, &probe.seen), Some(started));
        // It is gone: the call ends by the detector's own wait, and not before.
        probe.take(None);
        assert!(probe.seen == call);
        for _ in 0..2 {
            probe.take(None);
            assert!(probe.seen == Snapshot::default());
        }
        assert_eq!(detector.update(9_000, &probe.seen), None);
        let ended = Event::Ended { app: App::Zoom };
        assert_eq!(detector.update(30_000, &probe.seen), Some(ended));
        // Every answer counts again from the start.
        probe.take(Some(call.clone()));
        probe.take(None);
        assert!(probe.seen == call);
    }

    /// One second of the app: the detector, then the prompter.
    fn seconds(
        (detector, prompter): (&mut Detector, &mut Prompter),
        seconds: std::ops::Range<u64>,
        seen: &Snapshot,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        for now in seconds.map(|second| second * 1_000) {
            if let Some(event) = detector.update(now, seen) {
                effects.extend(prompter.call(now, event, Mode::Ask, false));
            }
            effects.extend(prompter.update(now, Moment::default()));
        }
        effects
    }

    #[test]
    fn a_call_the_pulseaudio_server_tells_is_offered_and_a_no_rests_that_app_ten_minutes() {
        let graph = pw_dump::pulse::tests::call().graph();
        let tree = tree(&[(34, 1, "zoom"), (41, 1, "teams-for-linux")]);
        let all = programs(&graph, &tree, 999);
        let only = |name: &str| Snapshot {
            using_mic: all.iter().filter(|p| p.name == name).cloned().collect(),
            in_call: false,
        };
        let (zoom, teams, nobody) = (only("zoom"), only("teams-for-linux"), only(""));
        assert_eq!(zoom.process_of(App::Zoom), Some(34), "its sound alone");
        assert_eq!(teams.process_of(App::Teams), Some(41));
        const NOTHING: [Effect; 0] = [];
        let (mut detector, mut prompter) = (Detector::default(), Prompter::default());
        let app = (&mut detector, &mut prompter);
        let mut run = |during, seen| seconds((&mut *app.0, &mut *app.1), during, seen);
        assert_eq!(run(0..8, &zoom), [Effect::Offer(App::Zoom)]);
        assert_eq!(app.1.reply(8_000, Reply::NotNow), Some(Effect::Withdraw));
        let mut run = |during, seen| seconds((&mut *app.0, &mut *app.1), during, seen);
        assert_eq!(run(8..30, &nobody), NOTHING);
        // The same call comes back, as after a change of headset: no second question.
        assert_eq!(run(200..215, &zoom), NOTHING);
        assert_eq!(run(215..240, &nobody), NOTHING);
        // Another app is asked about, and Zoom again once the ten minutes are over.
        assert_eq!(run(240..250, &teams), [Effect::Offer(App::Teams)]);
        assert_eq!(run(250..280, &nobody), [Effect::Withdraw]);
        assert_eq!(run(590..600, &zoom), NOTHING);
        assert_eq!(run(600..630, &nobody), NOTHING);
        assert_eq!(run(800..810, &zoom), [Effect::Offer(App::Zoom)]);
    }

    #[test]
    fn the_real_processes_lead_up_from_this_test() {
        let mut tree = Tree::default();
        let own = std::process::id();
        add_with_parents(&mut tree, own);
        assert!(tree.processes.len() > 1);
        assert!(tree.is_under(own, own));
    }

    #[test]
    fn wm_class_matches_sandboxed_browser_binary_suffixes() {
        assert!(wm_class_matches("Navigator\0firefox\0", "firefox-bin"));
        assert!(wm_class_matches("Navigator\0firefox\0", "firefox-esr"));
        assert!(wm_class_matches(
            "vivaldi-stable\0Vivaldi-stable\0",
            "vivaldi-bin"
        ));
        assert!(wm_class_matches("chromium\0Chromium\0", "chromium-browser"));
        assert!(wm_class_matches(
            "google-chrome\0Google-chrome\0",
            "google-chrome-stable"
        ));
        assert!(wm_class_matches(
            "microsoft-edge\0Microsoft-edge\0",
            "msedge"
        ));
        assert!(wm_class_matches("chromium\0Chromium\0", "chrome"));
        assert!(!wm_class_matches("Navigator\0firefox\0", "chrome"));
        assert!(!wm_class_matches("ledger\0Ledger\0", "msedge"));
    }

    #[test]
    fn command_timeout_kills_a_hung_process_and_reads_a_fast_one() {
        let mut fast = Command::new("sh");
        fast.args(["-c", "printf '[]'"]);
        assert_eq!(
            pw_dump::output(fast, pw_dump::TIMEOUT, || false).as_deref(),
            Some(&b"[]"[..])
        );

        let mut slow = Command::new("sh");
        slow.args(["-c", "exec sleep 30"]);
        let started = Instant::now();
        assert_eq!(
            pw_dump::output(slow, Duration::from_millis(150), || false),
            None
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn cancelling_a_stalled_dump_reaps_the_child_and_discards_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let mut command = Command::new("sh");
        command
            .current_dir(dir.path())
            .args(["-c", "printf '[]'; echo $$ > pid; exec sleep 30"]);
        let started = Instant::now();
        let bytes = pw_dump::output(command, pw_dump::TIMEOUT, || {
            std::fs::metadata(&pid_file).is_ok_and(|file| file.len() > 0)
        });
        assert_eq!(bytes, None);
        assert!(started.elapsed() < pw_dump::TIMEOUT, "waited for timeout");
        let pid = std::fs::read_to_string(pid_file).unwrap();
        let child = format!("/proc/{}", pid.trim());
        assert!(
            !std::path::Path::new(&child).exists(),
            "child still present"
        );
    }

    #[test]
    fn closing_stdout_does_not_remove_the_exit_deadline() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf '[]'; exec 1>&-; exec sleep 10"]);
        let started = Instant::now();
        assert_eq!(
            pw_dump::output(command, Duration::from_millis(150), || false),
            None
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_failed_dump_is_discarded_even_if_it_looks_complete() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf '[]'; exit 1"]);
        assert_eq!(pw_dump::output(command, pw_dump::TIMEOUT, || false), None);
    }
}
