//! Desktop loopback API. Device sharing runs in a different process with a
//! different trust boundary. Both use the same bounded HTTP and upload parser.
//! Same-account programs can read the key and impersonate any client, consume
//! model time, or use every enabled part. Client labels are never identity.
mod client;
mod jobs;
mod skill;
#[cfg(test)]
mod tests;
pub use client::{TestResult, command, test, test_part};
pub(crate) use jobs::Desktop;
pub use skill::{Skill, SkillState, VERSION, install, remove, skills};

use crate::controller::CancelToken;
use futures::channel::mpsc::UnboundedSender;
use hushpen_core::audio_http::{Head, multipart, read_head};
use serde_json::{Map, Value, json};
use std::{
    borrow::Cow,
    fs,
    io::{self, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const OFF: &str = "Open Hushpen and turn on Agents in Settings.";
const BUSY: &str = "Hushpen is busy. Try again after dictation.";
const MAX_AUDIO: usize = 25 * 1024 * 1024;
const MAX_TEXT: usize = 16 * 1024;
const PARTS: [&str; 5] = ["transcribe", "speak", "clean", "ask", "history"];
type Error = (u16, Cow<'static, str>);
type Answer = Result<Body, Error>;
#[derive(Debug, Default, PartialEq)]
struct Body {
    kind: &'static str,
    bytes: Vec<u8>,
}
const JSON: &str = "application/json";
const BAD: Error = error(400, "Invalid request. Check the input and model name.");
const UNAVAILABLE: Error = error(503, "The selected local model is unavailable.");
const CANCEL: Error = error(503, "The request was cancelled.");
const TOO_BIG: Error = error(413, "The request is too large.");
const WAIT: Error = error(429, BUSY);
const fn error(code: u16, text: &'static str) -> Error {
    (code, Cow::Borrowed(text))
}
type Sender = UnboundedSender<Work>;

pub use hushpen_store::agent_log::Recent;
use hushpen_store::{agent_log, data_dir::DataDir};
static LOG_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Where the installed models are.
static DATA: Mutex<Option<DataDir>> = Mutex::new(None);
use hushpen_store::time::now_unix_ms as now;
#[derive(Clone)]
struct Access {
    port: u16,
    key: String,
}
struct Server {
    limits: Limits,
    moved: bool,
    _live: fs::File,
    access: Access,
    file: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    enabled: Vec<&'static str>,
    active: Option<Active>,
}
/// The request that runs now.
#[derive(Clone, Default)]
struct Active {
    token: Arc<CancelToken>,
    /// It had to stop because the user started to dictate.
    dictating: Arc<AtomicBool>,
}
impl Active {
    fn stopped(&self) -> Error {
        if self.dictating.load(Ordering::Acquire) {
            WAIT
        } else {
            CANCEL
        }
    }
}
static SERVER: Mutex<Result<Server, String>> = Mutex::new(Err(String::new()));
static REFUSED: AtomicUsize = AtomicUsize::new(0);
pub fn refused_count() -> usize {
    REFUSED.load(Ordering::Relaxed)
}
pub fn port_changed() -> bool {
    current(|s| s.moved).unwrap_or(false)
}
pub fn ask_paused() -> bool {
    current(|s| s.limits.unanswered >= 3).unwrap_or(false)
}
#[derive(Default)]
struct Limits {
    last_search: Option<Instant>,
    last_ask: Option<Instant>,
    unanswered: u8,
}
impl Limits {
    fn admit(&mut self, part: &str, now: Instant) -> Result<(), Error> {
        let (last, delay) = match part {
            "history" => (&mut self.last_search, 2),
            "ask" if self.unanswered >= 3 => {
                return Err(error(
                    403,
                    "Turn Ask off and on again to allow more questions.",
                ));
            }
            "ask" => (&mut self.last_ask, 15),
            _ => return Ok(()),
        };
        if last.is_some_and(|t| now.duration_since(t) < Duration::from_secs(delay)) {
            return Err(error(429, "Wait before trying again."));
        }
        *last = Some(now);
        if part == "ask" {
            self.unanswered += 1
        }
        Ok(())
    }
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn current<T>(f: impl FnOnce(&Server) -> T) -> Result<T, String> {
    lock(&SERVER)
        .as_ref()
        .map(f)
        .map_err(|e| if e.is_empty() { OFF.into() } else { e.clone() })
}
pub fn status() -> Result<String, String> {
    current(|s| format!("http://127.0.0.1:{}/v1", s.access.port))
}
pub fn key() -> Result<String, String> {
    current(|s| s.access.key.clone())
}
pub fn recent() -> Vec<Recent> {
    recent_page(0, 50)
}
pub fn recent_page(offset: usize, limit: usize) -> Vec<Recent> {
    let Some(dir) = lock(&LOG_DIR).clone() else {
        return vec![];
    };
    agent_log::page(&dir, now(), offset, limit).unwrap_or_default()
}
pub fn clear_recent() -> Result<(), String> {
    REFUSED.store(0, Ordering::Relaxed);
    let Some(dir) = lock(&LOG_DIR).clone() else {
        return Ok(());
    };
    agent_log::clear(&dir).map_err(|_| "Could not clear request history.".into())
}
pub fn rotate_key() -> Result<(), String> {
    let mut guard = lock(&SERVER);
    let server = guard.as_mut().map_err(|_| OFF.to_owned())?;
    let next = Access {
        port: server.access.port,
        key: random()?,
    };
    next.save(&server.file)?;
    server.access = next;
    server.cancel();
    Ok(())
}
fn random() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| "Could not generate a key.")?;
    use base64::Engine;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
}
impl Access {
    fn read(path: &Path) -> Option<Self> {
        let s = fs::read_to_string(path).ok()?;
        let (port, key) = s.split_once(' ')?;
        if key.len() != 43
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return None;
        }
        Some(Self {
            port: port.parse().ok()?,
            key: key.into(),
        })
    }
    fn save(&self, path: &Path) -> Result<(), String> {
        hushpen_store::atomic::write_private(
            path,
            format!("{} {}", self.port, self.key).as_bytes(),
            0o600,
        )
        .map_err(|_| "Could not save the local access key.".into())
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.cancel();
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, self.access.port).into(),
            Duration::from_millis(200),
        );
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl Server {
    fn save_ask_pause(&self) {
        let file = self.file.with_extension("ask_paused");
        if self.limits.unanswered >= 3 {
            let _ = hushpen_store::atomic::write_private(&file, b"1", 0o600);
        } else if file.is_file() {
            let _ = fs::remove_file(file);
        }
    }
    fn cancel(&mut self) {
        if let Some(job) = self.active.take() {
            job.token.cancel()
        }
    }
    /// The user's own dictation goes first. The caller hears "busy", so it tries again.
    fn make_way(&mut self) {
        if let Some(job) = &self.active {
            job.dictating.store(true, Ordering::Release)
        }
        self.cancel()
    }
    fn start(file: PathBuf, tx: Sender) -> Result<Self, String> {
        let saved = Access::read(&file);
        let port = saved.as_ref().map_or(0, |a| a.port);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .or_else(|_| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|_| "Could not open a local Agents port.")?;
        let port = listener.local_addr().map_err(|_| OFF)?.port();
        let moved = saved.as_ref().is_some_and(|a| a.port != port);
        let access = match saved {
            Some(a) if !moved => a,
            _ => Access {
                port,
                key: random()?,
            },
        };
        access.save(&file)?;
        let live = fs::File::create(file.with_extension("live")).map_err(|_| OFF)?;
        live.try_lock().map_err(|_| OFF)?;
        let stop = Arc::new(AtomicBool::new(false));
        let closed = stop.clone();
        let thread = std::thread::Builder::new()
            .spawn(move || {
                let count = Arc::new(AtomicUsize::new(0));
                for connection in listener.incoming() {
                    if closed.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(mut socket) = connection else { continue };
                    if count.load(Ordering::Acquire) >= 8 {
                        continue;
                    }
                    count.fetch_add(1, Ordering::AcqRel);
                    let (used, tx, closed) = (count.clone(), tx.clone(), closed.clone());
                    if std::thread::Builder::new()
                        .spawn(move || {
                            let _ = socket.set_read_timeout(Some(Duration::from_secs(10)));
                            let _ = socket.set_write_timeout(Some(Duration::from_secs(10)));
                            let answer = serve(&mut socket, &tx, &closed);
                            let refused = answer.is_err();
                            if send(&mut socket, answer).is_ok() && refused {
                                // Closing with unread bytes can reset TCP before the
                                // caller receives its refusal. Finish the response
                                // first and discard a bounded in-flight body.
                                let _ = socket.shutdown(std::net::Shutdown::Write);
                                let mut tail = Timed {
                                    socket: &socket,
                                    end: Instant::now() + Duration::from_secs(1),
                                }
                                .take(MAX_AUDIO as u64);
                                let _ = io::copy(&mut tail, &mut io::sink());
                            }
                            used.fetch_sub(1, Ordering::AcqRel);
                        })
                        .is_err()
                    {
                        count.fetch_sub(1, Ordering::AcqRel);
                    }
                }
            })
            .map_err(|_| OFF)?;
        Ok(Self {
            limits: Limits {
                unanswered: if file.with_extension("ask_paused").exists() {
                    3
                } else {
                    0
                },
                ..Default::default()
            },
            moved,
            _live: live,
            access,
            file,
            stop,
            thread: Some(thread),
            enabled: vec![],
            active: None,
        })
    }
}
fn configure(values: &Map<String, Value>, file: &Path, tx: &Sender) {
    let mut guard = lock(&SERVER);
    if values.get("agents.enabled") != Some(&Value::Bool(true)) {
        *guard = Err(OFF.into());
        return;
    }
    if guard.is_err() {
        *guard = Server::start(file.to_owned(), tx.clone());
    }
    if let Ok(s) = guard.as_mut() {
        s.cancel();
        if values.get("agents.ask") != Some(&Value::Bool(true)) {
            s.limits.unanswered = 0;
            s.save_ask_pause();
        }
        s.enabled = PARTS
            .into_iter()
            .filter(|p| values.get(&format!("agents.{p}")) == Some(&Value::Bool(true)))
            .collect();
    }
}
fn send(w: &mut impl Write, answer: Answer) -> io::Result<()> {
    let (status, kind, body) = match answer {
        Ok(Body { kind, bytes }) => (200, kind, bytes),
        Err((code, msg)) => (
            code,
            JSON,
            json!({"error":{"code":code,"message":msg}})
                .to_string()
                .into_bytes(),
        ),
    };
    write!(
        w,
        "HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        if status == 200 { "OK" } else { "Error" },
        body.len()
    )?;
    w.write_all(&body)
}
fn authorize(h: &Head, access: &Access) -> Result<&'static str, Error> {
    if h.header("host") != Some(format!("127.0.0.1:{}", access.port).as_str())
        || h.header("origin").is_some()
        || h.header("sec-fetch-site").is_some()
    {
        return Err(error(403, "Only local non-browser clients are allowed."));
    }
    if h.header("authorization")
        .and_then(|a| a.strip_prefix("Bearer "))
        != Some(access.key.as_str())
    {
        return Err(error(401, "A valid Hushpen key is required."));
    }
    if h.header("transfer-encoding").is_some() {
        return Err(BAD);
    }
    route(h)
}
fn route(h: &Head) -> Result<&'static str, Error> {
    match (h.method.as_str(), h.path.as_str()) {
        ("GET", "/health") => Ok("health"),
        ("GET", "/v1/models") => Ok("models"),
        ("POST", "/v1/audio/transcriptions") => Ok("transcribe"),
        ("POST", "/v1/audio/speech") => Ok("speak"),
        ("POST", "/v1/clean") => Ok("clean"),
        ("POST", "/v1/ask") => Ok("ask"),
        ("POST", "/v1/history") => Ok("history"),
        _ => Err(error(404, "Unknown Hushpen route.")),
    }
}
struct Timed<'a> {
    socket: &'a TcpStream,
    end: Instant,
}
impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self
            .end
            .checked_duration_since(Instant::now())
            .ok_or(io::ErrorKind::TimedOut)?;
        self.socket.set_read_timeout(Some(left))?;
        self.socket.read(buf)
    }
}
fn serve(socket: &mut TcpStream, tx: &Sender, closed: &AtomicBool) -> Answer {
    let start = Instant::now();
    let mut input = BufReader::new(Timed {
        socket,
        end: start + Duration::from_secs(5),
    });
    let access = current(|s| s.access.clone()).map_err(|_| CANCEL)?;
    let head = read_head(&mut input).ok().map(|(h, _)| h);
    input.get_mut().end = Instant::now() + Duration::from_secs(20);
    if head
        .as_ref()
        .and_then(|h| h.header("authorization"))
        .and_then(|s| s.strip_prefix("Bearer "))
        != Some(access.key.as_str())
    {
        REFUSED.fetch_add(1, Ordering::Relaxed);
        return Err(head
            .as_ref()
            .and_then(|h| authorize(h, &access).err())
            .unwrap_or(BAD));
    }
    let part = head
        .as_ref()
        .and_then(|h| route(h).ok())
        .unwrap_or("unknown");
    let result = head.as_ref().ok_or(BAD).and_then(|h| {
        authorize(h, &access)?;
        process(h, part, &mut input, tx, closed, &access, Some(socket))
    });
    let agent = head
        .as_ref()
        .and_then(|h| h.header("user-agent"))
        .and_then(|s| s.split('/').next())
        .filter(|s| is_agent_name(s))
        .unwrap_or("Unknown")
        .to_owned();
    let row = Recent {
        agent,
        part,
        unix_ms: now(),
        ms: start.elapsed().as_millis() as u64,
        done: result.is_ok(),
        code: result.as_ref().err().map_or(200, |e| e.0),
    };
    if let Some(dir) = lock(&LOG_DIR).clone() {
        let _ = agent_log::record(&dir, &row);
    }
    result
}
/// What a caller may call itself in the list of requests.
fn is_agent_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 40
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" _-".contains(&b))
}
/// The model names a part takes: its own, the one that tools made for OpenAI send, and each
/// installed model. All mean the model that the user chose in Settings, so no caller can swap it.
fn model_names(part: &str) -> Vec<Cow<'static, str>> {
    use hushpen_core::catalog::{ModelEntry, embedded};
    let catalog = embedded();
    let (alias, entries): (&[&str], Vec<&ModelEntry>) = match part {
        "transcribe" => (
            &["transcribe", "whisper-1"],
            catalog.whisper.iter().collect(),
        ),
        "speak" => (
            &["speak", "tts-1", "tts-1-hd"],
            catalog.voice.iter().collect(),
        ),
        "clean" => (&["clean"], catalog.offered_llm()),
        _ => return vec![],
    };
    let mut names: Vec<_> = alias.iter().map(|name| Cow::Borrowed(*name)).collect();
    if let Some(data) = lock(&DATA).as_ref() {
        names.extend(
            entries
                .into_iter()
                .filter(|entry| crate::models::files::ready(data, entry))
                .map(|entry| Cow::Borrowed(entry.id.as_str())),
        );
    }
    names
}
fn check_model(name: Option<&str>, names: &[Cow<'static, str>]) -> Result<(), Error> {
    match name {
        Some(name) if name != "default" && !names.iter().any(|known| known == name) => Err((
            400,
            format!(
                "Unknown model. These names work: default, {}.",
                names.join(", ")
            )
            .into(),
        )),
        _ => Ok(()),
    }
}
fn process(
    head: &Head,
    part: &'static str,
    input: &mut impl Read,
    tx: &Sender,
    closed: &AtomicBool,
    access: &Access,
    peer: Option<&TcpStream>,
) -> Answer {
    let check = |s: &Server| {
        if closed.load(Ordering::Acquire) || s.access.key != access.key {
            return Err(CANCEL);
        }
        if !matches!(part, "health" | "models") && !s.enabled.contains(&part) {
            return Err(error(403, "This part is disabled in Hushpen Agents."));
        }
        Ok(())
    };
    {
        let guard = lock(&SERVER);
        let s = guard.as_ref().map_err(|_| CANCEL)?;
        check(s)?;
        if part == "health" {
            return json_answer(json!({"ok":true}));
        }
        if part == "models" {
            return json_answer(
                json!({"object":"list","data":s.enabled.iter().flat_map(|part|model_names(part)).map(|id|json!({"object":"model","id":id,"created":0,"owned_by":"hushpen"})).collect::<Vec<_>>()}),
            );
        }
        if s.active.is_some() {
            return Err(WAIT);
        }
    }
    let size = head
        .header("content-length")
        .and_then(|n| n.parse::<usize>().ok())
        .ok_or(BAD)?;
    if size
        > if part == "transcribe" {
            MAX_AUDIO
        } else {
            MAX_TEXT * 4
        }
    {
        return Err(TOO_BIG);
    }
    let mut body = vec![0; size];
    input.read_exact(&mut body).map_err(|_| BAD)?;
    let request = parse(
        part,
        head.header("content-type").unwrap_or(""),
        &body,
        &model_names(part),
    )?;
    let active = Active::default();
    let token = active.token.clone();
    {
        let mut guard = lock(&SERVER);
        let s = guard.as_mut().map_err(|_| CANCEL)?;
        check(s)?;
        if s.active.is_some() {
            return Err(WAIT);
        }
        s.limits.admit(part, Instant::now())?;
        if part == "ask" {
            s.save_ask_pause();
        }
        s.active = Some(active.clone());
    }
    let (reply, rx) = mpsc::channel();
    let _ = tx.unbounded_send(Work {
        request,
        reply,
        token: token.clone(),
    });
    let result = wait_for_reply(&rx, peer, &token, Duration::from_secs(310));
    let mut guard = lock(&SERVER);
    if let Ok(s) = guard.as_mut()
        && s.active
            .as_ref()
            .is_some_and(|a| Arc::ptr_eq(&a.token, &token))
    {
        s.active = None;
        if part == "ask" && result.is_ok() {
            s.limits.unanswered = 0;
            s.save_ask_pause();
        }
    }
    if token.is_cancelled() {
        return Err(active.stopped());
    }
    if result == Err(CANCEL) {
        token.cancel();
    }
    result
}
fn wait_for_reply(
    rx: &mpsc::Receiver<Answer>,
    peer: Option<&TcpStream>,
    token: &CancelToken,
    timeout: Duration,
) -> Answer {
    let until = Instant::now() + timeout;
    if let Some(socket) = peer {
        socket
            .set_read_timeout(Some(Duration::from_millis(5)))
            .map_err(|_| CANCEL)?;
    }
    while Instant::now() < until && !token.is_cancelled() {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(answer) => return answer,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if let Some(socket) = peer {
            match socket.peek(&mut [0]) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                _ => break,
            }
        }
    }
    token.cancel();
    Err(CANCEL)
}
fn json_answer(value: Value) -> Answer {
    Ok(Body {
        kind: JSON,
        bytes: value.to_string().into_bytes(),
    })
}
fn text_answer(text: String) -> Answer {
    json_answer(json!({"text":text}))
}
struct Work {
    request: Request,
    reply: mpsc::Sender<Answer>,
    token: Arc<CancelToken>,
}
/// How a transcription comes back, with the names that OpenAI gives them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Format {
    Json,
    Text,
    Verbose,
}
impl Format {
    fn named(name: Option<&str>) -> Result<Self, Error> {
        match name {
            None | Some("json") => Ok(Self::Json),
            Some("text") => Ok(Self::Text),
            Some("verbose_json") => Ok(Self::Verbose),
            _ => Err(error(
                400,
                "Unknown response_format. These work: json, text, verbose_json.",
            )),
        }
    }
    /// Only what Hushpen knows: a language that nobody heard or chose is left out.
    fn answer(self, text: &str, language: &str, ms: u64) -> Answer {
        match self {
            Self::Json => text_answer(text.into()),
            Self::Text => Ok(Body {
                kind: "text/plain; charset=utf-8",
                bytes: text.into(),
            }),
            Self::Verbose => {
                let mut value =
                    json!({"task":"transcribe","text":text,"duration":ms as f64 / 1000.0});
                if !matches!(language, "" | "und" | "auto") {
                    value["language"] = language.into();
                }
                json_answer(value)
            }
        }
    }
}
enum Request {
    Audio(Vec<u8>, String, Option<String>, Format),
    Speech(String, String, Option<f32>, bool),
    Clean(String),
    History(Option<String>),
}
fn parse(
    part: &str,
    kind: &str,
    body: &[u8],
    models: &[Cow<'static, str>],
) -> Result<Request, Error> {
    if part == "transcribe" {
        let u = multipart(kind, body).ok_or(BAD)?;
        if u.file.is_empty()
            || u.fields.get("language").is_some_and(|s| {
                s.len() > 32 || !s.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
            })
            || u.file_name.contains(['/', '\\', ':'])
            // Tools made for OpenAI also send a prompt and a temperature. Both are only hints.
            || u.fields.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "model" | "language" | "response_format" | "prompt" | "temperature"
                )
            })
        {
            return Err(BAD);
        }
        let field = |name| u.fields.get(name).map(String::as_str);
        check_model(field("model"), models)?;
        let format = Format::named(field("response_format"))?;
        let ext = u.file_name.rsplit_once('.').map_or("wav", |(_, ext)| ext);
        if ext.len() > 8 || !ext.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err(BAD);
        }
        return Ok(Request::Audio(
            u.file,
            ext.into(),
            u.fields.get("language").cloned(),
            format,
        ));
    }
    if kind.split(';').next() != Some("application/json") {
        return Err(BAD);
    }
    let v: Value = serde_json::from_slice(body).map_err(|_| BAD)?;
    let obj = v.as_object().ok_or(BAD)?;
    if obj.keys().any(|key| !match part {
        "history" => matches!(key.as_str(), "query" | "count"),
        "speak" => matches!(
            key.as_str(),
            "model" | "input" | "speed" | "voice" | "response_format"
        ),
        "clean" => matches!(key.as_str(), "input" | "model"),
        _ => key == "input",
    }) {
        return Err(BAD);
    }
    if let Some(model) = obj.get("model") {
        check_model(Some(model.as_str().ok_or(BAD)?), models)?;
    }
    if part == "history" && v["count"] == true {
        return Ok(Request::History(None));
    }
    let input = v[if part == "history" { "query" } else { "input" }]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(BAD)?;
    if input.len() > MAX_TEXT || matches!(part, "ask" | "history") && input.len() > 512 {
        return Err(TOO_BIG);
    }
    match part {
        "history" if input.trim().chars().count() < 3 => {
            Err(error(400, "Enter at least three search characters."))
        }
        "history" => Ok(Request::History(Some(input.into()))),
        "clean" => Ok(Request::Clean(input.into())),
        "speak" | "ask" => {
            if obj.get("response_format").is_some_and(|f| f != "wav") {
                return Err(error(
                    400,
                    "Unknown response_format. Only wav works, and it is the default.",
                ));
            }
            let speed = obj
                .get("speed")
                .map(|s| {
                    s.as_f64()
                        .filter(|n| (0.5..=2.).contains(n))
                        .map(|n| n as f32)
                        .ok_or(BAD)
                })
                .transpose()?;
            let voice = obj
                .get("voice")
                .map_or(Some("default"), Value::as_str)
                .ok_or(BAD)?;
            Ok(Request::Speech(
                input.into(),
                voice.into(),
                speed,
                part == "ask",
            ))
        }
        _ => Err(BAD),
    }
}
