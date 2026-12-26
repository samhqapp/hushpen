//! Local-first, whole-record sync. Each installation owns one durable replica per
//! sync group. Supply a dedicated random 32-byte group key over a trusted channel.
//! Only the version and random nonce are public. Group members trust each other.
//!
//! Record local writes before merging. Commit the returned winners and the updated
//! replica atomically. Send the receiver's cursor back to the source for the next
//! page. A missing cursor requests all current winners, including tombstones.
//!
//! [`key`] is the code people carry between devices. [`relay`] moves the pages
//! through a server that cannot read them.

mod key;
pub mod relay;

pub use key::{GroupKey, group};

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};

const HEADER: &[u8] = b"Hushpen/notes-history/1";
const NONCE: usize = 24;
const PAGE: usize = 128;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Randomness,
    Authentication,
    Invalid,
    Gap,
    Exhausted,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Randomness => "Could not generate secure random bytes.",
            Self::Authentication => "Could not authenticate the sync data.",
            Self::Invalid => "Invalid sync data.",
            Self::Gap => "Missing sync changes. Request changes from the last saved cursor.",
            Self::Exhausted => "Sync clock exhausted.",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Collection {
    Note,
    Dictation,
}

/// Ties at the same Lamport time favor removal, then the larger origin id.
/// A subsequent local undo gets a higher time and can restore the item.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Stamp {
    time: u64,
    deleted: bool,
    origin: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Winner {
    stamp: Stamp,
    // Local delivery order, independent of the originating peer's time.
    revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub source: String,
    pub revision: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Change<T> {
    pub collection: Collection,
    pub id: String,
    /// None is a deletion, retained indefinitely even when the row is gone.
    pub value: Option<T>,
    stamp: Stamp,
}

#[derive(Serialize, Deserialize)]
struct Delta<T> {
    after: u64,
    through: Cursor,
    changes: Vec<Change<T>>,
}

/// Local metadata only. No text, old values, ciphertext, or keys are retained.
#[derive(Clone, Serialize, Deserialize)]
pub struct Replica {
    id: String,
    clock: u64,
    received: BTreeMap<String, u64>,
    winners: BTreeMap<Collection, BTreeMap<String, Winner>>,
}

impl Replica {
    pub fn new() -> Result<Self, Error> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| Error::Randomness)?;
        let id = u128::from_le_bytes(bytes);
        Ok(Self {
            id: format!("{id:032x}"),
            clock: 0,
            received: BTreeMap::new(),
            winners: BTreeMap::new(),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The rows it tracks in every collection, the deleted ones too.
    pub fn len(&self) -> usize {
        self.winners.values().map(BTreeMap::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn cursor(&self, source: &str) -> Option<Cursor> {
        self.received.get(source).map(|&revision| Cursor {
            source: source.to_owned(),
            revision,
        })
    }

    pub fn record(
        &mut self,
        collection: Collection,
        id: String,
        deleted: bool,
    ) -> Result<(), Error> {
        if id.is_empty() {
            return Err(Error::Invalid);
        }
        let time = self.clock.checked_add(1).ok_or(Error::Exhausted)?;
        self.install(
            collection,
            id,
            Stamp {
                time,
                deleted,
                origin: self.id.clone(),
            },
        );
        Ok(())
    }

    fn install(&mut self, collection: Collection, id: String, stamp: Stamp) {
        self.clock += 1;
        self.winners.entry(collection).or_default().insert(
            id,
            Winner {
                stamp,
                revision: self.clock,
            },
        );
    }

    /// Coalesce superseded revisions. A late arrival still gets a fresh revision
    /// here, so a third peer can discover it even with a newer Lamport clock.
    /// Foreign and future cursors restart from the current snapshot.
    pub fn export<T: Serialize, E: From<Error>>(
        &self,
        key: &[u8; 32],
        cursor: Option<&Cursor>,
        mut read: impl FnMut(Collection, &str) -> Result<T, E>,
    ) -> Result<Vec<u8>, E> {
        let after = cursor
            .filter(|c| c.source == self.id && c.revision <= self.clock)
            .map_or(0, |c| c.revision);
        let mut pending = Vec::new();
        for (&collection, rows) in &self.winners {
            for (id, winner) in rows {
                if winner.revision > after {
                    pending.push((winner.revision, collection, id, &winner.stamp));
                }
            }
        }
        pending.sort_unstable_by_key(|entry| entry.0);
        let mut changes = Vec::new();
        let mut revision = after;
        for (seq, collection, id, stamp) in pending.into_iter().take(PAGE) {
            let value = if stamp.deleted {
                None
            } else {
                Some(read(collection, id)?)
            };
            changes.push(Change {
                collection,
                id: id.clone(),
                stamp: stamp.clone(),
                value,
            });
            revision = seq;
        }
        let through = Cursor {
            source: self.id.clone(),
            revision,
        };
        let data = serde_json::to_vec(&Delta {
            after,
            through,
            changes,
        })
        .map_err(|_| Error::Invalid)?;
        Ok(seal(key, &data)?)
    }

    /// Reject gaps before advancing the watermark. Repeated and overlapping pages
    /// never rewind it. An empty result can mean all changes lost local conflicts,
    /// so keep pulling until the cursor stops moving.
    pub fn apply<T: DeserializeOwned>(
        &mut self,
        key: &[u8; 32],
        envelope: &[u8],
    ) -> Result<Vec<Change<T>>, Error> {
        self.merge(decode(key, envelope)?)
    }

    /// Authenticate and order a delivery before merging it. Write only the final
    /// winner per row, so an intermediate delete cannot discard local audio.
    /// A gap or invalid page leaves the whole batch pending for retry.
    pub fn reconcile<T: DeserializeOwned>(
        &mut self,
        key: &[u8; 32],
        pages: &[Vec<u8>],
    ) -> Result<Vec<Change<T>>, Error> {
        let mut deltas = pages
            .iter()
            .map(|page| decode::<T>(key, page))
            .collect::<Result<Vec<_>, _>>()?;
        deltas.sort_unstable_by_key(|delta| (delta.after, delta.through.revision));
        let mut staged = self.clone();
        let mut winners = BTreeMap::new();
        for delta in deltas {
            for change in staged.merge(delta)? {
                winners.insert((change.collection, change.id.clone()), change);
            }
        }
        *self = staged;
        Ok(winners.into_values().collect())
    }

    fn merge<T>(&mut self, delta: Delta<T>) -> Result<Vec<Change<T>>, Error> {
        let Delta::<T> {
            after,
            through,
            changes,
        } = delta;
        let previous = self.received.get(&through.source).copied().unwrap_or(0);
        if after > previous {
            return Err(Error::Gap);
        }
        if through.source == self.id
            || through.source.is_empty()
            || through.revision < after
            || changes.len() > PAGE
            || changes.is_empty() != (after == through.revision)
        {
            return Err(Error::Invalid);
        }
        let mut seen = BTreeSet::new();
        let mut clock = self.clock;
        for change in &changes {
            if change.id.is_empty()
                || !seen.insert((change.collection, &change.id))
                || change.stamp.deleted != change.value.is_none()
                || change.stamp.time == 0
                || change.stamp.time > through.revision
                || change.stamp.origin.is_empty()
            {
                return Err(Error::Invalid);
            }
            clock = clock.max(change.stamp.time);
        }
        let accepted: Vec<_> = changes
            .into_iter()
            .filter(|change| {
                self.winners
                    .get(&change.collection)
                    .and_then(|rows| rows.get(&change.id))
                    .is_none_or(|winner| change.stamp > winner.stamp)
            })
            .collect();
        clock
            .checked_add(accepted.len() as u64)
            .ok_or(Error::Exhausted)?;
        self.clock = clock;
        for change in &accepted {
            self.install(change.collection, change.id.clone(), change.stamp.clone());
        }
        self.received
            .insert(through.source, previous.max(through.revision));
        Ok(accepted)
    }
}

fn decode<T: DeserializeOwned>(key: &[u8; 32], envelope: &[u8]) -> Result<Delta<T>, Error> {
    serde_json::from_slice(&open(key, envelope)?).map_err(|_| Error::Invalid)
}

/// The revision a page starts after and the cursor it ends at. A device reads this
/// from a page it exported, to tell a relay which revisions the sealed page covers.
pub fn span(key: &[u8; 32], envelope: &[u8]) -> Result<(u64, Cursor), Error> {
    #[derive(Deserialize)]
    struct Span {
        after: u64,
        through: Cursor,
    }
    let Span { after, through } =
        serde_json::from_slice(&open(key, envelope)?).map_err(|_| Error::Invalid)?;
    Ok((after, through))
}

fn seal(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, Error> {
    let mut nonce = [0; NONCE];
    getrandom::fill(&mut nonce).map_err(|_| Error::Randomness)?;
    let ciphertext = XChaCha20Poly1305::new(key.into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: data,
                aad: HEADER,
            },
        )
        .map_err(|_| Error::Invalid)?;
    Ok([HEADER, &nonce, &ciphertext].concat())
}

fn open(key: &[u8; 32], envelope: &[u8]) -> Result<Vec<u8>, Error> {
    let (nonce, msg) = envelope
        .strip_prefix(HEADER)
        .and_then(|body| body.split_at_checked(NONCE))
        .ok_or(Error::Authentication)?;
    XChaCha20Poly1305::new(key.into())
        .decrypt(XNonce::from_slice(nonce), Payload { msg, aad: HEADER })
        .map_err(|_| Error::Authentication)
}

#[cfg(test)]
mod tests {
    use super::{Collection::*, *};

    const KEY: &[u8; 32] = &[7; 32];

    fn export(source: &Replica, cursor: Option<&Cursor>, value: &str) -> Vec<u8> {
        source
            .export(KEY, cursor, |_, _| Ok::<_, Error>(value))
            .unwrap()
    }

    #[test]
    fn batch_conflicts_converge_in_either_order_across_collections() {
        let mut editor = Replica::new().unwrap();
        let mut remover = Replica::new().unwrap();
        for collection in [Note, Dictation] {
            editor.record(collection, "same".into(), false).unwrap();
            remover.record(collection, "same".into(), true).unwrap();
        }
        let mut pages = [
            export(&editor, None, "late edit"),
            export(&remover, None, ""),
        ];
        for _ in 0..2 {
            pages.reverse();
            let mut receiver = Replica::new().unwrap();
            let winners = receiver.reconcile::<String>(KEY, &pages).unwrap();
            assert_eq!(winners.len(), 2);
            assert!(winners.iter().all(|change| change.value.is_none()));
            assert_eq!(receiver.cursor(editor.id()).unwrap().revision, 2);
            assert_eq!(receiver.cursor(remover.id()).unwrap().revision, 2);
            let before = serde_json::to_vec(&receiver).unwrap();
            assert!(
                receiver
                    .reconcile::<String>(KEY, &pages)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(before, serde_json::to_vec(&receiver).unwrap());
        }
    }

    #[test]
    fn a_gap_after_a_valid_page_rolls_back_the_batch() {
        let mut source = Replica::new().unwrap();
        let mut target = Replica::new().unwrap();
        let mut pages = Vec::new();
        let mut cursor = None;
        for deleted in [false, true, false] {
            source.record(Note, "id".into(), deleted).unwrap();
            let page = export(&source, cursor.as_ref(), "value");
            cursor = Some(span(KEY, &page).unwrap().1);
            pages.push(page);
        }
        let before = serde_json::to_vec(&target).unwrap();
        let missing = pages.remove(1);
        assert!(matches!(
            target.reconcile::<String>(KEY, &pages),
            Err(Error::Gap)
        ));
        assert_eq!(before, serde_json::to_vec(&target).unwrap());
        pages.push(missing);
        let winners = target.reconcile::<String>(KEY, &pages).unwrap();
        assert_eq!(winners.len(), 1);
        assert_eq!(winners[0].value.as_deref(), Some("value"));
        assert_eq!(target.cursor(source.id()), cursor);
    }

    #[test]
    fn every_envelope_byte_is_authenticated_before_changes_or_cursor_updates() {
        let mut source = Replica::new().unwrap();
        source.record(Note, "private id".into(), false).unwrap();
        let mut target = Replica::new().unwrap();
        let before = serde_json::to_vec(&target).unwrap();
        let mut bytes = export(&source, None, "private note");
        assert_ne!(bytes, export(&source, None, "private note"));
        assert!(!bytes.windows(7).any(|w| w == b"private"));
        for i in 0..bytes.len() {
            bytes[i] ^= 1;
            assert!(matches!(
                target.apply::<String>(KEY, &bytes),
                Err(Error::Authentication)
            ));
            bytes[i] ^= 1;
        }
        assert!(target.apply::<String>(&[8; 32], &bytes).is_err());
        assert!(target.apply::<String>(KEY, &bytes[..10]).is_err());
        assert_eq!(before, serde_json::to_vec(&target).unwrap());
        assert_eq!(target.apply::<String>(KEY, &bytes).unwrap().len(), 1);
    }

    #[test]
    fn equal_time_delete_wins_and_a_later_undo_propagates() {
        let mut a = Replica::new().unwrap();
        let mut b = Replica::new().unwrap();
        a.record(Note, "1".into(), false).unwrap();
        b.record(Note, "1".into(), true).unwrap();
        let stale = export(&a, None, "edit");
        assert!(b.apply::<String>(KEY, &stale).unwrap().is_empty());
        let tombstone = export(&b, None, "");
        assert!(
            a.apply::<String>(KEY, &tombstone).unwrap()[0]
                .value
                .is_none()
        );
        a.record(Note, "1".into(), false).unwrap();
        let restored = export(&a, b.cursor(a.id()).as_ref(), "undo");
        assert_eq!(
            b.apply::<String>(KEY, &restored).unwrap()[0]
                .value
                .as_deref(),
            Some("undo")
        );
        assert!(a.apply::<String>(KEY, &tombstone).unwrap().is_empty());
    }

    #[test]
    fn pagination_rejects_gaps_and_recovers_after_compaction_or_a_lost_cursor() {
        let mut a = Replica::new().unwrap();
        let mut b = Replica::new().unwrap();
        for i in 0..=PAGE {
            a.record(Dictation, i.to_string(), false).unwrap();
        }
        let first = export(&a, None, "v1");
        assert_eq!(b.apply::<String>(KEY, &first).unwrap().len(), PAGE);
        let cursor = b.cursor(a.id()).unwrap();
        a.record(Dictation, "0".into(), false).unwrap();
        a.record(Dictation, "0".into(), true).unwrap();
        let second = export(&a, Some(&cursor), "v2");
        let mut fresh = Replica::new().unwrap();
        assert!(matches!(
            fresh.apply::<String>(KEY, &second),
            Err(Error::Gap)
        ));
        assert!(fresh.cursor(a.id()).is_none());
        assert_eq!(b.apply::<String>(KEY, &second).unwrap().len(), 2);
        let latest = b.cursor(a.id());
        assert!(b.apply::<String>(KEY, &first).unwrap().is_empty());
        assert_eq!(b.cursor(a.id()), latest);
        let bad = Cursor {
            source: a.id.clone(),
            revision: u64::MAX,
        };
        let reset = export(&a, Some(&bad), "current");
        assert_eq!(fresh.apply::<String>(KEY, &reset).unwrap().len(), PAGE);
        let tail = export(&a, fresh.cursor(a.id()).as_ref(), "current");
        assert!(
            fresh.apply::<String>(KEY, &tail).unwrap()[0]
                .value
                .is_none()
        );
        assert_eq!(fresh.cursor(a.id()), latest);
    }

    #[test]
    fn the_span_of_a_page_needs_the_key_and_matches_what_a_receiver_saves() {
        let mut a = Replica::new().unwrap();
        assert!(a.is_empty());
        a.record(Note, "1".into(), false).unwrap();
        a.record(Dictation, "1".into(), false).unwrap();
        a.record(Note, "1".into(), true).unwrap();
        assert_eq!(a.len(), 2);
        let first = export(&a, None, "text");
        let (after, through) = span(KEY, &first).unwrap();
        assert_eq!((after, through.revision), (0, 3));
        assert_eq!(through.source, a.id());
        assert_eq!(span(&[8; 32], &first), Err(Error::Authentication));
        let mut b = Replica::new().unwrap();
        b.apply::<String>(KEY, &first).unwrap();
        assert_eq!(b.cursor(a.id()), Some(through.clone()));
        let empty = export(&a, Some(&through), "text");
        assert_eq!(span(KEY, &empty).unwrap(), (3, through));
    }
}
