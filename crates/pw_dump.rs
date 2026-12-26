//! Shared by the Linux meeting probe and system sound recorder. Keep process I/O out of core.

use hushpen_core::meeting::pipewire::{self, Graph};
use std::io::{ErrorKind, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) const TIMEOUT: Duration = Duration::from_secs(2);
const CANCEL_POLL: Duration = Duration::from_millis(50);
const MAX_BYTES: usize = 16 * 1024 * 1024;

pub(super) fn graph(stopped: impl Fn() -> bool) -> Option<Graph> {
    let bytes = output(Command::new("pw-dump"), TIMEOUT, stopped)?;
    pipewire::read(&bytes)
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
