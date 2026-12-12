//! The HTTP/1.1 side of device sharing. Only successful, fully read requests can reuse TLS. Every
//! request passes the key, the rate limit, and the size cap before its body is read.

use super::{Config, Refusal, allowed_peer, person, selected_ip};
use crate::{Workers, lock};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The biggest audio upload, as OpenAI's own limit.
pub(crate) const MAX_AUDIO: usize = 25 * 1024 * 1024;
const MAX_JSON: usize = 1024 * 1024;
const MAX_HEAD: u64 = 16 * 1024;
/// Requests each person may send in one minute.
pub(crate) const PER_MINUTE: u32 = 30;
const MAX_CONNECTIONS: usize = 8;
const IDLE: Duration = Duration::from_secs(10);
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_TOKENS: u32 = 2048;

#[derive(Default)]
pub(crate) struct Limits {
    active: AtomicUsize,
    used: Mutex<HashMap<String, (Instant, u32)>>,
    tls: Mutex<HashMap<IpAddr, Arc<rustls::ServerConfig>>>,
}

impl Limits {
    /// A fixed one-minute window per person.
    pub(crate) fn allow(&self, name: &str, now: Instant) -> bool {
        let mut used = lock(&self.used);
        let entry = used.entry(name.to_owned()).or_insert((now, 0));
        if now.duration_since(entry.0) >= Duration::from_secs(60) {
            *entry = (now, 0);
        }
        if entry.1 >= PER_MINUTE {
            return false;
        }
        entry.1 += 1;
        true
    }
}

pub(crate) struct Head {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub(crate) struct Reply {
    pub status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

fn json_reply(status: u16, value: &Value) -> Reply {
    Reply {
        status,
        content_type: "application/json",
        body: value.to_string().into_bytes(),
    }
}

fn error(status: u16, message: &str) -> Reply {
    json_reply(
        status,
        &json!({"error": {"message": message, "type": "hushpen_error", "code": status}}),
    )
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        411 => "Length Required",
        413 => "Content Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Service Unavailable",
    }
}

pub(super) struct Listener {
    stop: Arc<AtomicBool>,
    wake: mio::Waker,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    pub(super) fn finished(&self) -> bool {
        self.thread
            .as_ref()
            .is_none_or(|thread| thread.is_finished())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if self.wake.wake().is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

/// Wait for a connection or a network change. Drop callers outside the listener's network.
pub(super) fn accept(
    address: SocketAddr,
    workers: Arc<Workers>,
    data: PathBuf,
    limits: Arc<Limits>,
) -> io::Result<Listener> {
    let mut listener = mio::net::TcpListener::bind(address)?;
    let mut poll = mio::Poll::new()?;
    poll.registry()
        .register(&mut listener, mio::Token(0), mio::Interest::READABLE)?;
    let wake = mio::Waker::new(poll.registry(), mio::Token(1))?;
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    let thread = std::thread::Builder::new().spawn(move || {
        let mut events = mio::Events::with_capacity(2);
        while !stop.load(Ordering::Acquire) {
            let (socket, peer) = match listener.accept() {
                Ok(accepted) => accepted,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if let Err(e) = poll.poll(&mut events, None)
                        && e.kind() != io::ErrorKind::Interrupted
                    {
                        break;
                    }
                    continue;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if !allowed_peer(address.ip(), peer.ip()) {
                log::warn!("SHARE_REFUSED caller outside sharing network");
                continue;
            }
            if limits.active.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                limits.active.fetch_sub(1, Ordering::AcqRel);
                continue;
            }
            let (workers, data, limits) = (Arc::clone(&workers), data.clone(), Arc::clone(&limits));
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let _ = serve(socket.into(), &workers, &data, &limits, &stop);
                limits.active.fetch_sub(1, Ordering::AcqRel);
            });
        }
    })?;
    Ok(Listener {
        stop: stopped,
        wake,
        thread: Some(thread),
    })
}

pub(super) fn serve(
    socket: TcpStream,
    workers: &Arc<Workers>,
    data: &Path,
    limits: &Limits,
    stop: &AtomicBool,
) -> io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(IO_TIMEOUT))?;
    socket.set_write_timeout(Some(IO_TIMEOUT))?;
    let ip = socket.local_addr()?.ip();
    let mut first = [0];
    if ip.is_loopback()
        && socket.peer_addr()?.ip().is_loopback()
        && socket.peek(&mut first)? == 1
        && first[0].is_ascii_uppercase()
    {
        session(&socket, &socket, workers, data, limits, stop)?;
    } else {
        let config = {
            let mut cached = lock(&limits.tls);
            if !cached.contains_key(&ip) && cached.len() >= MAX_CONNECTIONS {
                cached.clear();
            }
            if let std::collections::hash_map::Entry::Vacant(entry) = cached.entry(ip) {
                entry.insert(super::tls::server(data, ip)?);
            }
            Arc::clone(&cached[&ip])
        };
        let conn = rustls::ServerConnection::new(config).map_err(io::Error::other)?;
        let mut tls = rustls::StreamOwned::new(conn, &socket);
        session(&mut tls, &socket, workers, data, limits, stop)?;
        tls.conn.send_close_notify();
        tls.flush()?;
    }
    socket.shutdown(Shutdown::Write)?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    let _ = io::copy(&mut (&socket).take(2 * 1024 * 1024), &mut io::sink());
    Ok(())
}

fn session(
    stream: impl Read + Write,
    socket: &TcpStream,
    workers: &Arc<Workers>,
    data: &Path,
    limits: &Limits,
    stop: &AtomicBool,
) -> io::Result<()> {
    let ip = socket.local_addr()?.ip();
    let mut reader = BufReader::new(stream);
    for request in 1..=PER_MINUTE {
        if stop.load(Ordering::Acquire) || reader.fill_buf()?.is_empty() {
            break;
        }
        socket.set_read_timeout(Some(IO_TIMEOUT))?;
        let started = Instant::now();
        let Ok((head, persistent)) = read_head(&mut reader) else {
            write_reply(reader.get_mut(), &error(400, "Bad request."), false)?;
            break;
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        let mut config = super::load(data);
        config.on &= ip.is_loopback() || selected_ip(config.networks, ip);
        let (who, reply) = respond(&head, &mut reader, &config, limits, workers, data);
        let keep = persistent && reply.status == 200 && request < PER_MINUTE;
        let route = match (head.method.as_str(), head.path.trim_end_matches('/')) {
            ("GET", "/v1/models") => "GET /v1/models",
            ("POST", "/v1/audio/transcriptions") => "POST /v1/audio/transcriptions",
            ("POST", "/v1/chat/completions") => "POST /v1/chat/completions",
            _ => "-",
        };
        log::info!(
            "SHARE_REQUEST {who} {route} {} {} ms",
            reply.status,
            started.elapsed().as_millis()
        );
        write_reply(reader.get_mut(), &reply, keep)?;
        if !keep {
            break;
        }
        socket.set_read_timeout(Some(IDLE))?;
    }
    Ok(())
}

fn write_reply(writer: &mut impl Write, reply: &Reply, keep: bool) -> io::Result<()> {
    let connection = if keep { "keep-alive" } else { "close" };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: {connection}\r\n",
        reply.status,
        reason(reply.status),
        reply.content_type,
        reply.body.len()
    );
    if reply.status == 401 {
        head.push_str("WWW-Authenticate: Bearer\r\n");
    }
    head.push_str("\r\n");
    writer.write_all(head.as_bytes())?;
    writer.write_all(&reply.body)?;
    writer.flush()
}

fn read_head(reader: &mut impl BufRead) -> io::Result<(Head, bool)> {
    let mut limited = reader.take(MAX_HEAD);
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        if limited.read_line(&mut line)? == 0 || !line.ends_with('\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let line = line.trim_end().to_owned();
        if line.is_empty() {
            break;
        }
        lines.push(line);
    }
    let mut first = lines.first().ok_or(io::ErrorKind::InvalidData)?.split(' ');
    let method = first.next().unwrap_or_default().to_owned();
    let path = first.next().ok_or(io::ErrorKind::InvalidData)?;
    let path = path.split('?').next().unwrap_or_default().to_owned();
    let mut keep = match first.next() {
        Some("HTTP/1.1") => true,
        Some("HTTP/1.0") => false,
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    if first.next().is_some() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut head = Head {
        method,
        path,
        headers: Vec::new(),
    };
    for line in &lines[1..] {
        let (key, value) = line.split_once(':').ok_or(io::ErrorKind::InvalidData)?;
        let key = key.to_ascii_lowercase();
        if key.is_empty()
            || key.bytes().any(|b| b <= b' ')
            || matches!(key.as_str(), "content-length" | "authorization")
                && head.header(&key).is_some()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if key == "connection"
            && value
                .split(',')
                .any(|v| v.trim().eq_ignore_ascii_case("close"))
        {
            keep = false;
        }
        head.headers.push((key, value.trim().to_owned()));
    }
    Ok((head, keep))
}

#[cfg(test)]
#[test]
fn reuse_requires_unambiguous_http11_framing() {
    let parse = |headers: &str| {
        let request = format!("GET /v1/models HTTP/1.1\r\n{headers}\r\n");
        read_head(&mut request.as_bytes()).map(|(_, keep)| keep)
    };
    assert!(parse("Host: localhost\r\n").unwrap());
    assert!(!parse("Connection: keep-alive, Close\r\n").unwrap());
    assert!(parse("Content-Length: 0\r\ncontent-length: 1\r\n").is_err());
    assert!(parse("Authorization: first\r\nauthorization: second\r\n").is_err());
    assert!(parse(" Content-Length: 10\r\n").is_err());
}

/// The key, the rate limit, and the size cap, in that order, then the route. Returns the
/// person's name (or `-`) for the log line.
pub(crate) fn respond(
    head: &Head,
    body: &mut BufReader<impl Read + Write>,
    config: &Config,
    limits: &Limits,
    workers: &Arc<Workers>,
    data: &Path,
) -> (String, Reply) {
    if !config.on {
        return ("-".into(), error(503, "Sharing is off on this server."));
    }
    let Some(name) = person(config, head.header("authorization")) else {
        return ("-".into(), error(401, "Missing or wrong API key."));
    };
    let who = name.to_owned();
    if !limits.allow(name, Instant::now()) {
        return (who, error(429, "Too many requests. Wait a minute."));
    }
    let route = (head.method.as_str(), head.path.trim_end_matches('/'));
    if head.header("transfer-encoding").is_some() {
        return (who, error(411, "Send a Content-Length."));
    }
    if route == ("GET", "/v1/models") {
        if head
            .header("content-length")
            .is_some_and(|value| value != "0")
        {
            return (who, error(400, "Send GET without a body."));
        }
        let data = super::model_ids(data)
            .into_iter()
            .map(|id| json!({"id": id, "object": "model", "owned_by": "hushpen"}))
            .collect::<Vec<_>>();
        return (
            who,
            json_reply(200, &json!({"object": "list", "data": data})),
        );
    }
    let cap = match route {
        ("POST", "/v1/audio/transcriptions") => MAX_AUDIO,
        ("POST", "/v1/chat/completions") => MAX_JSON,
        _ => return (who, error(404, "Unknown address.")),
    };
    let Some(length) = head
        .header("content-length")
        .filter(|v| v.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|value| value.parse::<usize>().ok())
    else {
        return (who, error(411, "Send a Content-Length."));
    };
    if length > cap {
        return (who, error(413, "The request is too big."));
    }
    if head
        .header("expect")
        .is_some_and(|value| value.eq_ignore_ascii_case("100-continue"))
        && body
            .get_mut()
            .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
            .and_then(|()| body.get_mut().flush())
            .is_err()
    {
        return (who, error(400, "The connection closed."));
    }
    let mut bytes = vec![0; length];
    if body.read_exact(&mut bytes).is_err() {
        return (who, error(400, "The body ended early."));
    }
    let reply = if route.1 == "/v1/audio/transcriptions" {
        transcription(head, &bytes, workers, data)
    } else {
        chat(&bytes, workers, data)
    };
    (who, reply)
}

fn refused((status, message): Refusal) -> Reply {
    error(status, &message)
}

fn transcription(head: &Head, body: &[u8], workers: &Arc<Workers>, data: &Path) -> Reply {
    let Some(upload) = head
        .header("content-type")
        .and_then(|kind| multipart(kind, body))
    else {
        return error(400, "Send multipart/form-data with a file part.");
    };
    let field = |name: &str| {
        upload
            .fields
            .get(name)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let extension: String = upload
        .file_name
        .rsplit_once('.')
        .map(|(_, extension)| extension)
        .unwrap_or("wav")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(5)
        .collect();
    let text = super::speech(
        workers,
        data,
        &upload.file,
        if extension.is_empty() {
            "wav"
        } else {
            &extension
        },
        field("language"),
        field("prompt"),
    );
    match text {
        Ok(text) if field("response_format").as_deref() == Some("text") => Reply {
            status: 200,
            content_type: "text/plain; charset=utf-8",
            body: text.into_bytes(),
        },
        Ok(text) => json_reply(200, &json!({"text": text})),
        Err(refusal) => refused(refusal),
    }
}

/// A message's text: a string, or the text parts of a list.
fn content(message: &Value) -> String {
    match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn chat(body: &[u8], workers: &Arc<Workers>, data: &Path) -> Reply {
    let Ok(request) = serde_json::from_slice::<Value>(body) else {
        return error(400, "The body is not JSON.");
    };
    if request["stream"].as_bool() == Some(true) {
        return error(400, "Streaming is not supported. Send stream: false.");
    }
    let Some(messages) = request["messages"].as_array() else {
        return error(400, "Send a messages list.");
    };
    let system = messages
        .iter()
        .filter(|message| message["role"] == "system")
        .map(content)
        .collect::<Vec<_>>()
        .join("\n");
    // shortcut: only the last user message is sent, no earlier turns; add history if a caller needs it.
    let Some(user) = messages
        .iter()
        .rev()
        .find(|message| message["role"] == "user")
        .map(content)
    else {
        return error(400, "Send at least one user message.");
    };
    let max_tokens = request["max_tokens"]
        .as_u64()
        .or_else(|| request["max_completion_tokens"].as_u64())
        .map_or(512, |tokens| tokens.clamp(1, u64::from(MAX_TOKENS)) as u32);
    let model = request["model"].as_str().unwrap_or("hushpen").to_owned();
    match super::chat(workers, data, system, user, max_tokens) {
        Ok(text) => {
            let created = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_secs());
            json_reply(
                200,
                &json!({
                    "id": format!("chatcmpl-hushpen-{created}"),
                    "object": "chat.completion",
                    "created": created,
                    "model": model,
                    "choices": [{
                        "index": 0,
                        "message": {"role": "assistant", "content": text},
                        "finish_reason": "stop",
                    }],
                }),
            )
        }
        Err(refusal) => refused(refusal),
    }
}

pub(crate) struct Upload {
    pub file: Vec<u8>,
    pub file_name: String,
    pub fields: HashMap<String, String>,
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| at + from)
}

/// The `file` part and the text fields of a multipart/form-data body.
pub(crate) fn multipart(content_type: &str, body: &[u8]) -> Option<Upload> {
    if !content_type
        .to_ascii_lowercase()
        .starts_with("multipart/form-data")
    {
        return None;
    }
    let boundary = content_type
        .split(';')
        .find_map(|part| part.trim().strip_prefix("boundary="))?
        .trim_matches('"');
    if boundary.is_empty() {
        return None;
    }
    let delimiter = format!("--{boundary}");
    let mut upload = Upload {
        file: Vec::new(),
        file_name: String::new(),
        fields: HashMap::new(),
    };
    let mut found_file = false;
    let mut at = find(body, delimiter.as_bytes(), 0)? + delimiter.len();
    loop {
        if body.get(at..at + 2) == Some(b"--") {
            break;
        }
        let start = at + 2;
        let end = find(body, format!("\r\n{delimiter}").as_bytes(), start)?;
        let part = body.get(start..end)?;
        let split = find(part, b"\r\n\r\n", 0)?;
        let headers = String::from_utf8_lossy(&part[..split]);
        let content = &part[split + 4..];
        let disposition = headers
            .lines()
            .find(|line| {
                line.to_ascii_lowercase()
                    .starts_with("content-disposition:")
            })?
            .to_owned();
        let value = |key: &str| {
            disposition.split(';').find_map(|item| {
                item.trim()
                    .strip_prefix(key)
                    .map(|value| value.trim_matches('"').to_owned())
            })
        };
        let name = value("name=")?;
        if name == "file" {
            upload.file = content.to_vec();
            upload.file_name = value("filename=").unwrap_or_default();
            found_file = true;
        } else {
            upload
                .fields
                .insert(name, String::from_utf8_lossy(content).into_owned());
        }
        at = end + 2 + delimiter.len();
    }
    found_file.then_some(upload)
}
