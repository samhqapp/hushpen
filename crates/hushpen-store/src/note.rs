//! Voice notes: the words, a title, tags, things to do, and the time of each line.
//!
//! A note keeps the id of the history row it came from, for the sound. It has its own copy of
//! everything else, so clearing the history leaves the notes whole.

use crate::db::Database;
use crate::history::{self, Segment, ensure_writable, escape_like, in_savepoint};
use crate::{Error, Result};
use hushpen_core::dictionary::search_fold;
use hushpen_core::notes::structure::title;
use hushpen_core::notes::{ActionItem, Draft, Kind};
use rusqlite::types::Value;
use rusqlite::{Connection, params, params_from_iter};
use std::io;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Note {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub body: String,
    /// The exact words before the note was made, so the user can still have them typed.
    pub spoken: String,
    /// Unix milliseconds.
    pub created_at: i64,
    pub updated_at: i64,
    /// Where it was made: `dictation`, `notes` for the Notes page, or `meeting`.
    pub source: String,
    /// The history row with the recording, which may be gone.
    pub transcript_id: Option<String>,
    pub meeting_id: Option<String>,
    pub tags: Vec<String>,
    pub items: Vec<ActionItem>,
    /// When to show the reminder, in Unix milliseconds. `None` once shown, and for a note
    /// with no clear time.
    pub remind_at: Option<i64>,
}

const COLUMNS: &str = "id, kind, title, body, spoken, created_at, updated_at, source, \
    transcript_id, meeting_id, remind_at";

/// The reminders whose time has come. One with every thing ticked is done and stays quiet.
pub fn due(db: &Database, now_ms: i64) -> Result<Vec<Note>> {
    select(
        db,
        "remind_at <= ? AND (NOT EXISTS (SELECT 1 FROM note_item i WHERE i.note_id = note.id) \
         OR EXISTS (SELECT 1 FROM note_item i WHERE i.note_id = note.id AND i.done = 0))",
        vec![Value::Integer(now_ms)],
        20,
    )
}

/// The reminder was shown.
pub fn reminded(db: &Database, id: &str) -> Result<()> {
    ensure_writable(db)?;
    db.connection().execute(
        "UPDATE note SET remind_at = NULL WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

impl Note {
    pub fn new(draft: Draft, spoken: &str, source: &str, created_at: i64) -> Self {
        Self {
            id: history::new_id(u64::try_from(created_at).unwrap_or(0)),
            kind: draft.kind,
            title: draft.title,
            body: draft.body,
            spoken: spoken.to_owned(),
            created_at,
            updated_at: created_at,
            source: source.to_owned(),
            transcript_id: None,
            meeting_id: None,
            tags: draft.tags,
            items: draft.items,
            remind_at: None,
        }
    }
}

/// A note and its timed lines: what a delete takes out and an undo puts back.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stored {
    pub note: Note,
    pub segments: Vec<Segment>,
}

pub fn save(db: &Database, note: &Note, segments: &[Segment]) -> Result<()> {
    ensure_writable(db)?;
    in_savepoint(db, |conn| {
        conn.execute(
            &format!("INSERT INTO note ({COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)"),
            params![
                note.id,
                note.kind.key(),
                note.title,
                note.body,
                note.spoken,
                note.created_at,
                note.updated_at,
                note.source,
                note.transcript_id,
                note.meeting_id,
                note.remind_at
            ],
        )?;
        insert_tags(conn, &note.id, &note.tags)?;
        insert_items(conn, &note.id, &note.items)?;
        let mut line = conn.prepare_cached(
            "INSERT INTO note_segment (note_id, idx, start_ms, end_ms, text) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for s in segments {
            line.execute(params![note.id, s.idx, s.start_ms, s.end_ms, s.text])?;
        }
        Ok(())
    })
}

fn insert_tags(conn: &Connection, id: &str, tags: &[String]) -> rusqlite::Result<()> {
    let mut insert = conn.prepare_cached(
        "INSERT OR IGNORE INTO note_tag (note_id, position, tag) VALUES (?1, ?2, ?3)",
    )?;
    for (n, tag) in tags.iter().enumerate() {
        insert.execute(params![id, n as i64, tag])?;
    }
    Ok(())
}

fn insert_items(conn: &Connection, id: &str, items: &[ActionItem]) -> rusqlite::Result<()> {
    let mut insert = conn.prepare_cached(
        "INSERT INTO note_item (note_id, position, text, done) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (n, item) in items.iter().enumerate() {
        insert.execute(params![id, n as i64, item.text, item.done])?;
    }
    Ok(())
}

pub fn get(db: &Database, id: &str) -> Result<Option<Note>> {
    Ok(select(db, "id = ?", vec![Value::Text(id.to_owned())], 1)?.pop())
}

fn select(db: &Database, filter: &str, mut args: Vec<Value>, limit: usize) -> Result<Vec<Note>> {
    args.push(Value::Integer(i64::try_from(limit).unwrap_or(i64::MAX)));
    let conn = db.connection();
    let mut notes = conn
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM note WHERE {filter} ORDER BY created_at DESC, id DESC LIMIT ?"
        ))?
        .query_map(params_from_iter(args), |row| {
            Ok(Note {
                id: row.get(0)?,
                kind: Kind::from_key(&row.get::<_, String>(1)?).unwrap_or(Kind::Note),
                title: row.get(2)?,
                body: row.get(3)?,
                spoken: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
                source: row.get(7)?,
                transcript_id: row.get(8)?,
                meeting_id: row.get(9)?,
                remind_at: row.get(10)?,
                tags: Vec::new(),
                items: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut tags =
        conn.prepare_cached("SELECT tag FROM note_tag WHERE note_id = ?1 ORDER BY position")?;
    let mut items = conn
        .prepare_cached("SELECT text, done FROM note_item WHERE note_id = ?1 ORDER BY position")?;
    for note in &mut notes {
        note.tags = tags
            .query_map([&note.id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        note.items = items
            .query_map([&note.id], |row| {
                Ok(ActionItem {
                    text: row.get(0)?,
                    done: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(notes)
}

/// Up to `limit` notes, newest first. A blank `query` lists every note; `#work` lists the
/// notes with that tag. Accents and capitals do not matter.
pub fn list(db: &Database, query: &str, limit: usize) -> Result<Vec<Note>> {
    let query = query.trim();
    if query.is_empty() {
        return select(db, "1 = 1", Vec::new(), limit);
    }
    if let Some(tag) = query.strip_prefix('#')
        && !tag.is_empty()
    {
        let tag = Value::Text(format!("{}%", escape_like(&tag.to_lowercase())));
        let filter = "id IN (SELECT note_id FROM note_tag WHERE tag LIKE ? ESCAPE '\\')";
        return select(db, filter, vec![tag], limit);
    }
    if search_fold(query).chars().count() >= 3 {
        let phrase = Value::Text(format!("\"{}\"", query.replace('"', "\"\"")));
        let filter = "num IN (SELECT rowid FROM note_fts WHERE note_fts MATCH ?)";
        return select(db, filter, vec![phrase], limit);
    }
    let pattern = Value::Text(history::like_pattern(query));
    let filter =
        "(hushpen_fold(title) LIKE ? ESCAPE '\\' OR hushpen_fold(body) LIKE ? ESCAPE '\\')";
    select(db, filter, vec![pattern.clone(), pattern], limit)
}

pub fn segments(db: &Database, id: &str) -> Result<Vec<Segment>> {
    let mut statement = db.connection().prepare_cached(
        "SELECT idx, start_ms, end_ms, text FROM note_segment WHERE note_id = ?1 ORDER BY idx",
    )?;
    let lines = statement
        .query_map([id], |row| {
            Ok(Segment {
                idx: row.get(0)?,
                start_ms: row.get(1)?,
                end_ms: row.get(2)?,
                text: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(lines)
}

fn gone() -> Error {
    Error::io("the note is gone", io::Error::from(io::ErrorKind::NotFound))
}

/// Gives a note a new title. A blank one goes back to the first words of the note.
pub fn rename(db: &Database, id: &str, new: &str, now: i64) -> Result<()> {
    let note = get(db, id)?.ok_or_else(gone)?;
    let new = title(if new.trim().is_empty() {
        &note.body
    } else {
        new
    });
    ensure_writable(db)?;
    db.connection().execute(
        "UPDATE note SET title = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, new, now],
    )?;
    Ok(())
}

/// Ticks or unticks the thing to do at `position`.
pub fn set_done(db: &Database, id: &str, position: usize, done: bool, now: i64) -> Result<()> {
    ensure_writable(db)?;
    in_savepoint(db, |conn| {
        let changed = conn.execute(
            "UPDATE note_item SET done = ?3 WHERE note_id = ?1 AND position = ?2",
            params![id, position as i64, done],
        )?;
        if changed == 0 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        conn.execute(
            "UPDATE note SET updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )
    })?;
    Ok(())
}

/// Removes a note and returns it for an undo. `None` when it is not there.
pub fn delete(db: &Database, id: &str) -> Result<Option<Stored>> {
    ensure_writable(db)?;
    let Some(note) = get(db, id)? else {
        return Ok(None);
    };
    let segments = segments(db, id)?;
    db.connection()
        .execute("DELETE FROM note WHERE id = ?1", [id])?;
    Ok(Some(Stored { note, segments }))
}

pub fn restore(db: &Database, stored: &Stored) -> Result<()> {
    save(db, &stored.note, &stored.segments)
}

/// Every tag with the number of notes that have it, the most used first.
pub fn tags(db: &Database) -> Result<Vec<(String, i64)>> {
    let mut statement = db
        .connection()
        .prepare_cached("SELECT tag, count(*) FROM note_tag GROUP BY tag ORDER BY 2 DESC, 1")?;
    let tags = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(tags)
}

/// The things to do that are still open, over all notes.
pub fn open_items(db: &Database) -> Result<i64> {
    Ok(db
        .connection()
        .query_row("SELECT count(*) FROM note_item WHERE done = 0", [], |row| {
            row.get(0)
        })?)
}

/// Links a note to the history row with its recording and takes over the time of each line.
pub fn attach(db: &Database, id: &str, transcript_id: &str) -> Result<()> {
    ensure_writable(db)?;
    in_savepoint(db, |conn| {
        conn.execute(
            "UPDATE note SET transcript_id = ?2 WHERE id = ?1",
            params![id, transcript_id],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO note_segment (note_id, idx, start_ms, end_ms, text)
             SELECT note.id, idx, start_ms, end_ms, text FROM segment JOIN note ON note.id = ?1
             WHERE segment.transcript_id = ?2",
            params![id, transcript_id],
        )
    })?;
    Ok(())
}
