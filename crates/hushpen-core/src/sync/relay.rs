//! Sync through a relay that cannot read. Devices that never meet each keep one
//! stream of sealed pages on a server they are all paired with. A device reads the
//! streams of the others from its own saved cursor and adds its new pages to its own.
//!
//! The relay sees a token, stream names, revision numbers and page sizes. It never
//! holds the page key, so a page it changes or makes up is refused by every device.

use super::PAGE;
use serde::{Deserialize, Serialize};

/// A stream of single edits may hold this many pages more than twice a fresh copy
/// before its device writes it again from the start.
const SLACK: u64 = 16;

/// Version 1 peers overwrite whole notes and can discard another device's field edits.
/// Require matching versions before exchanging the shared notes and history stream.
pub const VERSION: u32 = 2;

/// The most pages a relay sends for one `Pull`.
pub const PULL_PAGES: usize = 16;

/// One request on a `sync` session. `access` is [`super::GroupKey::access`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Answered with `Streams`.
    List { access: String },
    /// Answered with `Pages` and one binary frame for each span.
    Pull {
        access: String,
        source: String,
        after: u64,
    },
    /// Followed by one binary frame, the page. Answered with `Stored` or `Refused`.
    Push {
        access: String,
        source: String,
        span: Span,
        /// Replace the stream with this page, which starts at revision 0.
        restart: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    /// The first frame of a session, before any request. A server from before sync
    /// closes the connection instead.
    Ready {
        version: u32,
    },
    Streams {
        streams: Vec<Stream>,
    },
    Pages {
        spans: Vec<Span>,
    },
    Stored,
    Refused {
        reason: Refusal,
    },
    Failed {
        detail: String,
    },
}

/// What a relay holds for one device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stream {
    /// The id of the device's database, [`super::Replica::id`].
    pub source: String,
    /// The last revision of its last page.
    pub through: u64,
    pub pages: u64,
    pub bytes: u64,
}

/// The revisions a page covers: after `after`, up to and including `through`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub after: u64,
    pub through: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Refusal {
    /// The page does not continue the stream, which ends at `through`.
    Behind { through: u64 },
    /// The relay has no room left for this page.
    Full,
    /// The token, a name or the page itself is not valid.
    Invalid,
}

/// Whether a relay may store a page on a stream that ends at `head`. Every relay
/// uses this rule, so a stream always covers revision 0 to its end with no hole.
pub fn admit(head: Option<u64>, span: Span, restart: bool) -> Result<(), Refusal> {
    let head = head.unwrap_or(0);
    if span.through <= span.after {
        return Err(Refusal::Invalid);
    }
    if restart {
        return if span.after == 0 {
            Ok(())
        } else {
            Err(Refusal::Invalid)
        };
    }
    if span.after == head {
        Ok(())
    } else {
        Err(Refusal::Behind { through: head })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// This device could not read or save its own notes and history.
    Local(String),
    /// The connection or the relay failed.
    Relay(String),
    /// The server predates this sync protocol.
    Outdated,
    /// The relay has no room left for this device's pages.
    Full,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(detail) | Self::Relay(detail) => f.write_str(detail),
            Self::Outdated => f.write_str("Update Hushpen on the server to resume sync."),
            Self::Full => f.write_str("The server has no room left for sync."),
        }
    }
}

impl std::error::Error for Failure {}

/// The relay, as one device sees it. The device's token is already part of it.
pub trait Relay {
    fn list(&mut self) -> Result<Vec<Stream>, Failure>;
    /// The pages of `source` that end after revision `after`, oldest first. A relay
    /// may send only the first of them; ask again from the new cursor for the rest.
    fn pull(&mut self, source: &str, after: u64) -> Result<Vec<Vec<u8>>, Failure>;
    fn push(
        &mut self,
        source: &str,
        span: Span,
        restart: bool,
        page: &[u8],
    ) -> Result<Pushed, Failure>;
}

/// A borrowed relay is a relay, so one can serve several rounds.
impl<R: Relay + ?Sized> Relay for &mut R {
    fn list(&mut self) -> Result<Vec<Stream>, Failure> {
        (**self).list()
    }

    fn pull(&mut self, source: &str, after: u64) -> Result<Vec<Vec<u8>>, Failure> {
        (**self).pull(source, after)
    }

    fn push(
        &mut self,
        source: &str,
        span: Span,
        restart: bool,
        page: &[u8],
    ) -> Result<Pushed, Failure> {
        (**self).push(source, span, restart, page)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    Stored,
    /// The stream ends at this revision. Export from there and push again.
    Behind(u64),
}

/// This device's own notes and history.
pub trait Local {
    fn id(&mut self) -> Result<String, Failure>;
    /// How many notes and dictations it tracks, the deleted ones too.
    fn rows(&mut self) -> Result<u64, Failure>;
    /// The last revision it applied from `source`, 0 for none.
    fn received(&mut self, source: &str) -> Result<u64, Failure>;
    /// Its next sealed page after its own revision `after`, with the span the page
    /// covers. A page whose span is empty has nothing new.
    fn export(&mut self, after: u64) -> Result<(Span, Vec<u8>), Failure>;
    fn apply(&mut self, page: &[u8]) -> Result<Applied, Failure>;
    /// Optionally merge a whole pull atomically. None leaves every page
    /// untouched so the caller can still recover a valid prefix individually.
    fn apply_batch(&mut self, _pages: &[Vec<u8>]) -> Result<Option<u64>, Failure> {
        Ok(None)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The rows that changed here. 0 when this device already had newer ones.
    Changed(u64),
    /// The page is damaged, sealed with another key, or skips revisions. Nothing
    /// was saved.
    Rejected,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Rows that changed on this device.
    pub received: u64,
    /// Pages this device added to its stream.
    pub sent: u64,
    /// Streams with a page this device refused. The other streams still synced.
    pub rejected: u64,
}

/// One sync: take what the other devices wrote, then give them what this one wrote.
/// Receiving first lets the pages this device sends carry the merged result.
pub fn round(local: &mut impl Local, relay: &mut impl Relay) -> Result<Outcome, Failure> {
    let me = local.id()?;
    let streams = relay.list()?;
    let mut outcome = Outcome::default();
    for stream in streams.iter().filter(|stream| stream.source != me) {
        let mut have = local.received(&stream.source)?;
        while stream.through > have {
            let mut rejected = false;
            let pages = relay.pull(&stream.source, have)?;
            if pages.len() > 1
                && let Some(rows) = local.apply_batch(&pages)?
            {
                outcome.received += rows;
            } else {
                for page in pages {
                    match local.apply(&page)? {
                        Applied::Changed(rows) => outcome.received += rows,
                        Applied::Rejected => {
                            rejected = true;
                            break;
                        }
                    }
                }
            }
            let now = local.received(&stream.source)?;
            if rejected || now <= have {
                outcome.rejected += 1;
                // A stalled stream still has missing changes. Offer a retry.
                break;
            }
            have = now;
        }
    }

    let own = streams.iter().find(|stream| stream.source == me);
    let mut head = own.map_or(0, |stream| stream.through);
    // Every edit adds a page, so a stream outgrows the rows it describes. Writing it
    // again from the start drops the old versions the relay still holds.
    let fresh = local.rows()?.div_ceil(PAGE as u64);
    let mut restart = own.is_some_and(|stream| stream.pages > 2 * fresh + SLACK);
    let mut rewrote = restart;
    if restart {
        head = 0;
    }
    let mut corrected = false;
    loop {
        let (span, page) = local.export(head)?;
        if span.through <= span.after {
            break;
        }
        // A database restored from a backup is behind its own stream and exports
        // from the start again.
        let replace = restart || span.after != head;
        match relay.push(&me, span, replace, &page) {
            Ok(Pushed::Stored) => {
                head = span.through;
                restart = false;
                outcome.sent += 1;
            }
            Ok(Pushed::Behind(through)) if !corrected => {
                corrected = true;
                head = through;
            }
            Ok(Pushed::Behind(_)) => {
                return Err(Failure::Relay(
                    "The server changed this device's sync data during the sync.".into(),
                ));
            }
            // The old versions in this stream may be what fills the relay. One rewrite
            // from the start drops them.
            Err(Failure::Full) if !rewrote && head > 0 => {
                (rewrote, restart, head) = (true, true, 0);
            }
            Err(failure) => return Err(failure),
        }
    }
    Ok(outcome)
}

/// A relay in memory that follows the rules of the server. Only tests use it.
#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub struct Memory {
    streams: std::collections::BTreeMap<String, Vec<(Span, Vec<u8>)>>,
    /// How many pages one `pull` answers with at most.
    pub batch: Option<usize>,
    /// The most pages a stream may hold. A push past it is [`Refusal::Full`].
    pub room: Option<usize>,
}

#[cfg(any(test, feature = "test-support"))]
impl Memory {
    /// The pages of a stream, to count or to damage them.
    pub fn pages(&mut self, source: &str) -> &mut Vec<(Span, Vec<u8>)> {
        self.streams.entry(source.to_owned()).or_default()
    }

    pub fn sources(&self) -> Vec<String> {
        self.streams.keys().cloned().collect()
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Relay for Memory {
    fn list(&mut self) -> Result<Vec<Stream>, Failure> {
        Ok(self
            .streams
            .iter()
            .filter(|(_, pages)| !pages.is_empty())
            .map(|(source, pages)| Stream {
                source: source.clone(),
                through: pages.last().map_or(0, |(span, _)| span.through),
                pages: pages.len() as u64,
                bytes: pages.iter().map(|(_, page)| page.len() as u64).sum(),
            })
            .collect())
    }

    fn pull(&mut self, source: &str, after: u64) -> Result<Vec<Vec<u8>>, Failure> {
        Ok(self
            .streams
            .get(source)
            .into_iter()
            .flatten()
            .filter(|(span, _)| span.through > after)
            .take(self.batch.unwrap_or(usize::MAX))
            .map(|(_, page)| page.clone())
            .collect())
    }

    fn push(
        &mut self,
        source: &str,
        span: Span,
        restart: bool,
        page: &[u8],
    ) -> Result<Pushed, Failure> {
        let pages = self.streams.entry(source.to_owned()).or_default();
        let kept = if restart { 0 } else { pages.len() };
        match admit(pages.last().map(|(span, _)| span.through), span, restart) {
            Ok(()) if self.room.is_some_and(|room| kept >= room) => Err(Failure::Full),
            Ok(()) => {
                if restart {
                    pages.clear();
                }
                pages.push((span, page.to_vec()));
                Ok(Pushed::Stored)
            }
            Err(Refusal::Behind { through }) => Ok(Pushed::Behind(through)),
            Err(Refusal::Full) => Err(Failure::Full),
            Err(Refusal::Invalid) => Err(Failure::Relay("The server refused a sync page.".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Collection, Cursor, Error, GroupKey, Replica, span};
    use super::*;
    use std::collections::BTreeMap;

    /// A device with notes only: the engine's own replica and a map of texts.
    struct Device {
        replica: Replica,
        notes: BTreeMap<String, String>,
        key: [u8; 32],
    }

    impl Device {
        fn new(key: &GroupKey) -> Self {
            Self {
                replica: Replica::new().unwrap(),
                notes: BTreeMap::new(),
                key: key.secret(),
            }
        }

        fn write(&mut self, id: &str, text: &str) {
            self.notes.insert(id.into(), text.into());
            self.replica
                .record(Collection::Note, id.into(), false)
                .unwrap();
        }

        fn delete(&mut self, id: &str) {
            self.notes.remove(id);
            self.replica
                .record(Collection::Note, id.into(), true)
                .unwrap();
        }
    }

    impl Local for Device {
        fn id(&mut self) -> Result<String, Failure> {
            Ok(self.replica.id().to_owned())
        }

        fn rows(&mut self) -> Result<u64, Failure> {
            Ok(self.replica.len() as u64)
        }

        fn received(&mut self, source: &str) -> Result<u64, Failure> {
            Ok(self.replica.cursor(source).map_or(0, |c| c.revision))
        }

        fn export(&mut self, after: u64) -> Result<(Span, Vec<u8>), Failure> {
            let cursor = Cursor {
                source: self.replica.id().to_owned(),
                revision: after,
            };
            let notes = &self.notes;
            let page = self
                .replica
                .export(&self.key, Some(&cursor), |_, id| {
                    Ok::<_, Error>(notes[id].clone())
                })
                .unwrap();
            let (after, through) = span(&self.key, &page).unwrap();
            Ok((
                Span {
                    after,
                    through: through.revision,
                },
                page,
            ))
        }

        fn apply(&mut self, page: &[u8]) -> Result<Applied, Failure> {
            match self.replica.apply::<String>(&self.key, page) {
                Ok(changes) => {
                    let rows = changes.len() as u64;
                    for change in changes {
                        match change.value {
                            Some(text) => self.notes.insert(change.id, text),
                            None => self.notes.remove(&change.id),
                        };
                    }
                    Ok(Applied::Changed(rows))
                }
                Err(_) => Ok(Applied::Rejected),
            }
        }
    }

    fn settle(devices: &mut [&mut Device], relay: &mut Memory) {
        for _ in 0..3 {
            for device in devices.iter_mut() {
                round(&mut **device, relay).unwrap();
            }
        }
        for device in devices.iter_mut() {
            assert_eq!(round(&mut **device, relay).unwrap(), Outcome::default());
        }
    }

    #[test]
    fn devices_that_never_meet_converge_through_the_relay() {
        let key = GroupKey::generate().unwrap();
        let (mut a, mut b, mut c) = (Device::new(&key), Device::new(&key), Device::new(&key));
        let mut relay = Memory::default();
        a.write("1", "from a");
        b.write("2", "from b");
        assert_eq!(
            round(&mut a, &mut relay).unwrap(),
            Outcome {
                sent: 1,
                ..Outcome::default()
            }
        );
        assert_eq!(
            round(&mut b, &mut relay).unwrap(),
            Outcome {
                received: 1,
                sent: 1,
                rejected: 0
            }
        );
        settle(&mut [&mut a, &mut b, &mut c], &mut relay);
        assert_eq!(a.notes, b.notes);
        assert_eq!(a.notes, c.notes);
        assert_eq!(c.notes.len(), 2);

        a.write("1", "edited on a");
        b.write("1", "edited on b");
        c.delete("2");
        settle(&mut [&mut c, &mut b, &mut a], &mut relay);
        assert_eq!(a.notes, b.notes);
        assert_eq!(a.notes, c.notes);
        assert_eq!(a.notes.len(), 1);
        assert!(a.notes["1"].starts_with("edited on"));
    }

    #[test]
    fn a_device_that_joins_after_another_left_still_gets_its_notes() {
        let key = GroupKey::generate().unwrap();
        let (mut a, mut b, mut c) = (Device::new(&key), Device::new(&key), Device::new(&key));
        let mut relay = Memory::default();
        a.write("1", "kept");
        settle(&mut [&mut a, &mut b], &mut relay);
        // The relay dropped the stream of a device that stopped syncing.
        relay.pages(a.replica.id()).clear();
        round(&mut c, &mut relay).unwrap();
        assert_eq!(c.notes["1"], "kept");
        // The first device comes back and writes its stream again from the start.
        assert_eq!(round(&mut a, &mut relay).unwrap().sent, 1);
        settle(&mut [&mut a, &mut b, &mut c], &mut relay);
    }

    #[test]
    fn many_rows_cross_in_pages_and_small_batches() {
        let key = GroupKey::generate().unwrap();
        let (mut a, mut b) = (Device::new(&key), Device::new(&key));
        let mut relay = Memory {
            batch: Some(1),
            ..Memory::default()
        };
        for index in 0..(2 * PAGE + 5) {
            a.write(&index.to_string(), "text");
        }
        assert_eq!(round(&mut a, &mut relay).unwrap().sent, 3);
        assert_eq!(
            round(&mut b, &mut relay).unwrap().received,
            (2 * PAGE + 5) as u64
        );
        assert_eq!(a.notes, b.notes);
    }

    #[test]
    fn a_stream_of_single_edits_is_written_again_from_the_start() {
        let key = GroupKey::generate().unwrap();
        let (mut a, mut b) = (Device::new(&key), Device::new(&key));
        let mut relay = Memory::default();
        let id = a.replica.id().to_owned();
        for edit in 0..=SLACK + 2 {
            a.write("1", &format!("edit {edit}"));
            assert_eq!(round(&mut a, &mut relay).unwrap().sent, 1);
        }
        assert_eq!(relay.pages(&id).len() as u64, SLACK + 3);
        round(&mut b, &mut relay).unwrap();
        a.write("2", "new");
        // One page holds both notes now.
        assert_eq!(round(&mut a, &mut relay).unwrap().sent, 1);
        assert_eq!(relay.pages(&id).len(), 1);
        assert_eq!(relay.pages(&id)[0].0.after, 0);
        assert_eq!(round(&mut b, &mut relay).unwrap().received, 1);
        assert_eq!(a.notes, b.notes);
        let mut late = Device::new(&key);
        round(&mut late, &mut relay).unwrap();
        assert_eq!(late.notes, a.notes);
    }

    #[test]
    fn a_damaged_stream_is_skipped_and_the_others_still_sync() {
        let key = GroupKey::generate().unwrap();
        let (mut a, mut b, mut c) = (Device::new(&key), Device::new(&key), Device::new(&key));
        let mut relay = Memory::default();
        a.write("1", "from a");
        b.write("2", "from b");
        round(&mut a, &mut relay).unwrap();
        // b receives nothing first, so its stream holds its own note only.
        let mut alone = Memory::default();
        round(&mut b, &mut alone).unwrap();
        let page = alone.pages(b.replica.id())[0].clone();
        relay.pages(b.replica.id()).push(page);
        let last = relay.pages(a.replica.id())[0].1.len() - 1;
        relay.pages(a.replica.id())[0].1[last] ^= 1;
        let outcome = round(&mut c, &mut relay).unwrap();
        assert_eq!((outcome.received, outcome.rejected), (1, 1));
        assert_eq!(c.notes.keys().collect::<Vec<_>>(), ["2"]);
        assert_eq!(c.received(a.replica.id()).unwrap(), 0);

        // A device with another key opens none of the three streams.
        let mut stranger = Device::new(&GroupKey::generate().unwrap());
        assert_eq!(round(&mut stranger, &mut relay).unwrap().rejected, 3);
        assert!(stranger.notes.is_empty());
    }

    #[test]
    fn a_database_from_a_backup_replaces_its_stream() {
        let key = GroupKey::generate().unwrap();
        let mut a = Device::new(&key);
        let mut relay = Memory::default();
        a.write("1", "one");
        round(&mut a, &mut relay).unwrap();
        let backup = serde_json::to_vec(&a.replica).unwrap();
        a.write("2", "two");
        a.write("3", "three");
        round(&mut a, &mut relay).unwrap();
        assert_eq!(relay.pages(a.replica.id()).len(), 2);
        a.replica = serde_json::from_slice(&backup).unwrap();
        a.notes.retain(|id, _| id == "1");
        assert_eq!(round(&mut a, &mut relay).unwrap().sent, 1);
        let pages = relay.pages(a.replica.id());
        assert_eq!(pages.len(), 1);
        assert_eq!(
            pages[0].0,
            Span {
                after: 0,
                through: 1
            }
        );
    }

    #[test]
    fn a_full_relay_fails_the_round_after_it_received() {
        let key = GroupKey::generate().unwrap();
        let (mut a, mut b) = (Device::new(&key), Device::new(&key));
        let mut relay = Memory::default();
        a.write("1", "from a");
        round(&mut a, &mut relay).unwrap();
        relay.room = Some(0);
        b.write("2", "from b");
        assert_eq!(round(&mut b, &mut relay), Err(Failure::Full));
        assert_eq!(b.notes["1"], "from a");
        relay.room = None;
        assert_eq!(round(&mut b, &mut relay).unwrap().sent, 1);
    }

    #[test]
    fn a_stream_that_fills_the_relay_is_written_again_as_one_page() {
        let key = GroupKey::generate().unwrap();
        let (mut a, mut b) = (Device::new(&key), Device::new(&key));
        let mut relay = Memory {
            room: Some(3),
            ..Memory::default()
        };
        let id = a.replica.id().to_owned();
        for edit in 0..3 {
            a.write("1", &format!("edit {edit}"));
            round(&mut a, &mut relay).unwrap();
        }
        assert_eq!(relay.pages(&id).len(), 3);
        a.write("1", "edit 3");
        assert_eq!(round(&mut a, &mut relay).unwrap().sent, 1);
        assert_eq!(relay.pages(&id).len(), 1);
        round(&mut b, &mut relay).unwrap();
        assert_eq!(b.notes["1"], "edit 3");

        // More rows than the relay has room for stay a failure, not a loop.
        relay.room = Some(1);
        for index in 0..=PAGE {
            a.write(&format!("many {index}"), "text");
        }
        assert_eq!(round(&mut a, &mut relay), Err(Failure::Full));
    }

    #[test]
    fn a_stream_never_gets_a_hole() {
        let page = |after, through| Span { after, through };
        assert_eq!(admit(None, page(0, 3), false), Ok(()));
        assert_eq!(admit(Some(3), page(3, 4), false), Ok(()));
        assert_eq!(
            admit(Some(3), page(4, 5), false),
            Err(Refusal::Behind { through: 3 })
        );
        assert_eq!(
            admit(Some(3), page(0, 5), false),
            Err(Refusal::Behind { through: 3 })
        );
        assert_eq!(
            admit(None, page(2, 5), false),
            Err(Refusal::Behind { through: 0 })
        );
        assert_eq!(admit(Some(9), page(0, 2), true), Ok(()));
        assert_eq!(admit(Some(9), page(1, 2), true), Err(Refusal::Invalid));
        assert_eq!(admit(Some(3), page(3, 3), false), Err(Refusal::Invalid));
        assert_eq!(admit(Some(3), page(5, 4), true), Err(Refusal::Invalid));
    }

    #[test]
    fn the_wire_names_stay_the_same() {
        let request = Request::Push {
            access: "t".into(),
            source: "s".into(),
            span: Span {
                after: 1,
                through: 2,
            },
            restart: false,
        };
        assert_eq!(
            serde_json::to_string(&request).unwrap(),
            r#"{"type":"push","access":"t","source":"s","span":{"after":1,"through":2},"restart":false}"#
        );
        let reply = Reply::Refused {
            reason: Refusal::Behind { through: 7 },
        };
        let text = r#"{"type":"refused","reason":{"kind":"behind","through":7}}"#;
        assert_eq!(serde_json::to_string(&reply).unwrap(), text);
        assert_eq!(serde_json::from_str::<Reply>(text).unwrap(), reply);
        assert_eq!(
            serde_json::to_string(&Reply::Stored).unwrap(),
            r#"{"type":"stored"}"#
        );
    }
}
