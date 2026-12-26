//! A record stream of the PipeWire PulseAudio server: on the one stream a program plays, or on
//! the monitor of the default output.

use super::Scope;
use crate::capture::{Msg, Source};
use crate::error::CaptureError;
use hushpen_core::meeting::pipewire::{self, Graph};
use pulseaudio::{Client, ClientError, RecordStream, protocol};
use std::ffi::CString;
use std::io::Read as _;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::pin::pin;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::Thread;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
/// 20 ms of sound.
const FRAGMENT: u32 = RATE / 50 * CHANNELS as u32 * 4;
const WAIT: Duration = Duration::from_millis(100);
/// How often it looks for another stream of the call, or another default output.
const POLL: Duration = Duration::from_secs(1);
/// A wedged PipeWire daemon must never block stop/quit indefinitely.
const PW_DUMP_TIMEOUT: Duration = Duration::from_secs(2);
/// The same for each answer of the PulseAudio server.
const SERVER_TIMEOUT: Duration = Duration::from_secs(2);

pub(super) fn supported() -> bool {
    true
}

fn failed(error: impl std::fmt::Display) -> CaptureError {
    CaptureError::unavailable(format!("the computer's sound: {error}"))
}

/// What to record.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Want {
    /// The output whose monitor is the source.
    sink: String,
    /// Only this stream of the output.
    stream: Option<u32>,
}

/// The one stream of the program when it has exactly one, or all of the default output.
fn want(graph: &Graph, program: Option<u32>, under: impl Fn(u32, u32) -> bool) -> Option<Want> {
    if let Some(program) = program
        && let Some(voice) = graph.voice(|id| under(id, program))
        && let Some(sink) = &voice.sink
    {
        return Some(Want {
            sink: sink.clone(),
            stream: Some(voice.serial),
        });
    }
    Some(Want {
        sink: graph.default_sink.clone()?,
        stream: None,
    })
}

/// Whether the process `id` is `ancestor` or was started by it, directly or not.
fn is_under(mut id: u32, ancestor: u32) -> bool {
    // A chain this long is a ring of reused ids.
    for _ in 0..64 {
        if id == ancestor {
            return true;
        }
        let stat = std::fs::read_to_string(format!("/proc/{id}/stat"));
        match stat.ok().and_then(|stat| pipewire::parent_in_stat(&stat)) {
            Some(parent) if parent != 0 => id = parent,
            _ => break,
        }
    }
    false
}

/// Runs `command` and returns its stdout if it succeeds within `timeout`. Drains stdout on a
/// reader thread so large dumps cannot fill the pipe buffer, and kills the child on timeout.
fn output_with_timeout(mut command: Command, timeout: Duration) -> Option<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    let Ok(reader) = std::thread::Builder::new()
        .name("hushpen-pw-dump".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let result = stdout.read_to_end(&mut bytes).map(|_| bytes);
            let _ = tx.send(result);
        })
    else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let bytes = match rx.recv_timeout(timeout) {
        Ok(Ok(bytes)) => bytes,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    let status = child.wait().ok()?;
    let _ = reader.join();
    status.success().then_some(bytes)
}

/// What to record now, or `None` without PipeWire, `pw-dump`, or an output.
fn look(program: Option<u32>) -> Option<Want> {
    let bytes = output_with_timeout(Command::new("pw-dump"), PW_DUMP_TIMEOUT)?;
    want(&pipewire::read(&bytes)?, program, is_under)
}

/// Connects to the server at `path`. The handshake reads the socket on this thread, so the
/// socket gets the limit.
fn connect(path: &Path) -> Result<Client, CaptureError> {
    let socket = UnixStream::connect(path).map_err(failed)?;
    socket
        .set_read_timeout(Some(SERVER_TIMEOUT))
        .map_err(failed)?;
    let cookie = pulseaudio::cookie_path_from_env().and_then(|path| std::fs::read(path).ok());
    Client::new_unix(c"hushpen-meeting", socket, cookie).map_err(failed)
}

/// Waits for an answer of the server until `stop` or the limit.
fn answer<T>(
    future: impl Future<Output = Result<T, ClientError>>,
    stop: &AtomicBool,
) -> Result<T, CaptureError> {
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    let until = Instant::now() + SERVER_TIMEOUT;
    loop {
        if let Poll::Ready(answer) = future.as_mut().poll(&mut context) {
            return answer.map_err(failed);
        }
        if stop.load(Ordering::SeqCst) || Instant::now() >= until {
            return Err(failed("the sound server gave no answer"));
        }
        std::thread::park_timeout(WAIT);
    }
}

struct Stream {
    stream: RecordStream,
    /// The stream ends with its connection.
    _client: Client,
}

impl Stream {
    fn open(want: &Want, tx: &Sender<Msg>, stop: &AtomicBool) -> Result<Self, CaptureError> {
        let path = pulseaudio::socket_path_from_env()
            .ok_or_else(|| failed("there is no PulseAudio server"))?;
        let client = connect(&path)?;
        let monitor = CString::new(format!("{}.monitor", want.sink)).map_err(failed)?;
        let params = protocol::RecordStreamParams {
            sample_spec: protocol::SampleSpec {
                format: protocol::SampleFormat::Float32Le,
                channels: CHANNELS as u8,
                sample_rate: RATE,
            },
            channel_map: protocol::ChannelMap::stereo(),
            source_name: Some(monitor),
            direct_on_input_index: want.stream,
            buffer_attr: protocol::stream::BufferAttr {
                fragment_size: FRAGMENT,
                ..Default::default()
            },
            flags: protocol::stream::StreamFlags {
                adjust_latency: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let tx = tx.clone();
        let pool = crate::packet::Pool::new();
        let heard = move |bytes: &[u8]| {
            let mut data = pool.take();
            data.samples.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|sample| f32::from_le_bytes(*sample)),
            );
            let _ = tx.send(Msg::Frames {
                source: Source::Mic,
                rate: RATE,
                channels: CHANNELS,
                data,
                at: Instant::now(),
            });
        };
        let stream = answer(client.create_record_stream(params, heard), stop)?;
        Ok(Self {
            stream,
            _client: client,
        })
    }

    /// Whether the server still knows the stream.
    fn alive(&self, stop: &AtomicBool) -> bool {
        answer(self.stream.timing_info(), stop).is_ok()
    }
}

/// Records until `stop`, and follows the call's stream and the default output as they change.
pub(super) fn record(
    program: Option<u32>,
    tx: &Sender<Msg>,
    stop: &AtomicBool,
    opened: &Sender<Result<Scope, CaptureError>>,
) -> Result<(), CaptureError> {
    let mut wanted = look(program)
        .ok_or_else(|| failed("this computer needs PipeWire with pw-dump and an output"))?;
    let mut stream = Some(Stream::open(&wanted, tx, stop)?);
    let _ = opened.send(Ok(match (program, wanted.stream) {
        (Some(id), Some(_)) => Scope::Program(id),
        _ => Scope::Computer,
    }));
    let mut next_poll = Instant::now() + POLL;
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(WAIT);
        if Instant::now() < next_poll {
            continue;
        }
        next_poll = Instant::now() + POLL;
        // No answer, such as while the sound server restarts: the file gets silence.
        let Some(now) = look(program) else { continue };
        if now != wanted || !stream.as_ref().is_some_and(|stream| stream.alive(stop)) {
            drop(stream.take());
            // The call can end while the server is slow or the output changes.
            if stop.load(Ordering::SeqCst) {
                break;
            }
            stream = Stream::open(&now, tx, stop)
                .map_err(|error| log::info!("the computer's sound opens again later: {error}"))
                .ok();
            wanted = now;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: &[u8] = include_bytes!("../../../hushpen-core/src/meeting/pipewire_call.json");

    #[test]
    fn the_one_stream_of_the_call_or_else_the_whole_output() {
        let graph = pipewire::read(CALL).unwrap();
        let same = |id, program| id == program;
        let of = |stream| Want {
            sink: "speaker".into(),
            stream,
        };
        assert_eq!(want(&graph, Some(34), same), Some(of(Some(55))));
        assert_eq!(
            want(&graph, Some(36), same),
            Some(of(None)),
            "plays nothing"
        );
        assert_eq!(want(&graph, None, same), Some(of(None)));
        assert_eq!(want(&Graph::default(), Some(34), same), None, "no output");
    }

    #[test]
    fn a_process_is_under_its_parents() {
        let own = std::process::id();
        let parent = std::os::unix::process::parent_id();
        assert!(is_under(own, own) && is_under(own, parent));
        assert!(!is_under(parent, own));
    }

    #[test]
    fn a_server_that_never_answers_does_not_hold_the_recording() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native");
        // It takes the connection and stays silent, as a hung server does.
        let _server = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let started = Instant::now();
        assert!(connect(&path).is_err());
        let (go, stop) = (AtomicBool::new(false), AtomicBool::new(true));
        assert!(answer(std::future::pending::<Result<(), _>>(), &go).is_err());
        assert!(started.elapsed() < 3 * SERVER_TIMEOUT);

        let started = Instant::now();
        assert!(answer(std::future::pending::<Result<(), _>>(), &stop).is_err());
        assert!(started.elapsed() < SERVER_TIMEOUT / 2, "a stop ends it");
        assert_eq!(answer(std::future::ready(Ok(7)), &stop).unwrap(), 7);
    }

    #[test]
    fn command_timeout_kills_a_hung_process_and_reads_a_fast_one() {
        let mut fast = Command::new("sh");
        fast.args(["-c", "printf '[]'"]);
        assert_eq!(
            output_with_timeout(fast, Duration::from_secs(2)).as_deref(),
            Some(&b"[]"[..])
        );

        let mut slow = Command::new("sh");
        slow.args(["-c", "exec sleep 30"]);
        let started = Instant::now();
        assert_eq!(output_with_timeout(slow, Duration::from_millis(150)), None);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
