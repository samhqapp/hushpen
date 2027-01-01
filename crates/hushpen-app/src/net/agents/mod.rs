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
type Error = (u16, &'static str);
type Answer = Result<Vec<u8>, Error>;
const BAD: Error = (400, "Invalid request. Check the input and model name.");
const UNAVAILABLE: Error = (503, "The selected local model is unavailable.");
const CANCEL: Error = (503, "The request was cancelled.");
const TOO_BIG: Error = (413, "The request is too large.");
const WAIT: Error = (429, BUSY);
type Sender = UnboundedSender<Work>;

use hushpen_store::agent_log;
pub use hushpen_store::agent_log::Recent;
static LOG_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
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
    active: Option<Arc<CancelToken>>,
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
                return Err((403, "Turn Ask off and on again to allow more questions."));
            }
            "ask" => (&mut self.last_ask, 15),
            _ => return Ok(()),
        };
        if last.is_some_and(|t| now.duration_since(t) < Duration::from_secs(delay)) {
            return Err((429, "Wait before trying again."));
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
            job.cancel()
        }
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
    let (status, body) = match answer {
        Ok(b) => (200, b),
        Err((code, msg)) => (
            code,
            json!({"error":{"code":code,"message":msg}})
                .to_string()
                .into_bytes(),
        ),
    };
    let kind = if body.starts_with(b"RIFF") {
        "audio/wav"
    } else {
        "application/json"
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
        return Err((403, "Only local non-browser clients are allowed."));
    }
    if h.header("authorization")
        .and_then(|a| a.strip_prefix("Bearer "))
        != Some(access.key.as_str())
    {
        return Err((401, "A valid Hushpen key is required."));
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
        _ => Err((404, "Unknown Hushpen route.")),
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
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 40
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" _-".contains(&b))
        })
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
            return Err((403, "This part is disabled in Hushpen Agents."));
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
                json!({"object":"list","data":s.enabled.iter().filter(|p|matches!(**p,"transcribe"|"speak"|"clean")).map(|p|json!({"object":"model","id":p,"created":0,"owned_by":"hushpen"})).collect::<Vec<_>>()}),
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
    let request = parse(part, head.header("content-type").unwrap_or(""), &body)?;
    let token = Arc::new(CancelToken::default());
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
        s.active = Some(token.clone());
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
        && s.active.as_ref().is_some_and(|a| Arc::ptr_eq(a, &token))
    {
        s.active = None;
        if part == "ask" && result.is_ok() {
            s.limits.unanswered = 0;
            s.save_ask_pause();
        }
    }
    if token.is_cancelled() {
        return Err(CANCEL);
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
    Ok(value.to_string().into_bytes())
}
fn text_answer(text: String) -> Answer {
    json_answer(json!({"text":text}))
}
struct Work {
    request: Request,
    reply: mpsc::Sender<Answer>,
    token: Arc<CancelToken>,
}
enum Request {
    Audio(Vec<u8>, String, Option<String>),
    Speech(String, String, Option<f32>, bool),
    Clean(String),
    History(Option<String>),
}
fn parse(part: &str, kind: &str, body: &[u8]) -> Result<Request, Error> {
    if part == "transcribe" {
        let u = multipart(kind, body).ok_or(BAD)?;
        if u.file.is_empty()
            || u.fields.get("language").is_some_and(|s| {
                s.len() > 32 || !s.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
            })
            || u.file_name.contains(['/', '\\', ':'])
            || u.fields
                .keys()
                .any(|k| !matches!(k.as_str(), "model" | "language" | "response_format"))
            || u.fields
                .get("model")
                .is_some_and(|m| m != "default" && m != part)
            || u.fields.get("response_format").is_some_and(|f| f != "json")
        {
            return Err(BAD);
        }
        let ext = u.file_name.rsplit_once('.').map_or("wav", |(_, ext)| ext);
        if ext.len() > 8 || !ext.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err(BAD);
        }
        return Ok(Request::Audio(
            u.file,
            ext.into(),
            u.fields.get("language").cloned(),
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
    }) || obj
        .get("model")
        .is_some_and(|m| m != "default" && m != part)
    {
        return Err(BAD);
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
            Err((400, "Enter at least three search characters."))
        }
        "history" => Ok(Request::History(Some(input.into()))),
        "clean" => Ok(Request::Clean(input.into())),
        "speak" | "ask" => {
            if obj.get("response_format").is_some_and(|f| f != "wav") {
                return Err(BAD);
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
