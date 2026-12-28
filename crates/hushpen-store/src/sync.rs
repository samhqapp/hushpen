//! Opt-in sync for the desktop and phone history database. The first call
//! indexes existing rows. SQLite tracks subsequent writes from every connection,
//! including bulk clears, pruning, undo, and edits to a note's children.

use crate::{Result, db::Database, history, note};
use hushpen_core::sync::relay::{self, Failure, Span};
use hushpen_core::sync::{Collection, Cursor, Error, GroupKey, NoteMerge, Replica};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
enum Record {
    Note(Box<note::Stored>),
    Dictation(Box<history::Stored>),
}

/// Stable per database. A new database starts a new stream.
pub fn id(db: &Database) -> Result<String> {
    with_replica(db, |replica| Ok(replica.id().to_owned()))
}

/// The receiver sends this to the named source when requesting another page.
pub fn cursor(db: &Database, source: &str) -> Result<Option<Cursor>> {
    with_replica(db, |replica| Ok(replica.cursor(source)))
}

const NOTE_EDITS: &str = "CREATE TABLE IF NOT EXISTS sync_note_edit (
    id TEXT PRIMARY KEY REFERENCES note(id) ON DELETE CASCADE,
    title_changed INTEGER NOT NULL, body_changed INTEGER NOT NULL
)";

/// Keep field intent in the same transaction as the phone's offline edit.
/// A second save before export must preserve the first save's fields too.
pub fn stage_note_edit(
    tx: &Transaction<'_>,
    id: &str,
    title_changed: bool,
    body_changed: bool,
) -> Result<()> {
    tx.execute_batch(NOTE_EDITS)?;
    tx.execute(
        "INSERT INTO sync_note_edit VALUES (?1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET
         title_changed = title_changed OR excluded.title_changed,
         body_changed = body_changed OR excluded.body_changed",
        rusqlite::params![id, title_changed, body_changed],
    )?;
    Ok(())
}

pub fn export(db: &Database, key: &[u8; 32], after: Option<&Cursor>) -> Result<Vec<u8>> {
    with_replica(db, |replica| {
        replica.export(key, after, |collection, id| {
            Ok(match collection {
                Collection::Note => Record::Note(Box::new(note::Stored {
                    note: note::get(db, id)?.ok_or(Error::Invalid)?,
                    segments: note::segments(db, id)?,
                })),
                Collection::Dictation => Record::Dictation(Box::new(history::Stored {
                    row: history::get(db, id)?
                        .filter(eligible)
                        .ok_or(Error::Invalid)?,
                    segments: history::segments(db, id)?,
                })),
            })
        })
    })
}

fn eligible(row: &history::Row) -> bool {
    row.kind == "dictation" && row.status == "completed"
}

/// Local audio files are never sent. After commit the desktop caller can
/// remove recordings belonging to deleted history rows using its usual cleanup.
#[derive(Default)]
pub struct Applied {
    pub changed: usize,
    pub removed_audio: Vec<String>,
}

pub fn apply(db: &Database, key: &[u8; 32], envelope: &[u8]) -> Result<Applied> {
    import(db, |replica| replica.apply(key, envelope))
}

/// Commit all cursors and winners together, or none if any page is missing or invalid.
pub fn reconcile(db: &Database, key: &[u8; 32], pages: &[Vec<u8>]) -> Result<Applied> {
    import(db, |replica| replica.reconcile_steps(key, pages))
}

fn import(
    db: &Database,
    merge: impl FnOnce(
        &mut Replica,
    ) -> std::result::Result<Vec<hushpen_core::sync::Change<Record>>, Error>,
) -> Result<Applied> {
    with_replica(db, |replica| {
        let mut changes = BTreeMap::new();
        let mut recovered = 0;
        for change in merge(replica)? {
            let key = (change.collection, change.id);
            let mut value = change.value;
            if let Some(Record::Note(stored)) = &value
                && stored.note.id != key.1
            {
                return Err(Error::Invalid.into());
            }
            if matches!(change.note_merge, Some(NoteMerge::RecoverIncoming)) {
                let Some(Record::Note(stored)) = value else {
                    return Err(Error::Invalid.into());
                };
                recover(db, *stored)?;
                recovered += 1;
                continue;
            }
            if let Some(selection) = change.note_merge {
                let local = match changes.remove(&key) {
                    Some(Some(Record::Note(stored))) => *stored,
                    None => note::Stored {
                        note: note::get(db, &key.1)?.ok_or(Error::Invalid)?,
                        segments: note::segments(db, &key.1)?,
                    },
                    _ => return Err(Error::Invalid.into()),
                };
                match (selection, &mut value) {
                    (NoteMerge::RecoverLocal, incoming) => {
                        if !matches!(incoming, Some(Record::Note(r)) if r.note.title == local.note.title && r.note.body == local.note.body)
                        {
                            recover(db, local)?;
                        }
                    }
                    (
                        NoteMerge::Fields {
                            title,
                            body,
                            details,
                        },
                        Some(Record::Note(remote)),
                    ) => {
                        merge_note(remote, local, title, body, details);
                    }
                    _ => return Err(Error::Invalid.into()),
                }
            }
            changes.insert(key, value);
        }
        let mut result = Applied {
            changed: changes.len() + recovered,
            ..Applied::default()
        };
        for ((collection, id), value) in changes {
            match collection {
                Collection::Note => match value {
                    Some(Record::Note(stored)) => {
                        db.connection()
                            .execute("DELETE FROM note WHERE id=?1", [&id])?;
                        note::restore(db, &stored)?;
                    }
                    None => {
                        db.connection()
                            .execute("DELETE FROM note WHERE id = ?1", [&id])?;
                    }
                    _ => return Err(Error::Invalid.into()),
                },
                Collection::Dictation => {
                    let local = history::get(db, &id)?;
                    if local.as_ref().is_some_and(|row| !eligible(row)) {
                        return Err(Error::Invalid.into());
                    }
                    match value {
                        Some(Record::Dictation(stored))
                            if stored.row.id == id && eligible(&stored.row) =>
                        {
                            history::apply_remote(db, &stored)?;
                        }
                        None => {
                            if let Some(path) = local.and_then(|row| row.audio_path) {
                                result.removed_audio.push(path);
                            }
                            db.connection()
                                .execute("DELETE FROM transcript WHERE id = ?1", [&id])?;
                        }
                        _ => return Err(Error::Invalid.into()),
                    }
                }
            }
        }
        Ok(result)
    })
}

// Import triggers are cleared on commit, so a recovery copy stays local until edited.
fn recover(db: &Database, mut copy: note::Stored) -> Result<()> {
    copy.note.id = history::new_id(copy.note.created_at.max(0) as u64);
    copy.note.remind_at = None;
    note::restore(db, &copy)
}

fn merge_note(
    remote: &mut note::Stored,
    local: note::Stored,
    title: bool,
    body: bool,
    details: bool,
) {
    let title = if title {
        &remote.note.title
    } else {
        &local.note.title
    };
    let body = if body {
        &remote.note.body
    } else {
        &local.note.body
    };
    // Opposite clears keep the desktop version for Android's conflict warning.
    if title.trim().is_empty() && body.trim().is_empty() {
        if !details {
            *remote = local;
        }
        return;
    }
    let updated = remote.note.updated_at.max(local.note.updated_at);
    let (title, body) = (title.clone(), body.clone());
    if !details {
        *remote = local;
    }
    remote.note.title = title;
    remote.note.body = body;
    remote.note.updated_at = updated;
}

/// How many notes and dictations the database tracks, the deleted ones too.
pub fn rows(db: &Database) -> Result<u64> {
    with_replica(db, |replica| Ok(replica.len() as u64))
}

/// This database as one device of a sync group, for [`relay::round`].
pub struct Device<'a> {
    db: &'a Database,
    secret: [u8; 32],
    /// The recordings of dictations that another device deleted. The caller removes
    /// the files after the round.
    pub removed_audio: Vec<String>,
}

impl<'a> Device<'a> {
    pub fn new(db: &'a Database, key: &GroupKey) -> Self {
        Self {
            db,
            secret: key.secret(),
            removed_audio: Vec::new(),
        }
    }

    fn imported(&mut self, result: Result<Applied>) -> std::result::Result<Option<u64>, Failure> {
        match result {
            Ok(applied) => {
                self.removed_audio.extend(applied.removed_audio);
                Ok(Some(applied.changed as u64))
            }
            // Nothing was committed. A batch can retry page by page.
            Err(crate::Error::Sync(Error::Authentication | Error::Invalid | Error::Gap)) => {
                Ok(None)
            }
            Err(error) => Err(Failure::Local(error.to_string())),
        }
    }
}

fn local<T>(result: Result<T>) -> std::result::Result<T, Failure> {
    result.map_err(|error| Failure::Local(error.to_string()))
}

impl relay::Local for Device<'_> {
    fn id(&mut self) -> std::result::Result<String, Failure> {
        local(id(self.db))
    }

    fn rows(&mut self) -> std::result::Result<u64, Failure> {
        local(rows(self.db))
    }

    fn received(&mut self, source: &str) -> std::result::Result<u64, Failure> {
        local(cursor(self.db, source)).map(|cursor| cursor.map_or(0, |c| c.revision))
    }

    fn export(&mut self, after: u64) -> std::result::Result<(Span, Vec<u8>), Failure> {
        let own = Cursor {
            source: local(id(self.db))?,
            revision: after,
        };
        let page = local(export(self.db, &self.secret, Some(&own)))?;
        let (after, through) = hushpen_core::sync::span(&self.secret, &page)
            .map_err(|error| Failure::Local(error.to_string()))?;
        Ok((
            Span {
                after,
                through: through.revision,
            },
            page,
        ))
    }

    fn apply(&mut self, page: &[u8]) -> std::result::Result<relay::Applied, Failure> {
        Ok(self
            .imported(apply(self.db, &self.secret, page))?
            .map_or(relay::Applied::Rejected, relay::Applied::Changed))
    }

    fn apply_batch(&mut self, pages: &[Vec<u8>]) -> std::result::Result<Option<u64>, Failure> {
        self.imported(reconcile(self.db, &self.secret, pages))
    }
}

fn with_replica<T>(db: &Database, work: impl FnOnce(&mut Replica) -> Result<T>) -> Result<T> {
    history::ensure_writable(db)?;
    let tx = Transaction::new_unchecked(db.connection(), TransactionBehavior::Immediate)?;
    tx.execute_batch(NOTE_EDITS)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_state (
        singleton INTEGER PRIMARY KEY CHECK(singleton = 1), metadata BLOB NOT NULL
    )",
    )?;
    let state: Option<Vec<u8>> = tx
        .query_row(
            "SELECT metadata FROM sync_state WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let mut replica = match state.as_deref() {
        Some(data) => serde_json::from_slice(data).map_err(|_| Error::Invalid)?,
        None => {
            start_tracking(&tx)?;
            Replica::new()?
        }
    };
    // Desktop writes also come from other connections. Preserve their field
    // intent until the next transaction folds it into the durable replica.
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_note_fields (
            id TEXT PRIMARY KEY REFERENCES note(id) ON DELETE CASCADE,
            title_changed INTEGER NOT NULL, body_changed INTEGER NOT NULL
         );
         CREATE TRIGGER IF NOT EXISTS sync_note_text AFTER UPDATE OF title, body ON note
         BEGIN
            INSERT INTO sync_note_fields VALUES (NEW.id, OLD.title != NEW.title, OLD.body != NEW.body)
            ON CONFLICT(id) DO UPDATE SET
              title_changed = title_changed OR excluded.title_changed,
              body_changed = body_changed OR excluded.body_changed;
         END;
         INSERT OR IGNORE INTO sync_pending SELECT 1, id FROM sync_note_edit;"
    )?;
    {
        let mut query = tx.prepare(
            "SELECT is_note, sync_pending.id, CASE WHEN is_note THEN NOT EXISTS (
                SELECT 1 FROM note WHERE note.id = sync_pending.id
             ) ELSE NOT EXISTS (
                SELECT 1 FROM transcript WHERE transcript.id = sync_pending.id
                  AND kind = 'dictation' AND status = 'completed'
             ) END, coalesce(e.title_changed, f.title_changed, 0),
             coalesce(e.body_changed, f.body_changed, 0), e.id IS NULL
             FROM sync_pending
             LEFT JOIN sync_note_edit e ON e.id=sync_pending.id
             LEFT JOIN sync_note_fields f ON f.id=sync_pending.id
             ORDER BY sync_pending.rowid",
        )?;
        let mut pending = query.query([])?;
        while let Some(row) = pending.next()? {
            let collection = if row.get(0)? {
                Collection::Note
            } else {
                Collection::Dictation
            };
            let deleted: bool = row.get(2)?;
            if collection == Collection::Note && !deleted {
                replica.record_note(row.get(1)?, row.get(3)?, row.get(4)?, row.get(5)?)?;
            } else {
                replica.record(collection, row.get(1)?, deleted)?;
            }
        }
    }
    let result = work(&mut replica)?;
    // Imports also fire triggers. Their original stamps are already installed.
    // The immediate transaction prevents discarding any concurrent local writes.
    tx.execute_batch(
        "DELETE FROM sync_pending; DELETE FROM sync_note_edit; DELETE FROM sync_note_fields;",
    )?;
    let metadata = serde_json::to_vec(&replica).map_err(|_| Error::Invalid)?;
    if state.as_ref() != Some(&metadata) {
        tx.execute(
            "INSERT OR REPLACE INTO sync_state VALUES (1, ?1)",
            [metadata],
        )?;
    }
    tx.commit()?;
    Ok(result)
}

fn start_tracking(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE sync_pending (
            is_note INTEGER NOT NULL, id TEXT NOT NULL, UNIQUE(is_note, id)
         );
         INSERT INTO sync_pending SELECT 1, id FROM note;
         INSERT INTO sync_pending SELECT 0, id FROM transcript
           WHERE kind = 'dictation' AND status = 'completed';",
    )?;
    // Names and predicates are fixed here, never supplied by peers. During a
    // cascade the parent trigger already captures a removed transcript.
    for (table, field, is_note) in [
        ("note", "id", 1),
        ("note_item", "note_id", 1),
        ("note_tag", "note_id", 1),
        ("note_segment", "note_id", 1),
        ("transcript", "id", 0),
        ("segment", "transcript_id", 0),
    ] {
        for (event, row) in [("INSERT", "NEW"), ("UPDATE", "NEW"), ("DELETE", "OLD")] {
            // Local audio compaction or expiration must never win over a text edit.
            let columns = if table == "transcript" && event == "UPDATE" {
                format!(
                    " OF {}",
                    history::synced_fields().collect::<Vec<_>>().join(", ")
                )
            } else {
                String::new()
            };
            let condition = match table {
                "transcript" => {
                    format!("WHEN {row}.kind = 'dictation' AND {row}.status = 'completed'")
                }
                "segment" => format!(
                    "WHEN EXISTS (SELECT 1 FROM transcript WHERE id = {row}.{field}
                    AND kind = 'dictation' AND status = 'completed')"
                ),
                _ => String::new(),
            };
            conn.execute_batch(&format!(
                "CREATE TRIGGER sync_{table}_{event} AFTER {event}{columns} ON {table} {condition}
                 BEGIN
                    INSERT INTO sync_pending VALUES ({is_note}, {row}.{field}) ON CONFLICT DO NOTHING;
                 END;"
            ))?;
        }
    }
    Ok(())
}
