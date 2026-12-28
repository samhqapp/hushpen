//! Local-first sync. Each installation owns one durable replica per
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fields: Option<NoteFields>,
    // Local delivery order, independent of the originating peer's time.
    revision: u64,
}

// Untouched fields retain the stamp of the base, even after export, retry and forwarding.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct NoteFields {
    title: Stamp,
    body: Stamp,
    details: Stamp,
    // Only an explicit restoration can supersede a deletion.
    restored: Option<Stamp>,
}

impl NoteFields {
    fn initial(stamp: &Stamp) -> Self {
        Self {
            title: stamp.clone(),
            body: stamp.clone(),
            details: stamp.clone(),
            restored: None,
        }
    }

    fn valid(&self, stamp: &Stamp) -> bool {
        [&self.title, &self.body, &self.details]
            .iter()
            .all(|field| {
                field.time > 0
                    && field.time <= stamp.time
                    && !field.deleted
                    && !field.origin.is_empty()
            })
            && self.restored.as_ref().is_none_or(|s| {
                s.deleted && s.time > 0 && s.time < stamp.time && !s.origin.is_empty()
            })
    }
}

/// Which parts of an incoming note supersede the saved version.
pub enum NoteMerge {
    Fields {
        title: bool,
        body: bool,
        details: bool,
    },
    RecoverLocal,
    RecoverIncoming,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fields: Option<NoteFields>,
    #[serde(skip)]
    pub note_merge: Option<NoteMerge>,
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
        let fields = if deleted && collection == Collection::Note {
            self.winners
                .get(&collection)
                .and_then(|rows| rows.get(&id))
                .and_then(|old| old.fields.clone())
        } else {
            None
        };
        self.install(
            collection,
            id,
            Stamp {
                time,
                deleted,
                origin: self.id.clone(),
            },
            fields,
        );
        Ok(())
    }

    /// Record a local note write against its last saved field versions.
    pub fn record_note(
        &mut self,
        id: String,
        title: bool,
        body: bool,
        details: bool,
    ) -> Result<(), Error> {
        let stamp = Stamp {
            time: self.clock.checked_add(1).ok_or(Error::Exhausted)?,
            deleted: false,
            origin: self.id.clone(),
        };
        if id.is_empty() {
            return Err(Error::Invalid);
        }
        let mut fields = NoteFields::initial(&stamp);
        if let Some(old) = self
            .winners
            .get(&Collection::Note)
            .and_then(|rows| rows.get(&id))
        {
            if old.stamp.deleted {
                fields.restored = Some(old.stamp.clone());
            } else {
                // An already pending pre-upgrade write has no trigger history.
                if old.fields.is_none() && !title && !body {
                    return self.record(Collection::Note, id, false);
                }
                let base = old
                    .fields
                    .clone()
                    .unwrap_or_else(|| NoteFields::initial(&old.stamp));
                fields.restored = base.restored;
                if !title {
                    fields.title = base.title;
                }
                if !body {
                    fields.body = base.body;
                }
                if !details {
                    fields.details = base.details;
                }
            }
        }
        self.install(Collection::Note, id, stamp, Some(fields));
        Ok(())
    }

    fn install(
        &mut self,
        collection: Collection,
        id: String,
        stamp: Stamp,
        fields: Option<NoteFields>,
    ) {
        self.clock += 1;
        self.winners.entry(collection).or_default().insert(
            id,
            Winner {
                stamp,
                fields,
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
                    pending.push((winner.revision, collection, id, winner));
                }
            }
        }
        pending.sort_unstable_by_key(|entry| entry.0);
        let mut changes = Vec::new();
        let mut revision = after;
        for (seq, collection, id, winner) in pending.into_iter().take(PAGE) {
            let value = if winner.stamp.deleted {
                None
            } else {
                Some(read(collection, id)?)
            };
            changes.push(Change {
                collection,
                id: id.clone(),
                stamp: winner.stamp.clone(),
                fields: winner.fields.clone(),
                note_merge: None,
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
        let mut winners = BTreeMap::new();
        for change in self.reconcile_steps(key, pages)? {
            winners.insert((change.collection, change.id.clone()), change);
        }
        Ok(winners.into_values().collect())
    }

    /// A field merge can depend on a previous page in the same transaction.
    pub fn reconcile_steps<T: DeserializeOwned>(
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
        let mut steps = Vec::new();
        for delta in deltas {
            steps.extend(staged.merge(delta)?);
        }
        *self = staged;
        Ok(steps)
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
                || change.fields.as_ref().is_some_and(|fields| {
                    change.collection != Collection::Note || !fields.valid(&change.stamp)
                })
            {
                return Err(Error::Invalid);
            }
            clock = clock.max(change.stamp.time);
        }
        let mut accepted = Vec::new();
        for mut change in changes {
            if let Some(old) = self
                .winners
                .get(&change.collection)
                .and_then(|rows| rows.get(&change.id))
                && !self.resolve(old, &mut change, clock)?
            {
                continue;
            }
            accepted.push(change);
        }
        clock
            .checked_add(accepted.len() as u64)
            .ok_or(Error::Exhausted)?;
        self.clock = clock;
        for change in &accepted {
            if matches!(change.note_merge, Some(NoteMerge::RecoverIncoming)) {
                continue;
            }
            self.install(
                change.collection,
                change.id.clone(),
                change.stamp.clone(),
                change.fields.clone(),
            );
        }
        self.received
            .insert(through.source, previous.max(through.revision));
        Ok(accepted)
    }

    fn resolve<T>(&self, old: &Winner, change: &mut Change<T>, clock: u64) -> Result<bool, Error> {
        let newer = change.stamp > old.stamp;
        if change.collection != Collection::Note || old.stamp == change.stamp {
            return Ok(newer);
        }
        if old.stamp.deleted {
            if change.stamp.deleted {
                return Ok(newer);
            }
            if old.fields.is_some() && change.fields.is_none() && newer {
                // An old peer cannot prove this was an undo. Never revive the deleted id.
                change.note_merge = Some(NoteMerge::RecoverIncoming);
                return Ok(self
                    .received
                    .get(&change.stamp.origin)
                    .is_none_or(|seen| *seen < change.stamp.time));
            }
            return Ok(change.fields.as_ref().map_or(newer, |fields| {
                fields.restored.as_ref().is_some_and(|s| s >= &old.stamp)
            }));
        }
        if let Some(local) = &old.fields {
            if change.stamp.deleted {
                return Ok(local.restored.as_ref().is_none_or(|s| s < &change.stamp));
            }
            let Some(remote) = &mut change.fields else {
                return Ok(newer);
            };
            if local.restored != remote.restored {
                return Ok(remote.restored > local.restored);
            }
            let title = remote.title > local.title;
            let body = remote.body > local.body;
            let details = remote.details > local.details;
            if !title && !body && !details {
                return Ok(false);
            }
            if remote.title < local.title
                || remote.body < local.body
                || remote.details < local.details
            {
                // With two phone clears, both peers must choose the same nonempty row.
                let take_details = details || (remote.details == local.details && newer);
                if !title {
                    remote.title = local.title.clone();
                }
                if !body {
                    remote.body = local.body.clone();
                }
                if !details {
                    remote.details = local.details.clone();
                }
                change.note_merge = Some(NoteMerge::Fields {
                    title,
                    body,
                    details: take_details,
                });
                // Publish a composite as a new row for peers that compare whole records.
                change.stamp = Stamp {
                    origin: self.id.clone(),
                    time: clock.checked_add(1).ok_or(Error::Exhausted)?,
                    deleted: false,
                };
            }
            return Ok(true);
        }
        // A pre-field local stamp cannot tell which text was edited. A new
        // version from a previously seen source must not erase that draft.
        if old.stamp.origin == self.id
            && self
                .received
                .get(&change.stamp.origin)
                .is_some_and(|seen| *seen < change.stamp.time)
        {
            change.note_merge = Some(NoteMerge::RecoverLocal);
            return Ok(true);
        }
        Ok(newer)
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
    fn legacy_edit_cannot_revive_a_versioned_deletion() {
        let mut desktop = Replica::new().unwrap();
        desktop.record_note("id".into(), true, true, true).unwrap();
        let mut legacy = Replica::new().unwrap();
        let first = export(&desktop, None, "base");
        legacy.apply::<String>(KEY, &first).unwrap();
        legacy.record(Note, "id".into(), false).unwrap();
        let edit = export(&legacy, None, "offline draft");
        desktop.record(Note, "id".into(), true).unwrap();
        let changes = desktop.apply::<String>(KEY, &edit).unwrap();
        assert!(matches!(
            changes[0].note_merge,
            Some(NoteMerge::RecoverIncoming)
        ));
        assert_eq!(changes[0].value.as_deref(), Some("offline draft"));
        assert!(desktop.apply::<String>(KEY, &edit).unwrap().is_empty());
        let mut other = Replica::new().unwrap();
        let page = export(&desktop, None, "never sent");
        assert!(
            other.apply::<String>(KEY, &page).unwrap()[0]
                .value
                .is_none()
        );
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
