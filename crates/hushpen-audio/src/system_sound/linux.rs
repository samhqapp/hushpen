//! A record stream of the PulseAudio server, PipeWire's or the real one: on the one stream a
//! program plays, or on the monitor of the default output.

use super::Scope;
use crate::capture::{Msg, Source};
use crate::error::CaptureError;
use hushpen_core::meeting::pipewire::{self, Graph};
use pulseaudio::{Client, ClientError, RecordStream, protocol};
use std::ffi::CString;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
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
/// Limit each answer of the PulseAudio server.
const SERVER_TIMEOUT: Duration = Duration::from_secs(2);
/// How long the start tries again, and how often. The caller waits longer than that.
const START_FOR: Duration = Duration::from_secs(3);
const START_EVERY: Duration = Duration::from_millis(250);

#[path = "../../../pw_dump.rs"]
mod pw_dump;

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

impl Want {
    /// Try the stream first. A server may list a stream but refuse a direct recording of it.
    /// In that case use the monitor of the output the call actually plays through.
    fn open<T>(
        &self,
        stop: &AtomicBool,
        mut open: impl FnMut(&Self) -> Result<T, CaptureError>,
    ) -> Result<(T, bool), CaptureError> {
        match open(self) {
            Ok(stream) => Ok((stream, self.stream.is_some())),
            Err(error) if self.stream.is_some() && !stop.load(Ordering::SeqCst) => {
                log::debug!("recording the call's output, not its stream: {error}");
                let output = Self {
                    sink: self.sink.clone(),
                    stream: None,
                };
                open(&output).map(|stream| (stream, false))
            }
            Err(error) => Err(error),
        }
    }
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

/// What to record now, or `None` without a sound server that answers, or without an output.
fn look(program: Option<u32>, stop: &AtomicBool) -> Option<Want> {
    let graph = pw_dump::graph(|| stop.load(Ordering::SeqCst))?;
    want(&graph, program, is_under)
}

/// The PulseAudio client has a background thread that owns the socket and the audio callback.
/// Wake it even if the server never answers a stream creation or deletion request.
struct Disconnect(UnixStream);

impl Drop for Disconnect {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

/// Connects to the server at `path`. The handshake reads the socket on this thread, so the
/// socket gets the limit.
fn connect(path: &Path) -> Result<(Client, Disconnect), CaptureError> {
    let socket = pw_dump::pulse::connect(path).map_err(failed)?;
    socket
        .set_read_timeout(Some(SERVER_TIMEOUT))
        .map_err(failed)?;
    socket
        .set_write_timeout(Some(SERVER_TIMEOUT))
        .map_err(failed)?;
    let disconnect = Disconnect(socket.try_clone().map_err(failed)?);
    let cookie = Some(pw_dump::pulse::cookie());
    let client = Client::new_unix(c"hushpen-meeting", socket, cookie).map_err(failed)?;
    Ok((client, disconnect))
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
    _disconnect: Disconnect,
    stream: RecordStream,
    /// The stream ends with its connection.
    _client: Client,
}

impl Stream {
    fn open(want: &Want, tx: &Sender<Msg>, stop: &AtomicBool) -> Result<Self, CaptureError> {
        if stop.load(Ordering::SeqCst) {
            return Err(failed("recording stopped"));
        }
        let path = pulseaudio::socket_path_from_env()
            .ok_or_else(|| failed("there is no PulseAudio server"))?;
        let (client, disconnect) = connect(&path)?;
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
            _disconnect: disconnect,
            stream,
            _client: client,
        })
    }

    /// Whether the server still knows the stream.
    fn alive(&self, stop: &AtomicBool) -> bool {
        answer(self.stream.timing_info(), stop).is_ok()
    }
}

/// Tries until it opens, `stop`, or `limit`. A sound server that restarts as the call starts, or
/// an output that is still being chosen, would cost the other side of the whole call.
fn open_first<T>(
    mut open: impl FnMut() -> Result<T, CaptureError>,
    stop: &AtomicBool,
    limit: Duration,
) -> Result<T, CaptureError> {
    let until = Instant::now() + limit;
    loop {
        match open() {
            Ok(opened) => return Ok(opened),
            Err(error) if stop.load(Ordering::SeqCst) || Instant::now() + START_EVERY > until => {
                return Err(error);
            }
            Err(error) => log::debug!("the computer's sound is tried again: {error}"),
        }
        std::thread::sleep(START_EVERY);
    }
}

/// Records until `stop`, and follows the call's stream and the default output as they change.
pub(super) fn record(
    program: Option<u32>,
    tx: &Sender<Msg>,
    stop: &AtomicBool,
    opened: &Sender<Result<Scope, CaptureError>>,
) -> Result<(), CaptureError> {
    let open = |wanted: &Want| wanted.open(stop, |want| Stream::open(want, tx, stop));
    let first = || -> Result<_, CaptureError> {
        let wanted = look(program, stop)
            .ok_or_else(|| failed("this computer needs PipeWire or PulseAudio, and an output"))?;
        let (stream, direct) = open(&wanted)?;
        Ok((wanted, stream, direct))
    };
    let (mut wanted, stream, direct) = open_first(first, stop, START_FOR)?;
    let mut stream = Some(stream);
    let _ = opened.send(Ok(match (program, direct) {
        (Some(id), true) => Scope::Program(id),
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
        let Some(now) = look(program, stop) else {
            continue;
        };
        if now != wanted || !stream.as_ref().is_some_and(|stream| stream.alive(stop)) {
            drop(stream.take());
            // The call can end while the server is slow or the output changes.
            if stop.load(Ordering::SeqCst) {
                break;
            }
            stream = open(&now)
                .map(|(stream, _)| stream)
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
    use std::io::Read as _;
    use std::process::Command;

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
    fn a_call_told_by_the_pulseaudio_server_is_recorded_alone() {
        let graph = pw_dump::pulse::tests::call().graph();
        let same = |id, program| id == program;
        let of = |stream| Want {
            sink: "speaker".into(),
            stream,
        };
        assert_eq!(want(&graph, Some(34), same), Some(of(Some(55))));
        // Its one stream goes to no output yet, so the whole output holds the call.
        assert_eq!(want(&graph, Some(41), same), Some(of(None)));
    }

    #[test]
    fn a_refused_direct_stream_falls_back_to_the_calls_own_output() {
        let stop = AtomicBool::new(false);
        let call = Want {
            sink: "headset".into(),
            stream: Some(55),
        };
        let mut attempted = Vec::new();
        let (opened, direct) = call
            .open(&stop, |want| {
                attempted.push(want.clone());
                if want.stream.is_some() {
                    Err(failed("direct recording refused"))
                } else {
                    Ok(want.sink.clone())
                }
            })
            .unwrap();
        assert_eq!(opened, "headset");
        assert!(!direct);
        assert_eq!(attempted.len(), 2);
        assert_eq!(attempted[0], call);
        assert_eq!(attempted[1].stream, None);

        assert_eq!(
            call.open(&stop, |want| Ok(want.stream)).unwrap(),
            (Some(55), true)
        );
    }

    #[test]
    fn a_cancelled_open_does_not_try_the_output_monitor() {
        let stop = AtomicBool::new(false);
        let call = Want {
            sink: "headset".into(),
            stream: Some(55),
        };
        let error = call.open(&stop, |want| {
            assert_eq!(want, &call);
            stop.store(true, Ordering::SeqCst);
            Err::<(), _>(failed("recording stopped"))
        });
        let error = error.unwrap_err().to_string();
        assert!(error.ends_with("recording stopped"));
    }

    #[test]
    fn the_start_waits_for_a_sound_server_that_comes_back() {
        let go = AtomicBool::new(false);
        let mut tries = 0;
        let mut third = || {
            tries += 1;
            if tries < 3 {
                return Err(failed("restarting"));
            }
            Ok(tries)
        };
        assert_eq!(open_first(&mut third, &go, START_FOR).unwrap(), 3);

        // It stays away: the last reason is told, before the caller stops waiting.
        let started = Instant::now();
        let mut tries = 0;
        let mut never = || {
            tries += 1;
            Err::<(), _>(failed(format!("try {tries}")))
        };
        let error = open_first(&mut never, &go, 2 * START_EVERY).unwrap_err();
        assert!(error.to_string().ends_with("try 2"), "{error}");
        assert!(started.elapsed() < START_FOR);
        assert!(START_FOR < super::super::OPEN_WAIT);

        // The call ended meanwhile.
        let stop = AtomicBool::new(true);
        let mut tries = 0;
        let mut once = || {
            tries += 1;
            Err::<(), _>(failed("stopped"))
        };
        assert!(open_first(&mut once, &stop, START_FOR).is_err());
        assert_eq!(tries, 1);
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
    fn disconnect_ends_loopback_even_when_the_client_still_holds_the_socket() {
        let (client, mut server) = UnixStream::pair().unwrap();
        server.set_read_timeout(Some(WAIT)).unwrap();
        let disconnect = Disconnect(client.try_clone().unwrap());
        drop(disconnect);
        assert_eq!(server.read(&mut [0]).unwrap(), 0);
        assert!(
            client.peer_addr().is_ok(),
            "the client still owns its handle"
        );
    }

    #[test]
    fn dumps_larger_than_the_socket_buffer_are_drained_and_runaway_output_is_rejected() {
        let mut large = Command::new("head");
        large.args(["-c", "1048576", "/dev/zero"]);
        let bytes = pw_dump::output(large, pw_dump::TIMEOUT, || false).unwrap();
        assert_eq!(bytes.len(), 1024 * 1024);

        let mut runaway = Command::new("cat");
        runaway.arg("/dev/zero");
        assert_eq!(pw_dump::output(runaway, pw_dump::TIMEOUT, || false), None);
    }

    #[test]
    fn stop_cancels_a_stalled_dump_before_its_deadline() {
        let mut slow = Command::new("sleep");
        slow.arg("10");
        let started = Instant::now();
        assert_eq!(
            pw_dump::output(slow, pw_dump::TIMEOUT, || started.elapsed() >= WAIT),
            None
        );
        assert!(started.elapsed() < pw_dump::TIMEOUT / 2);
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
}
