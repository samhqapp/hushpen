//! Shared by the Linux meeting probe and system sound recorder. Keep process I/O out of core.

use hushpen_core::meeting::pipewire::{self, Graph};
use std::io::{ErrorKind, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) const TIMEOUT: Duration = Duration::from_secs(2);
const CANCEL_POLL: Duration = Duration::from_millis(50);
const MAX_BYTES: usize = 16 * 1024 * 1024;

#[path = "pulse_graph.rs"]
pub(super) mod pulse;

pub(super) fn graph(stopped: impl Fn() -> bool) -> Option<Graph> {
    let server = pulseaudio::socket_path_from_env();
    graph_from(Command::new("pw-dump"), server.as_deref(), stopped)
}

/// `pw-dump` first: it also shows the programs that go around the PulseAudio server. Without it,
/// or without PipeWire, the PulseAudio server at `server` gets what is left of the same limit.
pub(super) fn graph_from(
    dump: Command,
    server: Option<&Path>,
    stopped: impl Fn() -> bool,
) -> Option<Graph> {
    let until = Instant::now() + TIMEOUT;
    output(dump, TIMEOUT, &stopped)
        .and_then(|bytes| pipewire::read(&bytes))
        .or_else(|| {
            let left = until.saturating_duration_since(Instant::now());
            Some(pulse::lists(server?, left, &stopped)?.graph())
        })
}

/// One deadline covers both reading stdout and waiting for exit. A socket lets us check for
/// cancellation during a stalled read without leaving a reader thread behind.
pub(super) fn output(
    mut command: Command,
    timeout: Duration,
    stopped: impl Fn() -> bool,
) -> Option<Vec<u8>> {
    if stopped() {
        return None;
    }
    let (mut reader, writer) = UnixStream::pair().ok()?;
    let deadline = Instant::now() + timeout;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(OwnedFd::from(writer))
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    drop(command); // Close our copy of the writer so we can see EOF.
    let mut bytes = Vec::new();
    let mut chunk = [0; 16 * 1024];
    let mut eof = false;
    while !stopped() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        if eof {
            match child.try_wait() {
                Ok(Some(status)) => return status.success().then_some(bytes),
                Ok(None) => std::thread::sleep(left.min(Duration::from_millis(2))),
                Err(_) => break,
            }
            continue;
        }
        if reader
            .set_read_timeout(Some(left.min(CANCEL_POLL)))
            .is_err()
        {
            break;
        }
        match reader.read(&mut chunk) {
            Ok(0) => eof = true,
            Ok(n) if bytes.len() + n <= MAX_BYTES => bytes.extend_from_slice(&chunk[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            _ => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

#[cfg(test)]
mod tests {
    use super::pulse::tests::{call, serve};
    use super::*;
    use std::sync::atomic::Ordering;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn the_pulseaudio_server_is_asked_only_when_pw_dump_gives_no_graph() {
        let (_dir, path, connections) = serve(Some(call()), usize::MAX);
        let server = Some(path.as_path());
        let dump = graph_from(sh("printf '[]'"), server, || false);
        assert_eq!(dump, Some(Graph::default()));
        assert_eq!(connections.load(Ordering::SeqCst), 0);

        // Not installed, no PipeWire to talk to, and something that is no dump.
        for missing in [
            Command::new("/nonexistent/pw-dump"),
            sh("exit 1"),
            sh("printf 'Failure: no server'"),
        ] {
            let graph = graph_from(missing, server, || false).unwrap();
            assert_eq!(graph.default_sink.as_deref(), Some("speaker"));
            assert_eq!(graph.voice(|pid| pid == 34).map(|s| s.serial), Some(55));
        }
        assert_eq!(connections.load(Ordering::SeqCst), 3);
        assert_eq!(graph_from(sh("exit 1"), None, || false), None);
        assert_eq!(graph_from(sh("exit 1"), server, || true), None, "stopped");
    }

    #[test]
    fn a_hung_pw_dump_and_a_hung_server_share_one_limit() {
        let (_dir, path, connections) = serve(Some(call()), 0);
        let server = Some(path.as_path());
        let started = Instant::now();
        assert_eq!(graph_from(sh("exec sleep 30"), server, || false), None);
        assert!(started.elapsed() < TIMEOUT + TIMEOUT / 2);
        assert_eq!(connections.load(Ordering::SeqCst), 0, "no time was left");

        let started = Instant::now();
        assert_eq!(graph_from(sh("exit 1"), server, || false), None);
        assert!(started.elapsed() < TIMEOUT + TIMEOUT / 2);
    }
}
