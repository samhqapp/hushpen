//! Shared bounded HTTP framing and multipart decoding for speech endpoints.
use std::collections::HashMap;
use std::io::{self, BufRead, Read};
const MAX_HEAD: u64 = 16 * 1024;
pub struct Head {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub fn read_head(reader: &mut impl BufRead) -> io::Result<(Head, bool)> {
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
            || matches!(
                key.as_str(),
                "content-length" | "authorization" | "host" | "content-type"
            ) && head.header(&key).is_some()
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

pub struct Upload {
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
pub fn multipart(content_type: &str, body: &[u8]) -> Option<Upload> {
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
    if boundary.is_empty() || boundary.len() > 70 {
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
            if found_file {
                return None;
            }
            upload.file = content.to_vec();
            upload.file_name = value("filename=").unwrap_or_default();
            found_file = true;
        } else {
            if upload.fields.len() >= 64
                || content.len() > 65536
                || upload.fields.contains_key(&name)
            {
                return None;
            }
            upload
                .fields
                .insert(name, String::from_utf8_lossy(content).into_owned());
        }
        at = end + 2 + delimiter.len();
    }
    found_file.then_some(upload)
}
