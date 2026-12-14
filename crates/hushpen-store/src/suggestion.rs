//! Learned corrections waiting under their History row. A suggestion is open until the user
//! adds it, hides it with ✕, or says Never; a Never pair is never offered again, on any row.

use crate::db::Database;
use crate::history::ensure_writable;
use crate::{Result, time};
use rusqlite::{OptionalExtension as _, params};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A made-up word: Add saves a plain fix rule.
    Word,
    /// A real word, such as "cloud" for "Claude": Add saves an entry only AI cleanup applies.
    Real,
    /// A real-word entry the row's text has while AI cleanup was off: Add fixes this row only.
    Hint,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Word => "word",
            Self::Real => "real",
            Self::Hint => "hint",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "real" => Self::Real,
            "hint" => Self::Hint,
            _ => Self::Word,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Open,
    Hidden,
    Added,
    Never,
}

impl State {
    fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Hidden => "hidden",
            Self::Added => "added",
            Self::Never => "never",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub id: i64,
    pub transcript_id: String,
    pub heard: String,
    pub write: String,
    pub kind: Kind,
    /// The entry an Add saved, for its Undo.
    pub entry_id: Option<i64>,
}

const COLUMNS: &str = "id, transcript_id, heard, write, kind, entry_id";

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Suggestion> {
    Ok(Suggestion {
        id: row.get(0)?,
        transcript_id: row.get(1)?,
        heard: row.get(2)?,
        write: row.get(3)?,
        kind: Kind::from_key(&row.get::<_, String>(4)?),
        entry_id: row.get(5)?,
    })
}

/// Adds an open suggestion under a row. `None` when the pair was turned down with Never, or the
/// row already has it.
pub fn add(
    db: &Database,
    transcript_id: &str,
    heard: &str,
    write: &str,
    kind: Kind,
) -> Result<Option<Suggestion>> {
    ensure_writable(db)?;
    let conn = db.connection();
    let known: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM suggestion WHERE heard = ?2 COLLATE NOCASE \
         AND write = ?3 COLLATE NOCASE AND (state = 'never' OR transcript_id = ?1))",
        params![transcript_id, heard, write],
        |row| row.get(0),
    )?;
    if known {
        return Ok(None);
    }
    conn.execute(
        "INSERT INTO suggestion (transcript_id, heard, write, kind, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            transcript_id,
            heard,
            write,
            kind.key(),
            time::now_unix_ms() as i64
        ],
    )?;
    get(db, conn.last_insert_rowid())
}

pub fn get(db: &Database, id: i64) -> Result<Option<Suggestion>> {
    Ok(db
        .connection()
        .query_row(
            &format!("SELECT {COLUMNS} FROM suggestion WHERE id = ?1"),
            [id],
            read,
        )
        .optional()?)
}

/// Every open suggestion, oldest first. There are few: each comes from one fixed word.
pub fn open(db: &Database) -> Result<Vec<Suggestion>> {
    let mut statement = db.connection().prepare(&format!(
        "SELECT {COLUMNS} FROM suggestion WHERE state = 'open' ORDER BY id"
    ))?;
    let rows = statement.query_map([], read)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Sets the state of a suggestion; `entry_id` is the entry an Add saved.
pub fn set_state(db: &Database, id: i64, state: State, entry_id: Option<i64>) -> Result<()> {
    ensure_writable(db)?;
    db.connection().execute(
        "UPDATE suggestion SET state = ?2, entry_id = ?3 WHERE id = ?1",
        params![id, state.key(), entry_id],
    )?;
    Ok(())
}

/// Opens the hidden suggestions of a row again, for Reprocess. Added and Never stay.
pub fn reopen(db: &Database, transcript_id: &str) -> Result<()> {
    ensure_writable(db)?;
    db.connection().execute(
        "UPDATE suggestion SET state = 'open' WHERE transcript_id = ?1 AND state = 'hidden'",
        [transcript_id],
    )?;
    Ok(())
}
