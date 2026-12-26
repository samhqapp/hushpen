//! Single instance per data folder, with a current-user show channel.

use std::io;
use std::time::{Duration, Instant};

const REQUEST: &[u8] = b"{\"cmd\":\"show\"}\n";
const REPLY: &[u8] = b"ok\n";

/// Each connection carries one line in each direction. A partial line must
/// neither trigger a show nor buy another second on the only listener.
fn read_message(
    expected: &[u8],
    mut read: impl FnMut(&mut [u8], Duration) -> io::Result<usize>,
) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut buffer = [0; 64];
    let mut used = 0;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let count = match read(&mut buffer[used..], remaining) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        used += count;
        if let Some(end) = buffer[..used].iter().position(|&byte| byte == b'\n') {
            if &buffer[..=end] == expected {
                return Ok(());
            }
            return Err(io::ErrorKind::InvalidData.into());
        }
        if used == buffer.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
}

#[cfg(unix)]
mod unix;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(unix)]
pub use unix::{Guard, Instance, Start, socket_path, start};
#[cfg(target_os = "windows")]
pub use windows::{Guard, Instance, Start, socket_path, start};

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn fragmented_messages_survive_an_interrupted_read() {
        for message in [REQUEST, REPLY] {
            let mut input = message;
            let mut interrupted = false;
            read_message(message, |buf, _| {
                if input.len() == 1 && !interrupted {
                    interrupted = true;
                    return Err(io::ErrorKind::Interrupted.into());
                }
                input.read(&mut buf[..1])
            })
            .unwrap();
            assert!(interrupted && input.is_empty());
        }
    }

    #[test]
    fn a_message_requires_a_complete_bounded_line() {
        for message in [REQUEST, REPLY] {
            for end in 0..message.len() {
                let mut input = &message[..end];
                let error = read_message(message, |buf, _| input.read(buf)).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
            }
            for mut input in [b"wrong\n".as_slice(), &[b'x'; 65]] {
                let error = read_message(message, |buf, _| input.read(buf)).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            }
        }
    }
}
