//! The sync relay: paired devices leave sealed pages of their notes and history here
//! for each other. The host never has the page key, so it stores bytes it cannot read.
//!
//! `sync/<group>/<device>/<last revision>.page`, one folder for each device's stream.
//! The group folder is a hash of the token the devices show, so a paired device
//! without the sync key finds nothing. Every limit is in [`Limits`].

use crate::lock;
use crate::session::invalid;
use hushpen_core::protocol::{FrameKind, read_frame, write_frame, write_json};
use hushpen_core::sync::group;
use hushpen_core::sync::relay::{
    PULL_PAGES, Refusal, Reply, Request, Span, Stream, VERSION, admit,
};
use hushpen_remote::RemoteStream;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// How long a session waits for its device's next request, and for all of one page.
const REQUEST_WAIT: Duration = Duration::from_secs(5 * 60);
/// The most bytes one `Pull` answers with, after its first page.
const PULL_BYTES: u64 = 8 << 20;

/// One request at a time changes or reads the folders.
static STORE: Mutex<()> = Mutex::new(());

/// How much the relay keeps. Pages are text, so one device's whole history is a few
/// megabytes; the caps only stop a paired device from filling the server's drive.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// One device's stream.
    pub stream_bytes: u64,
    /// Every stream of every group.
    pub total_bytes: u64,
    /// Streams in all groups.
    pub streams: usize,
    /// A stream no device added to for this long is removed. Its device writes it
    /// again at its next sync, and the other devices already hold its rows.
    pub keep: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            stream_bytes: 256 << 20,
            total_bytes: 2 << 30,
            streams: 256,
            keep: Duration::from_secs(180 * 24 * 60 * 60),
        }
    }
}

/// Answers one request after another until the device closes the connection.
pub(crate) fn serve(stream: RemoteStream, data: &Path) -> io::Result<()> {
    let root = data.join("sync");
    let (mut input, mut output) = stream.split()?;
    let send = |output: &mut hushpen_remote::RemoteWriter, reply: &Reply| {
        let value = serde_json::to_value(reply).map_err(io::Error::other)?;
        write_json(output, &value).map_err(io::Error::other)
    };
    send(&mut output, &Reply::Ready { version: VERSION })?;
    loop {
        input.set_read_deadline(Some(Instant::now() + REQUEST_WAIT));
        let Some(frame) = read_frame(&mut input).map_err(io::Error::other)? else {
            return Ok(());
        };
        if frame.kind != FrameKind::Json {
            return Err(invalid("expected a sync request"));
        }
        let request: Request =
            serde_json::from_slice(&frame.payload).map_err(|_| invalid("invalid sync request"))?;
        let page = if matches!(request, Request::Push { .. }) {
            let frame = read_frame(&mut input)
                .map_err(io::Error::other)?
                .filter(|frame| frame.kind == FrameKind::Binary)
                .ok_or_else(|| invalid("a sync push needs its page"))?;
            Some(frame.payload)
        } else {
            None
        };
        let (reply, pages) = answer(&root, &Limits::default(), request, page.as_deref());
        send(&mut output, &reply)?;
        for page in pages {
            write_frame(&mut output, FrameKind::Binary, &page).map_err(io::Error::other)?;
        }
    }
}

/// The reply, and the pages that follow a `Pages` reply.
pub(crate) fn answer(
    root: &Path,
    limits: &Limits,
    request: Request,
    page: Option<&[u8]>,
) -> (Reply, Vec<Vec<u8>>) {
    let _store = lock(&STORE);
    match try_answer(root, limits, request, page) {
        Ok(answer) => answer,
        Err(problem) => {
            // The device shows the reply, so it names no folder of the server.
            log::warn!("SYNC_RELAY_FAILED {problem}");
            let detail = "The server could not read or save the sync data.".into();
            (Reply::Failed { detail }, vec![])
        }
    }
}

fn refused(reason: Refusal) -> io::Result<(Reply, Vec<Vec<u8>>)> {
    Ok((Reply::Refused { reason }, vec![]))
}

fn try_answer(
    root: &Path,
    limits: &Limits,
    request: Request,
    page: Option<&[u8]>,
) -> io::Result<(Reply, Vec<Vec<u8>>)> {
    match request {
        Request::List { access } => {
            let Some(group) = group(&access) else {
                return refused(Refusal::Invalid);
            };
            prune(root, limits.keep, SystemTime::now());
            let mut streams = Vec::new();
            for source in folders(&root.join(group))? {
                let pages = chain(&source)?;
                if let (Some(name), Some(last)) = (name(&source), pages.last()) {
                    streams.push(Stream {
                        source: name,
                        through: last.through,
                        pages: pages.len() as u64,
                        bytes: pages.iter().map(|page| page.bytes).sum(),
                    });
                }
            }
            Ok((Reply::Streams { streams }, vec![]))
        }
        Request::Pull {
            access,
            source,
            after,
        } => {
            let Some(folder) = stream_folder(root, &access, &source) else {
                return refused(Refusal::Invalid);
            };
            let (mut spans, mut pages, mut bytes, mut start) = (Vec::new(), Vec::new(), 0, 0);
            for page in chain(&folder)? {
                let span = Span {
                    after: start,
                    through: page.through,
                };
                start = page.through;
                if page.through <= after {
                    continue;
                }
                bytes += page.bytes;
                if !spans.is_empty() && (spans.len() == PULL_PAGES || bytes > PULL_BYTES) {
                    break;
                }
                pages.push(fs::read(&page.path)?);
                spans.push(span);
            }
            Ok((Reply::Pages { spans }, pages))
        }
        Request::Push {
            access,
            source,
            span,
            restart,
        } => {
            let (Some(folder), Some(page)) = (stream_folder(root, &access, &source), page) else {
                return refused(Refusal::Invalid);
            };
            if page.is_empty() {
                return refused(Refusal::Invalid);
            }
            let stored = chain(&folder)?;
            if let Err(reason) = admit(stored.last().map(|page| page.through), span, restart) {
                return refused(reason);
            }
            let size = page.len() as u64;
            let held: u64 = stored.iter().map(|page| page.bytes).sum();
            let kept = if restart { 0 } else { held };
            let (total, streams) = usage(root)?;
            if kept + size > limits.stream_bytes
                || total - held + kept + size > limits.total_bytes
                || (stored.is_empty() && streams >= limits.streams)
            {
                return refused(Refusal::Full);
            }
            if restart {
                for page in &stored {
                    fs::remove_file(&page.path)?;
                }
            }
            fs::create_dir_all(&folder)?;
            let path = folder.join(format!("{:020}.page", span.through));
            hushpen_store::atomic::write_private(&path, page, 0o600).map_err(io::Error::other)?;
            Ok((Reply::Stored, vec![]))
        }
    }
}

/// The folder of one device's stream. `None` unless the token is a token and the
/// device id is the 32 hex characters of a database id, so neither can leave `root`.
fn stream_folder(root: &Path, access: &str, source: &str) -> Option<PathBuf> {
    let hex = source.len() == 32
        && source
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    hex.then(|| group(access))
        .flatten()
        .map(|group| root.join(group).join(source))
}

struct Page {
    path: PathBuf,
    through: u64,
    bytes: u64,
    changed: Option<SystemTime>,
}

/// The pages of a stream, oldest first. A missing folder is an empty stream.
fn chain(folder: &Path) -> io::Result<Vec<Page>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(problem) if problem.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(problem) => return Err(problem),
    };
    let mut pages = Vec::new();
    for entry in entries {
        let entry = entry?;
        let file = entry.file_name();
        let Some(through) = file
            .to_str()
            .and_then(|file| file.strip_suffix(".page"))
            .filter(|digits| digits.len() == 20 && digits.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|digits| digits.parse().ok())
        else {
            continue;
        };
        let details = entry.metadata()?;
        pages.push(Page {
            path: entry.path(),
            through,
            bytes: details.len(),
            changed: details.modified().ok(),
        });
    }
    pages.sort_unstable_by_key(|page| page.through);
    Ok(pages)
}

fn folders(parent: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(problem) if problem.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(problem) => return Err(problem),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            found.push(entry.path());
        }
    }
    found.sort_unstable();
    Ok(found)
}

fn name(folder: &Path) -> Option<String> {
    folder.file_name()?.to_str().map(str::to_owned)
}

/// The bytes of every page and the number of streams that hold one.
fn usage(root: &Path) -> io::Result<(u64, usize)> {
    let (mut bytes, mut streams) = (0, 0);
    for group in folders(root)? {
        for source in folders(&group)? {
            let pages = chain(&source)?;
            bytes += pages.iter().map(|page| page.bytes).sum::<u64>();
            streams += usize::from(!pages.is_empty());
        }
    }
    Ok((bytes, streams))
}

/// Removes the streams whose newest page is older than `keep`, and the folders they
/// leave empty. A folder it cannot read or remove stays for the next time.
fn prune(root: &Path, keep: Duration, now: SystemTime) {
    for group in folders(root).unwrap_or_default() {
        let streams = folders(&group).unwrap_or_default();
        let mut left = streams.len();
        for source in streams {
            let Ok(pages) = chain(&source) else {
                continue;
            };
            let newest = pages.iter().filter_map(|page| page.changed).max();
            let old = match newest {
                Some(changed) => now.duration_since(changed).is_ok_and(|age| age > keep),
                // A push that stopped between its folder and its page left it empty.
                None => pages.is_empty(),
            };
            if old && fs::remove_dir_all(&source).is_ok() {
                log::info!("SYNC_STREAM_REMOVED pages={}", pages.len());
                left -= 1;
            }
        }
        if left == 0 {
            let _ = fs::remove_dir(&group);
        }
    }
}

#[cfg(test)]
mod tests;
