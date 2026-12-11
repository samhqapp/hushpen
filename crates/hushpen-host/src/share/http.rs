//! The small HTTP/1.1 side of device sharing: one request per connection, then close. Every
//! request passes the key, the rate limit, and the size cap before its body is read.

use super::{Config, Refusal, allowed_peer, person};
use crate::{Workers, lock};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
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
const MAX_TOKENS: u32 = 2048;

#[derive(Default)]
pub(crate) struct Limits {
    active: AtomicUsize,
    used: Mutex<HashMap<String, (Instant, u32)>>,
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

/// Accepts until `stop` is set. Public callers are dropped before a byte is read.
pub(crate) fn accept(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    workers: Arc<Workers>,
    data: PathBuf,
    limits: Arc<Limits>,
) {
    std::thread::spawn(move || {
        if listener.set_nonblocking(true).is_err() {
            return;
        }
        while !stop.load(Ordering::Acquire) {
            let (socket, peer) = match listener.accept() {
                Ok(accepted) => accepted,
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
            };
            if !allowed_peer(peer.ip()) {
                log::warn!("SHARE_REFUSED public caller");
                continue;
            }
            if limits.active.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                limits.active.fetch_sub(1, Ordering::AcqRel);
                continue;
            }
            let (workers, data, limits) = (Arc::clone(&workers), data.clone(), Arc::clone(&limits));
            std::thread::spawn(move || {
                serve(socket, &workers, &data, &limits);
                limits.active.fetch_sub(1, Ordering::AcqRel);
            });
        }
    });
}

fn serve(socket: TcpStream, workers: &Arc<Workers>, data: &Path, limits: &Limits) {
    let started = Instant::now();
    // macOS hands an accepted socket the listener's non-blocking mode.
    if socket.set_nonblocking(false).is_err()
        || socket
            .set_read_timeout(Some(Duration::from_secs(30)))
            .is_err()
        || socket
            .set_write_timeout(Some(Duration::from_secs(30)))
            .is_err()
    {
        return;
    }
    let Ok(mut writer) = socket.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(socket);
    let (who, line, reply) = match read_head(&mut reader) {
        Ok(head) => {
            let config = super::load(data);
            let line = format!("{} {}", head.method, head.path);
            let mut go_on = || writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
            let (who, reply) = respond(
                &head,
                &mut reader,
                &config,
                limits,
                workers,
                data,
                &mut go_on,
            );
            (who, line, reply)
        }
        Err(_) => ("-".to_owned(), "-".to_owned(), error(400, "Bad request.")),
    };
    log::info!(
        "SHARE_REQUEST {who} {line} {} {} ms",
        reply.status,
        started.elapsed().as_millis()
    );
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status,
        reason(reply.status),
        reply.content_type,
        reply.body.len()
    );
    if reply.status == 401 {
        head.push_str("WWW-Authenticate: Bearer\r\n");
    }
    head.push_str("\r\n");
    if writer.write_all(head.as_bytes()).is_err() || writer.write_all(&reply.body).is_err() {
        return;
    }
    // Read what the caller still sends, so the close does not reset the reply away.
    let _ = writer.shutdown(Shutdown::Write);
    let _ = reader
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(2)));
    let _ = io::copy(&mut reader.take(2 * 1024 * 1024), &mut io::sink());
}

fn read_head(reader: &mut impl BufRead) -> io::Result<Head> {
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
    let headers = lines[1..]
        .iter()
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
        .collect();
    Ok(Head {
        method,
        path,
        headers,
    })
}

/// The key, the rate limit, and the size cap, in that order, then the route. Returns the
/// person's name (or `-`) for the log line.
pub(crate) fn respond(
    head: &Head,
    body: &mut dyn Read,
    config: &Config,
    limits: &Limits,
    workers: &Arc<Workers>,
    data: &Path,
    go_on: &mut dyn FnMut() -> io::Result<()>,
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
    if route == ("GET", "/v1/models") {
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
    if head
        .header("transfer-encoding")
        .is_some_and(|value| !value.eq_ignore_ascii_case("identity"))
    {
        return (who, error(411, "Send a Content-Length."));
    }
    let Some(length) = head
        .header("content-length")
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
        && go_on().is_err()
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
