//! Paired sync uses the saved group key. The lower-level page API also supports
//! caller-supplied keys and transport. Mirror finished native notes by stable id
//! and read back the merged text after import. Never pass a recording path.

use super::{History, MobileError, lock};
use hushpen_core::notes::Kind;
use hushpen_core::sync::{Cursor, GroupKey, relay};
use hushpen_store::db::{Database, MIGRATIONS};
use hushpen_store::{note, sync};

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct SyncReport {
    /// Notes and dictations changed here, including deletions.
    pub received: u64,
    /// Encrypted pages stored by the relay.
    pub sent: u64,
    /// Streams containing a page this phone could not authenticate or apply.
    pub rejected: u64,
}

impl History {
    pub(crate) fn run_sync(
        &self,
        key: &GroupKey,
        relay: &mut impl relay::Relay,
    ) -> Result<SyncReport, relay::Failure> {
        // Keep the foreground connection available while waiting for the network.
        // Never replace a damaged history database from a background sync.
        let db = Database::open_with_migrations(&self.data.join("history/history.db"), MIGRATIONS)
            .map_err(|e| relay::Failure::Local(e.to_string()))?;
        db.connection()
            .pragma_update(None, "secure_delete", "ON")
            .map_err(|e| relay::Failure::Local(e.to_string()))?;
        let outcome = relay::round(&mut sync::Device::new(&db, key), relay);
        // A later request can fail after earlier pages have already committed.
        *lock(&self.resume) = None;
        let outcome = outcome?;
        Ok(SyncReport {
            received: outcome.received,
            sent: outcome.sent,
            rejected: outcome.rejected,
        })
    }
}

#[derive(uniffi::Record)]
pub struct SyncCursor {
    pub source: String,
    pub revision: u64,
}

/// Fields common to a finished phone voice note and a desktop note.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncNote {
    pub id: String,
    pub title: String,
    pub body: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

fn key_bytes(key: &[u8]) -> Result<&[u8; 32], MobileError> {
    key.try_into()
        .map_err(|_| MobileError::invalid("Sync requires a 32-byte key."))
}

#[uniffi::export]
impl History {
    /// Send this id to the receiver before asking for its saved cursor.
    pub fn sync_id(&self) -> Result<String, MobileError> {
        sync::id(&lock(&self.db)).map_err(MobileError::failed)
    }

    pub fn sync_cursor(&self, source: String) -> Result<Option<SyncCursor>, MobileError> {
        let cursor = sync::cursor(&lock(&self.db), &source).map_err(MobileError::failed)?;
        Ok(cursor.map(|c| SyncCursor {
            source: c.source,
            revision: c.revision,
        }))
    }

    /// Start with the receiver's cursor, or None for a full reconciliation.
    pub fn sync_export(
        &self,
        key: Vec<u8>,
        after: Option<SyncCursor>,
    ) -> Result<Vec<u8>, MobileError> {
        let after = after.map(|c| Cursor {
            source: c.source,
            revision: c.revision,
        });
        sync::export(&lock(&self.db), key_bytes(&key)?, after.as_ref()).map_err(MobileError::failed)
    }

    /// Returns the number of winning rows. Continue until the cursor stops advancing.
    pub fn sync_apply(&self, key: Vec<u8>, envelope: Vec<u8>) -> Result<u64, MobileError> {
        let db = lock(&self.db);
        let applied = sync::apply(&db, key_bytes(&key)?, &envelope).map_err(MobileError::failed)?;
        *lock(&self.resume) = None;
        Ok(applied.changed as u64)
    }

    /// Apply a batch from one or more devices in any order. Returns distinct
    /// winning notes and dictations. On a gap, retry from the saved cursors.
    pub fn sync_reconcile(&self, key: Vec<u8>, pages: Vec<Vec<u8>>) -> Result<u64, MobileError> {
        let db = lock(&self.db);
        let applied =
            sync::reconcile(&db, key_bytes(&key)?, &pages).map_err(MobileError::failed)?;
        if applied.changed > 0 {
            *lock(&self.resume) = None;
        }
        Ok(applied.changed as u64)
    }

    /// Update only the common fields. Preserve desktop tags, action items,
    /// reminders, original speech and timed lines, even after a phone edit.
    pub fn sync_save_note(&self, note: SyncNote) -> Result<(), MobileError> {
        if note.id.is_empty() {
            return Err(MobileError::invalid("A note needs a stable id."));
        }
        let db = lock(&self.db);
        let tx = db
            .connection()
            .unchecked_transaction()
            .map_err(MobileError::failed)?;
        if let Some(existing) = note::get(&db, &note.id).map_err(MobileError::failed)? {
            if existing.title != note.title || existing.body != note.body {
                sync::stage_note_edit(
                    &tx,
                    &note.id,
                    existing.title != note.title,
                    existing.body != note.body,
                )
                .map_err(MobileError::failed)?;
                tx.execute(
                    "UPDATE note SET title=?1, body=?2, updated_at=?3 WHERE id=?4",
                    rusqlite::params![note.title, note.body, note.updated_ms, note.id],
                )
                .map_err(MobileError::failed)?;
            }
        } else {
            let row = note::Note {
                id: note.id,
                title: note.title,
                body: note.body,
                created_at: note.created_ms,
                updated_at: note.updated_ms,
                kind: Kind::Note,
                source: "notes".into(),
                spoken: String::new(),
                transcript_id: None,
                meeting_id: None,
                tags: vec![],
                items: vec![],
                remind_at: None,
            };
            note::save(&db, &row, &[]).map_err(MobileError::failed)?;
        }
        tx.commit().map_err(MobileError::failed)
    }

    pub fn sync_delete_note(&self, id: String) -> Result<(), MobileError> {
        note::delete(&lock(&self.db), &id)
            .map(drop)
            .map_err(MobileError::failed)
    }

    pub fn sync_notes(&self) -> Result<Vec<SyncNote>, MobileError> {
        let notes = note::list(&lock(&self.db), "", usize::MAX).map_err(MobileError::failed)?;
        Ok(notes
            .into_iter()
            .map(|note| SyncNote {
                id: note.id,
                title: note.title,
                body: note.body,
                created_ms: note.created_at,
                updated_ms: note.updated_at,
            })
            .collect())
    }
}
