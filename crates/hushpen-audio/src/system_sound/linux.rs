//! A record stream of the PipeWire PulseAudio server: on the one stream a program plays, or on
//! the monitor of the default output.

use super::Scope;
use crate::capture::{Msg, Source};
use crate::error::CaptureError;
use hushpen_core::meeting::pipewire::{self, Graph};
use pulseaudio::{Client, RecordStream, protocol};
use std::ffi::CString;
use std::io::Read as _;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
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

struct Stream {
    stream: RecordStream,
    /// The stream ends with its connection.
    _client: Client,
}

impl Stream {
    fn open(want: &Want, tx: &Sender<Msg>) -> Result<Self, CaptureError> {
        let client = Client::from_env(c"hushpen-meeting").map_err(failed)?;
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
        let heard = move |bytes: &[u8]| {
            let data = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|sample| f32::from_le_bytes(*sample))
                .collect();
            let _ = tx.send(Msg::Frames {
                source: Source::Mic,
                rate: RATE,
                channels: CHANNELS,
                data,
                at: Instant::now(),
            });
        };
        let stream = futures::executor::block_on(client.create_record_stream(params, heard))
            .map_err(failed)?;
        Ok(Self {
            stream,
            _client: client,
        })
    }

    /// Whether the server still knows the stream.
    fn alive(&self) -> bool {
        futures::executor::block_on(self.stream.timing_info()).is_ok()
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
    let mut stream = Some(Stream::open(&wanted, tx)?);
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
        if now != wanted || !stream.as_ref().is_some_and(Stream::alive) {
            drop(stream.take());
            stream = Stream::open(&now, tx)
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
