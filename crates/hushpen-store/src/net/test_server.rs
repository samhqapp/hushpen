//! A tiny HTTP/1.1 server on loopback for network tests.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Req {
    pub method: String,
    pub path: String,
    /// First byte of a `Range: bytes=N-` header.
    pub range_from: Option<u64>,
    /// Header names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Req {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

pub type Handler = dyn Fn(&Req, &mut TcpStream) + Send + Sync;

pub struct TestServer {
    pub port: u16,
    pub requests: Arc<Mutex<Vec<Req>>>,
    connections: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl TestServer {
    pub fn start(handler: impl Fn(&Req, &mut TcpStream) + Send + Sync + 'static) -> Self {
        Self::run(handler, false)
    }

    /// Takes the next request on the same connection, as a real file server does. Answer with
    /// `respond_open`.
    pub fn keep_alive(handler: impl Fn(&Req, &mut TcpStream) + Send + Sync + 'static) -> Self {
        Self::run(handler, true)
    }

    fn run(handler: impl Fn(&Req, &mut TcpStream) + Send + Sync + 'static, open: bool) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind a loopback port");
        let port = listener.local_addr().expect("local address").port();
        listener.set_nonblocking(true).expect("non-blocking accept");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(AtomicUsize::new(0));
        let handler: Arc<Handler> = Arc::new(handler);
        let (seen, halt) = (Arc::clone(&requests), Arc::clone(&stop));
        let opened = Arc::clone(&connections);
        std::thread::spawn(move || {
            while !halt.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        opened.fetch_add(1, Ordering::Relaxed);
                        // macOS hands out the accepted socket in the listener's non-blocking mode.
                        let _ = stream.set_nonblocking(false);
                        let (handler, seen) = (Arc::clone(&handler), Arc::clone(&seen));
                        std::thread::spawn(move || serve(stream, &*handler, &seen, open));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        Self {
            port,
            requests,
            connections,
            stop,
        }
    }

    /// Connections opened since the start.
    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::Relaxed)
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub fn seen(&self) -> Vec<Req> {
        self.requests.lock().expect("request log").clone()
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn serve(mut stream: TcpStream, handler: &Handler, seen: &Mutex<Vec<Req>>, open: bool) {
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    while let Some(request) = next_request(&mut reader) {
        seen.lock().expect("request log").push(request.clone());
        handler(&request, &mut stream);
        if !open {
            return;
        }
    }
}

fn next_request(reader: &mut BufReader<TcpStream>) -> Option<Req> {
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return None;
    }
    let method = line.split_whitespace().next().unwrap_or("GET").to_owned();
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let mut range_from = None;
    let mut headers = Vec::new();
    let mut length = 0usize;
    loop {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let (name, value) = (name.trim().to_ascii_lowercase(), value.trim().to_owned());
            if name == "range" {
                range_from = value
                    .strip_prefix("bytes=")
                    .and_then(|range| range.split('-').next())
                    .and_then(|from| from.parse().ok());
            }
            if name == "content-length" {
                length = value.parse().unwrap_or(0);
            }
            headers.push((name, value));
        }
    }
    let mut body = vec![0u8; length];
    if std::io::Read::read_exact(reader, &mut body).is_err() {
        body.clear();
    }
    Some(Req {
        method,
        path,
        range_from,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

/// Writes one complete response and closes the connection.
pub fn respond(stream: &mut TcpStream, status: &str, headers: &[(&str, String)], body: &[u8]) {
    let mut all = vec![("Connection", "close".to_owned())];
    all.extend_from_slice(headers);
    respond_open(stream, status, &all, body);
}

/// Writes one complete response and leaves the connection open for the next request.
pub fn respond_open(stream: &mut TcpStream, status: &str, headers: &[(&str, String)], body: &[u8]) {
    let mut head = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// Serves `body`, honoring a `Range: bytes=N-` request with a `206` answer.
pub fn respond_with_range(stream: &mut TcpStream, request: &Req, body: &[u8]) {
    match request.range_from {
        Some(from) if (from as usize) < body.len() => {
            let total = body.len();
            let range = format!("bytes {from}-{}/{total}", total - 1);
            respond(
                stream,
                "206 Partial Content",
                &[("Content-Range", range)],
                &body[from as usize..],
            );
        }
        Some(_) => respond(stream, "416 Range Not Satisfiable", &[], b""),
        None => respond(stream, "200 OK", &[], body),
    }
}
