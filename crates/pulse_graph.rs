//! The streams `pw-dump` would show, asked from the PulseAudio server instead: a computer that
//! has PulseAudio only, or a PipeWire whose `pw-dump` is not installed. Shared like `pw_dump.rs`.

use hushpen_core::meeting::pipewire::{Graph, Stream};
use pulseaudio::protocol::{self, Command, CommandReply, Prop, Props};
use std::ffi::CString;
use std::io::{BufReader, ErrorKind, Read};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

const CANCEL_POLL: Duration = Duration::from_millis(50);

/// What the server lists.
#[derive(Default)]
pub struct Lists {
    pub default_sink: Option<CString>,
    pub sinks: Vec<protocol::SinkInfo>,
    pub sources: Vec<protocol::SourceInfo>,
    pub clients: Vec<protocol::ClientInfo>,
    pub playing: Vec<protocol::SinkInputInfo>,
    pub recording: Vec<protocol::SourceOutputInfo>,
}

fn text(props: &Props, prop: Prop) -> Option<&str> {
    let value = std::str::from_utf8(props.get(prop)?).ok()?;
    Some(value.trim_end_matches('\0'))
}

impl Lists {
    /// What a stream says about its program. PulseAudio copies that to each stream, PipeWire
    /// keeps it with the client.
    fn said<'a>(&'a self, props: &'a Props, client: Option<u32>, prop: Prop) -> Option<&'a str> {
        text(props, prop).or_else(|| {
            let client = self.clients.iter().find(|c| Some(c.index) == client)?;
            text(&client.props, prop)
        })
    }

    /// The running streams, by the rules of `hushpen_core::meeting::pipewire::read`.
    pub fn graph(&self) -> Graph {
        let stream = |props, client, serial, input, sink| {
            Some(Stream {
                binary: self
                    .said(props, client, Prop::ApplicationProcessBinary)?
                    .to_owned(),
                pid: self
                    .said(props, client, Prop::ApplicationProcessId)
                    .and_then(|id| id.parse().ok())
                    .unwrap_or(0),
                serial,
                input,
                sink,
            })
        };
        let sink = |index| {
            let sink = self.sinks.iter().find(|sink| sink.index == index)?;
            Some(sink.name.to_str().ok()?.to_owned())
        };
        // A paused stream takes and gives no sound.
        let playing = self.playing.iter().filter(|input| !input.corked);
        let playing = playing.filter_map(|input| {
            let to = sink(input.sink_index);
            stream(&input.props, input.client_index, input.index, false, to)
        });
        // Only a real microphone counts: not the monitor of an output, not one playing stream,
        // which has no source here, and not a stream that only draws a level meter.
        let recording = self.recording.iter().filter(|output| {
            !output.corked
                && output.resample_method.as_deref() != Some(c"peaks")
                && self.sources.iter().any(|source| {
                    source.index == output.source_index && source.monitor_of_sink_index.is_none()
                })
        });
        let recording = recording.filter_map(|output| {
            stream(&output.props, output.client_index, output.index, true, None)
        });
        // The default can name an output that is gone. Then only a single output is sure.
        let default = self.default_sink.as_ref();
        let default = default.filter(|name| self.sinks.iter().any(|sink| sink.name == **name));
        let default = default.or(match &self.sinks[..] {
            [only] => Some(&only.name),
            _ => None,
        });
        Graph {
            streams: playing.chain(recording).collect(),
            default_sink: default.and_then(|name| Some(name.to_str().ok()?.to_owned())),
        }
    }
}

/// The cookie to show the server. PulseAudio hangs up on one that is not 256 bytes long, so a
/// user without a cookie file shows zeros, and gets in as the user the server runs as.
pub fn cookie() -> Vec<u8> {
    let path = pulseaudio::cookie_path_from_env();
    let cookie = path.and_then(|path| std::fs::read(path).ok());
    let mut cookie = cookie.unwrap_or_default();
    cookie.resize(256, 0);
    cookie
}

/// Connects to the server at `path`. Without its cookie, PulseAudio goes by the user the first
/// message comes from, and it asks the system for that only after it took the connection, which
/// can be too late. So this side asks for it to be sent.
pub fn connect(path: &Path) -> std::io::Result<UnixStream> {
    let socket = UnixStream::connect(path)?;
    rustix::net::sockopt::set_socket_passcred(&socket, true)?;
    Ok(socket)
}

/// Reads with one deadline for the whole talk, and looks for a stop while it waits.
struct Timed<'a, F> {
    socket: &'a UnixStream,
    until: Instant,
    stopped: &'a F,
}

impl<F: Fn() -> bool> Read for Timed<'_, F> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let left = self.until.saturating_duration_since(Instant::now());
            if left.is_zero() || (self.stopped)() {
                return Err(ErrorKind::TimedOut.into());
            }
            self.socket.set_read_timeout(Some(left.min(CANCEL_POLL)))?;
            match self.socket.read(buf) {
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) => {}
                answer => return answer,
            }
        }
    }
}

struct Talk<'a, F> {
    socket: &'a UnixStream,
    reader: BufReader<Timed<'a, F>>,
    asked: u32,
    version: u16,
}

impl<F: Fn() -> bool> Talk<'_, F> {
    fn ask<R: CommandReply>(&mut self, command: Command) -> Option<R> {
        let mut socket = self.socket;
        let answer =
            protocol::write_command_message(&mut socket, self.asked, &command, self.version)
                .and_then(|()| protocol::read_reply_message(&mut self.reader, self.version));
        self.asked += 1;
        match answer {
            Ok((seq, answer)) => (seq + 1 == self.asked).then_some(answer),
            Err(error) => {
                log::debug!("the PulseAudio server gave no answer: {error}");
                None
            }
        }
    }
}

/// Asks the server at `path`, or `None` when there is none, it refuses, or it gives no answer
/// within `timeout`.
pub fn lists(path: &Path, timeout: Duration, stopped: &impl Fn() -> bool) -> Option<Lists> {
    if stopped() || timeout.is_zero() {
        return None;
    }
    let until = Instant::now() + timeout;
    let socket = connect(path).ok()?;
    socket.set_write_timeout(Some(timeout)).ok()?;
    let timed = Timed {
        socket: &socket,
        until,
        stopped,
    };
    let mut talk = Talk {
        socket: &socket,
        reader: BufReader::new(timed),
        asked: 0,
        version: protocol::MAX_VERSION,
    };
    let auth: protocol::AuthReply = talk.ask(Command::Auth(protocol::AuthParams {
        version: protocol::MAX_VERSION,
        supports_shm: false,
        supports_memfd: false,
        cookie: cookie(),
    }))?;
    talk.version = auth.version.min(protocol::MAX_VERSION);
    let mut props = Props::new();
    props.set(Prop::ApplicationName, c"hushpen-meeting");
    let _: protocol::SetClientNameReply = talk.ask(Command::SetClientName(props))?;
    let server: protocol::ServerInfo = talk.ask(Command::GetServerInfo)?;
    Some(Lists {
        default_sink: server.default_sink_name,
        sinks: talk.ask(Command::GetSinkInfoList)?,
        sources: talk.ask(Command::GetSourceInfoList)?,
        clients: talk.ask(Command::GetClientInfoList)?,
        playing: talk.ask(Command::GetSinkInputInfoList)?,
        recording: talk.ask(Command::GetSourceOutputInfoList)?,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn props(binary: Option<&str>, pid: Option<&str>) -> Props {
        let mut props = Props::new();
        for (prop, value) in [
            (Prop::ApplicationProcessBinary, binary),
            (Prop::ApplicationProcessId, pid),
        ] {
            if let Some(value) = value {
                props.set(prop, CString::new(value).unwrap());
            }
        }
        props
    }

    fn sink(index: u32, name: &str) -> protocol::SinkInfo {
        protocol::SinkInfo {
            index,
            name: CString::new(name).unwrap(),
            ..Default::default()
        }
    }

    fn source(index: u32, monitor_of: Option<u32>) -> protocol::SourceInfo {
        protocol::SourceInfo {
            index,
            name: CString::new(format!("source-{index}")).unwrap(),
            monitor_of_sink_index: monitor_of,
            ..Default::default()
        }
    }

    fn plays(index: u32, sink: u32, props: Props) -> protocol::SinkInputInfo {
        protocol::SinkInputInfo {
            index,
            sink_index: sink,
            props,
            ..Default::default()
        }
    }

    fn records(index: u32, source: u32, props: Props) -> protocol::SourceOutputInfo {
        protocol::SourceOutputInfo {
            index,
            source_index: source,
            props,
            ..Default::default()
        }
    }

    /// The call of `pipewire_call.json` as a PulseAudio server tells it: `zoom` on the
    /// microphone and the speaker, music, and recorders that are no microphone users.
    pub fn call() -> Lists {
        let zoom = || props(Some("zoom"), Some("34"));
        let meter = protocol::SourceOutputInfo {
            resample_method: Some(c"peaks".into()),
            ..records(61, 2, props(Some("pavucontrol"), Some("37")))
        };
        let paused = protocol::SourceOutputInfo {
            corked: true,
            ..records(62, 2, props(Some("firefox"), Some("38")))
        };
        Lists {
            default_sink: Some(c"speaker".into()),
            sinks: vec![sink(1, "speaker")],
            sources: vec![source(1, Some(1)), source(2, None)],
            clients: vec![protocol::ClientInfo {
                index: 7,
                props: props(Some("teams-for-linux"), Some("41")),
                ..Default::default()
            }],
            playing: vec![
                plays(55, 1, zoom()),
                plays(57, 1, props(Some("music"), Some("35"))),
                // PipeWire: the name is with the client, and the stream is not linked yet.
                protocol::SinkInputInfo {
                    client_index: Some(7),
                    ..plays(63, u32::MAX, Props::new())
                },
                protocol::SinkInputInfo {
                    corked: true,
                    ..plays(64, 1, zoom())
                },
                plays(65, 1, Props::new()),
            ],
            recording: vec![
                records(56, 2, zoom()),
                // The monitor of the speaker, and one playing stream, which has no source.
                records(59, 1, props(Some("pacat"), Some("36"))),
                records(60, u32::MAX, props(Some("pacat"), Some("36"))),
                meter,
                paused,
                protocol::SourceOutputInfo {
                    client_index: Some(7),
                    ..records(66, 2, Props::new())
                },
            ],
        }
    }

    /// A server that answers `answers` commands of each connection from `lists`, then is silent.
    /// Without lists it lets nobody in.
    pub fn serve(
        lists: Option<Lists>,
        answers: usize,
    ) -> (tempfile::TempDir, std::path::PathBuf, Arc<AtomicUsize>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native");
        let listener = UnixListener::bind(&path).unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&connections);
        std::thread::spawn(move || {
            let version = protocol::MAX_VERSION;
            'connections: for socket in listener.incoming() {
                let Ok(socket) = socket else { break };
                counted.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(&socket);
                for _ in 0..answers {
                    let Ok((seq, command)) = protocol::read_command_message(&mut reader, version)
                    else {
                        break;
                    };
                    let mut to = &socket;
                    let Some(lists) = &lists else {
                        let refused = protocol::PulseError::AccessDenied;
                        protocol::write_error(&mut to, seq, &refused).unwrap();
                        continue;
                    };
                    let sent = match command {
                        // PulseAudio hangs up on a cookie of another length.
                        Command::Auth(auth) if auth.cookie.len() != 256 => continue 'connections,
                        Command::Auth(_) => {
                            let reply = protocol::AuthReply {
                                version,
                                ..Default::default()
                            };
                            protocol::write_reply_message(&mut to, seq, &reply, version)
                        }
                        Command::SetClientName(_) => {
                            let reply = protocol::SetClientNameReply { client_id: 1 };
                            protocol::write_reply_message(&mut to, seq, &reply, version)
                        }
                        Command::GetServerInfo => {
                            let reply = protocol::ServerInfo {
                                default_sink_name: lists.default_sink.clone(),
                                ..Default::default()
                            };
                            protocol::write_reply_message(&mut to, seq, &reply, version)
                        }
                        Command::GetSinkInfoList => {
                            protocol::write_reply_message(&mut to, seq, &lists.sinks, version)
                        }
                        Command::GetSourceInfoList => {
                            protocol::write_reply_message(&mut to, seq, &lists.sources, version)
                        }
                        Command::GetClientInfoList => {
                            protocol::write_reply_message(&mut to, seq, &lists.clients, version)
                        }
                        Command::GetSinkInputInfoList => {
                            protocol::write_reply_message(&mut to, seq, &lists.playing, version)
                        }
                        Command::GetSourceOutputInfoList => {
                            protocol::write_reply_message(&mut to, seq, &lists.recording, version)
                        }
                        other => panic!("not asked by the probe: {other:?}"),
                    };
                    sent.unwrap();
                }
                // A hung server keeps the connection and says nothing more.
                let _ = reader.read(&mut [0]);
            }
        });
        (dir, path, connections)
    }

    fn stream(binary: &str, pid: u32, serial: u32, input: bool, sink: Option<&str>) -> Stream {
        Stream {
            binary: binary.into(),
            pid,
            serial,
            input,
            sink: sink.map(str::to_owned),
        }
    }

    #[test]
    fn a_pulseaudio_server_names_the_streams_of_a_call() {
        let (_dir, path, _) = serve(Some(call()), usize::MAX);
        let graph = lists(&path, Duration::from_secs(5), &|| false)
            .unwrap()
            .graph();
        assert_eq!(graph.default_sink.as_deref(), Some("speaker"));
        let speaker = Some("speaker");
        assert_eq!(
            graph.streams,
            [
                stream("zoom", 34, 55, false, speaker),
                stream("music", 35, 57, false, speaker),
                stream("teams-for-linux", 41, 63, false, None),
                stream("zoom", 34, 56, true, None),
                stream("teams-for-linux", 41, 66, true, None),
            ]
        );
        assert_eq!(graph.voice(|pid| pid == 34).map(|s| s.serial), Some(55));
        assert_eq!(cookie().len(), 256, "with a cookie file or without");
    }

    #[test]
    fn an_output_that_is_gone_is_not_the_default() {
        let mut lists = call();
        lists.default_sink = Some(c"headset".into());
        assert_eq!(lists.graph().default_sink.as_deref(), Some("speaker"));
        lists.sinks.push(sink(2, "hdmi"));
        assert_eq!(lists.graph().default_sink, None, "no safe default");
        lists.default_sink = Some(c"hdmi".into());
        assert_eq!(lists.graph().default_sink.as_deref(), Some("hdmi"));
        lists.sinks.clear();
        assert_eq!(lists.graph().default_sink, None);
        assert_eq!(Lists::default().graph(), Graph::default());
    }

    #[test]
    fn no_server_a_refusal_and_a_silent_server_give_no_answer_in_time() {
        let dir = tempfile::tempdir().unwrap();
        let long = Duration::from_secs(30);
        let started = Instant::now();
        assert!(lists(&dir.path().join("native"), long, &|| false).is_none());
        // A socket file that nobody listens on, as a server leaves behind when it is killed.
        let dead = dir.path().join("dead");
        drop(UnixListener::bind(&dead).unwrap());
        assert!(lists(&dead, long, &|| false).is_none());
        let (_dir, path, _) = serve(None, usize::MAX);
        assert!(lists(&path, long, &|| false).is_none(), "another user's");
        assert!(started.elapsed() < Duration::from_secs(2));

        // It hangs at every step of the talk, as a server that restarts can.
        for answers in 0..8 {
            let (_dir, path, _) = serve(Some(call()), answers);
            let started = Instant::now();
            assert!(lists(&path, Duration::from_millis(150), &|| false).is_none());
            assert!(started.elapsed() < Duration::from_secs(2), "{answers}");
        }
        let (_dir, path, _) = serve(Some(call()), 8);
        assert!(lists(&path, long, &|| false).is_some());

        let (_dir, path, connections) = serve(Some(call()), 0);
        let started = Instant::now();
        let stop = || started.elapsed() >= Duration::from_millis(100);
        assert!(lists(&path, long, &stop).is_none());
        assert!(started.elapsed() < Duration::from_secs(2), "a stop ends it");
        assert!(lists(&path, long, &|| true).is_none());
        assert_eq!(connections.load(Ordering::SeqCst), 1, "stopped before it");
    }
}
